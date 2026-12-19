# SPDX-License-Identifier: GPL-3.0-or-later
"""Loose geometry and soft normal rows in the editable drawing collector."""
import numpy as np
import pytest
from PySide6.QtGui import QVector3D as V

from core import hlr, progress
from core.group import Group
from core.layers import Layer
from core.mesh import Vertex
from core.scene import Scene


def _patch(scene):
    m = scene.mesh
    for i in range(84):
        x, y = i % 12, i // 12
        ring = [V(x, y, 0), V(x+1, y, 0), V(x+1, y+1, 0), V(x, y+1, 0)]
        f = m.add_face(ring)
        if i % 13 == 0:
            f.attrs["hidden"] = True
        if i % 4:
            f.attrs["layer"] = ["", "Walls", "Open", "Missing"][i % 4]
    for i, e in enumerate(m.edges):
        e.soft = i % 5 == 0
        e.hidden = i % 11 == 0
        e.layer = [None, "Walls", "Open", None, "Missing"][i % 5]
    m.add_edge(V(0, 0, 7), V(10, 1, 8))
    # Detached points may be missing from Mesh.vertices.
    m.faces[-1].loop[-1] = Vertex(V(5, 6, -3))
    scene.layers.extend([Layer("Walls", visible=False), Layer("Open")])
    return m


def _geometry(scene, layers):
    return hlr.collect_geometry(scene, layers=layers, arrays=True)


def _assert_same(a, b):
    assert len(a) == len(b)
    for x, y in zip(a, b):
        assert x.dtype == y.dtype
        assert x.shape == y.shape
        if x.dtype.hasobject:
            assert x.tolist() == y.tolist()
        else:
            assert x.tobytes() == y.tobytes()


@pytest.mark.parametrize("layers", [True, False])
@pytest.mark.parametrize("empty", [False, True])
def test_editable_rows_with_layer_changes_and_loose_wires(layers, empty):
    s = Scene()
    m = _patch(s)
    if empty:
        for e in m.edges:
            e.hidden = True
        for f in m.faces:
            f.attrs["hidden"] = True
    other = Group()
    other.mesh.add_face([V(1, 2, 4), V(1, 4, 4), V(0, 3, 2)])
    s.groups.append(other)
    for i in range(3):
        s.layer("Walls").visible = i == 1
        s.layer("Open").visible = i == 2
        m.faces[-1].loop[-1].position.setZ(i + .25)
        a = _geometry(s, layers)
        # A live progress reporter disallows reuse between callbacks.
        with progress.reporting(lambda fraction: None):
            b = _geometry(s, layers)
        _assert_same(a, b)


def test_user_visibility_preserves_call_sequence_and_read_timing():
    s = Scene()
    m = _patch(s)
    expected = list(m.faces) + [e for e in m.edges if not e.hidden]
    calls = []
    vertex = m.faces[0].loop[0]
    orig = vertex.position.toTuple()

    def visible(e):
        calls.append(e)
        if len(calls) == 3:
            vertex.position.setZ(7.)
        return True

    s.entity_visible = visible
    triangles, *_ = _geometry(s, False)
    assert calls == expected
    assert tuple(triangles[0, 0]) == orig


def test_empty_components_do_not_add_ghost_rows():
    s = Scene()
    m = _patch(s)
    for f in m.faces:
        f.attrs["hidden"] = True
    for e in m.edges:
        e.hidden = True
    assert [a.shape for a in _geometry(s, True)] == [
        (0, 3, 3), (0, 2, 3), (0, 2, 3), (0, 2, 3), (0,), (0,), (0,)]


@pytest.mark.parametrize("kind", ["equal", "wires", "list", "unhashable"])
def test_custom_vertex_equality_and_conversion_match_the_live_visitor(kind):
    class Same(Vertex):
        def __hash__(self):
            return 42

        def __eq__(self, other):
            return type(other) is Same

    class Unhashable(Vertex):
        __hash__ = None

    class Coordinates(V):
        def toTuple(self):
            return [1.25, 2., 3.25]

    s = Scene()
    m = _patch(s)
    f = m.faces[2]
    if kind == "wires":
        m.faces.clear()
        m.edges[2].v0 = Same(V(100., 50., 0.))
        m.edges[3].v1 = Same(V(10., 150., 0.))
    elif kind == "equal":
        f.loop[:2] = [Same(v.position) for v in f.loop[:2]]
    elif kind == "list":
        f.loop[1].position = Coordinates()
    else:
        f.loop[1] = Unhashable(f.loop[1].position)
        with pytest.raises(TypeError, match="unhashable"):
            _geometry(s, True)
        return
    regular = _geometry(s, True)
    with progress.reporting(lambda fraction: None):
        _assert_same(regular, _geometry(s, True))


def test_first_use_reads_once_and_keeps_corner_and_wire_precision():
    from core._native import require

    class Point:
        reads = 0

        def toTuple(self):
            self.reads += 1
            return (2.000000001, -0., 1.e-32)

    a = Vertex(V())
    a.position = Point()
    b = Vertex(V(1., 2., 3.))
    rows = [a, b, a, a, b, b, a]
    points, hard, soft, signs = require().drawing_mesh_rows(rows, 3, 5)
    assert not len(signs)
    assert a.position.reads == 1
    assert points.dtype == np.float32 and points.shape == (3, 3)
    assert hard.dtype == soft.dtype == np.float64
    assert hard.shape == soft.shape == (1, 2, 3)
    assert points[0, 0] == 2.
    assert hard[0, 0, 0] == 2.000000001
    assert np.signbit(points[0, 1])
    assert soft.tobytes() == hard[:, ::-1].tobytes()
    assert rows == [a, b, a, a, b, b, a]


def test_mesh_ranges_validated_before_reading_positions():
    from core._native import require

    native = require()
    for start, end in [(3, 1), (2, 6), (1, 4), (1, 3)]:
        with pytest.raises(ValueError, match="invalid drawing edge ranges"):
            native.drawing_mesh_rows([None] * 4, start, end)
    assert [r.shape for r in native.drawing_mesh_rows([], 0, 0)] == [
        (0, 3), (0, 2, 3), (0, 2, 3), (0,)]


@pytest.mark.parametrize("side", ["front", "reverse", "three", "one", "short"])
def test_soft_incidence_reuses_hole_winding_across_groups(side):
    s = Scene()
    _patch(s)
    for i in range(2):
        g = Group()
        m = g.mesh
        for j in range(40):
            x = 6. * j
            outer = [V(x+a, b, i) for a, b in [(0, 0), (5, 0), (5, 5), (0, 5)]]
            hole = [V(x+a, b, i) for a, b in [(1, 1), (4, 1), (4, 4), (1, 4)]]
            f = m.add_face(outer, [hole[::-1] if side == "reverse" else hole])
            if side == "short":
                f.hole_loops.append(f.loop[:2])
            cap = m.add_face(hole if j % 2 else hole[::-1])
            if side == "one":
                cap.attrs["hidden"] = True
            if side == "three":
                m.add_face(hole[:2] + [V(x+2, 2., 5.)])
        for e in m.edges:
            e.soft = True
        s.groups.append(g)
    before = _geometry(s, True)
    with progress.reporting(lambda _: None):
        _assert_same(before, _geometry(s, True))


@pytest.mark.parametrize("rings, faces, pairs", [
    ([], [0], [(0, -1)]),
    ([0, 4], [0, 1], [(0, -1)]),
    ([0, 3], [0, 1, 1], [(0, -1)]),
    ([0, 3], [0, 1], []),
    ([0, 3], [0, 1], [(-1, 0)]),
    ([0, 3], [0, 1], [(0, -2)]),
    ([0, 3], [0, 1], [(0, 1)]),
])
def test_winding_inputs_match_the_assembled_rows(rings, faces, pairs):
    from core._native import require

    a, b, c = (Vertex(V(i, i, i)) for i in range(3))
    with pytest.raises(ValueError, match="winding"):
        require().drawing_mesh_rows([a, b, c, a, b], 3, 3,
                                    (rings, faces, pairs, "libstdc++"))
