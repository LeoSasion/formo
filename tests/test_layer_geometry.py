# SPDX-License-Identifier: GPL-3.0-or-later
"""Active layer assignment across splits, rebuilds and history replay."""
from types import SimpleNamespace

import pytest
from PySide6.QtGui import QVector3D as V

from core import layers
from core._native import native
from core.history import History, SnapshotMutation
from core.scene import Scene


def _point(x, y=0.0):
    return (x, y, 0.0)


def _scene():
    scene = Scene()
    scene.layers.extend(layers.Layer(s) for s in ("Outer", "Inner", "Active"))
    layers.set_active(scene, "Active")
    return scene


@pytest.mark.parametrize("sign", [-1, 1])
def test_rounded_match_is_not_sufficient_to_inherit_a_layer(sign):
    edge = [_point(sign * .03125), _point(sign * .09375)]
    index = native.LayerSegments([edge], [edge])
    longer = [_point(sign * .03124), _point(sign * .09376)]
    shorter = [_point(sign * .03126), _point(sign * .09374)]
    assert index.sources(*longer) == (True, [], [])
    assert index.boundary([longer]) == (True, True)
    assert index.sources(*shorter) == (False, [], [0])
    assert index.boundary([shorter]) == (False, False)


def test_segment_end_margin_is_relative_to_its_length():
    old = [[_point(x, 7), _point(x + 1, 7)] for x in range(512)]
    old.insert(4, [_point(-1e9), _point(0)])
    index = native.LayerSegments(old, [])
    assert index.sources(_point(-1), _point(.5)) == (False, [], [4])
    assert index.sources(_point(-1), _point(2)) == (False, [], [])
    assert index.boundary([old[4]]) == (True, False)


@pytest.mark.parametrize("start,end,offset,expected", [
    (0, 4, .00049, "Outer"),    # same quantized line
    (0, 4, .00051, "Active"),   # geometrically close but a different line key
    (0, .0008, 0., "Active"),   # two missing line keys cannot match
])
def test_only_same_line_interior_pieces_take_the_source_layer(start, end, offset, expected):
    scene = _scene()
    m = scene.mesh
    original = m.add_edge(V(start, 0, 0), V(end, 0, 0))
    original.layer = "Outer"
    before = layers.object_ids(scene)
    m.clear()
    part = m.add_edge(V(end * .25, offset, 0), V(end * .75, offset, 0))
    assert layers.tag_new_objects(scene, before) == 1
    assert part.layer == expected and original.layer == 'Outer'


def test_all_covering_segments_must_agree_including_a_non_exact_one():
    scene = _scene()
    m = scene.mesh
    m.add_edge(V(0, 0, 0), V(4, 0, 0)).layer = "Outer"
    m.add_edge(V(1, 0, 0), V(3, 0, 0)).layer = "Inner"
    original = m.capture_state()
    history = History(scene)

    def rebuild(s):
        s.mesh.clear()
        s.mesh.add_edge(V(3, 0, 0), V(1, 0, 0))
        s.mesh.add_edge(V(0, 0, 0), V(.5, 0, 0))
        s.mesh.add_edge(V(4, 0, 0), V(5, 0, 0))

    assert history.execute(SnapshotMutation(rebuild))
    assert [e.layer for e in m.edges] == [None, "Outer", "Active"]
    result = m.capture_state()
    assert history.undo() and m.capture_state() == original
    assert history.redo() and m.capture_state() == result
    assert history.undo() and m.capture_state() == original


def test_tagging_uses_frozen_hole_coverage_even_after_vertices_change(monkeypatch):
    from core import _native

    def square(x, side):
        return [V(x, x, 0), V(x+side, x, 0), V(x+side, x+side, 0), V(x, x+side, 0)]

    scene = _scene()
    m = scene.mesh
    f = m.add_face(square(0, 10), [square(3, 4)[::-1]])
    monkeypatch.setattr(_native, "_hypot", None)
    original = m.capture_state()
    before = layers.object_ids(scene)
    for point in f.vertices:
        point.setZ(3.)
    m.clear()
    # Both triangles touch pre-existing boundaries. Only one lies in a hole.
    solid = m.add_face([V(0, 0, 0), V(10, 0, 0), V(5, 1, 0)])
    opening = m.add_face([V(3, 3, 0), V(7, 3, 0), V(5, 6, 0)])
    assert layers.tag_new_objects(scene, before) > 0
    assert layers.layer_of(solid) == layers.DEFAULT_LAYER
    assert layers.layer_of(opening) == "Active"
    assert original["faces"] == [f]


def test_failed_foreign_triangulation_keeps_its_boundaries_only():
    def fail():
        raise ValueError("not triangulable")

    face = SimpleNamespace(vertices=[V(0, 0, 0), V(5, 0, 0), V(0, 5, 0)],
                           holes=[], triangulate=fail)
    scene = SimpleNamespace(mesh=SimpleNamespace(edges=[], faces=[face]))
    old = layers.object_ids(scene)
    geo = layers._BeforeGeometry(old)
    assert geo.lines.boundary([[_point(0), _point(5)]]) == (False, True)
    assert not geo.covered(_point(1, 1))


def test_layer_grid_keeps_decimal_cell_boundaries_and_source_order():
    import numpy as np

    # Python 1.0 // 0.1 == 9.0 but floor(1.0 / 0.1) == 10.
    p = np.array([[1, 0, 0], [1, .02, 0], [1, 0, .02],
                  [-1, 0, 0], [-1, .02, 0], [-1, 0, .02]], dtype=np.float32)
    t = np.array([[0, 1, 2], [3, 4, 5], [2, 1, 0]], dtype=np.uint32)
    index = native.LayerCoverage(p, t, [p[:3].tolist()])
    assert index.candidates(_point(.95), .1) == [0, 1, 3]
    assert index.candidates(_point(-.95), .1) == [2]
    assert index.candidates(_point(1.05), .1) == []
    with pytest.raises(ValueError, match="invalid layer probe"):
        index.candidates(_point(1), 0)
    with pytest.raises(ValueError, match="point index"):
        native.LayerCoverage(p[:4], t, [])
    with pytest.raises(ValueError, match="aligned"):
        native.LayerCoverage(p[::-1], t, [])
    with pytest.raises(ValueError, match="xyz"):
        native.LayerCoverage(p[:, :2], t, [])


def test_coverage_preserves_grid_filter_plane_tolerance_and_late_hits():
    import math

    scene = _scene()
    m = scene.mesh
    for i in range(35):
        x = .55 + i * .01
        m.add_face([V(x, .8, 0), V(x + .1, .8, 0), V(x + .1, .9, 0)])
    m.add_face([V(0, 0, 0), V(1, 0, 0), V(0, 1, 0)])
    geo = layers._BeforeGeometry(layers.object_ids(scene))
    assert geo.covered((.25, .25, .001))
    assert not geo.covered((.25, .25, math.nextafter(.001, math.inf)))
    assert not geo.covered((.25, .25, -.0001))
    assert not geo.covered((.9, .95, 0.))
    empty = layers._BeforeGeometry(set())
    assert not empty.covered((0., 0., 0.))
    assert empty.cell == 1.


def test_coverage_keeps_double_precision_for_external_triangles():
    import numpy as np

    x = float(2**24)
    before = layers._IdsBefore()
    before.indexed = (np.array([_point(0), _point(1), _point(0, 1)], dtype="f4"),
                      np.array([[0, 1, 2]], dtype="u4"))
    before.tris = ((_point(x), _point(x + 1), _point(x, 1)),)
    geo = layers._BeforeGeometry(before)
    assert geo.covered(_point(x + .25, .25))
    assert geo.covered(_point(.25, .25))
    assert not geo.covered(_point(x + .8, .8))


@pytest.mark.parametrize("x,other", [
    (.00005, 0.), (-.00005, -.0), (2.**24 + 1., 2.**24),
    (2.**39 + 2.**-13, 2.**39),
])
def test_foreign_positions_are_rounded_before_matching_in_either_direction(x, other):
    point = lambda u: SimpleNamespace(x=lambda: u, y=lambda: 0., z=lambda: 0.)
    a, b = point(x), point(1.)
    edge = SimpleNamespace(a=a, b=b, layer="Outer")
    face = SimpleNamespace(vertices=[a, b, point(2.)], holes=[], triangulate=lambda: [])
    scene = SimpleNamespace(mesh=SimpleNamespace(edges=[edge], faces=[face]))
    geo = layers._BeforeGeometry(layers.object_ids(scene))
    for p, match in [(x, True), (round(x, 4), True), (other, False), (float('nan'), False)]:
        pair = [_point(p), _point(1)]
        assert geo.lines.sources(*pair)[0] is match
        assert geo.lines.boundary([pair[::-1]]) == (match, match)


def test_external_positions_are_also_used_for_containment():
    x = float(2**24)
    before = layers._IdsBefore()
    before.segments = ((_point(x), _point(x+1)),)
    before.layer_names = ("Outer",)
    geo = layers._BeforeGeometry(before)
    assert geo.edge_layer(_point(x + .75), _point(x + .25), "Active") == "Outer"
    assert geo.edge_layer(_point(x + 1.25), _point(x + 1.5), "Active") == "Active"
