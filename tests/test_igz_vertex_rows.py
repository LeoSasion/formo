# SPDX-License-Identifier: GPL-3.0-or-later
"""IGZ shares the drawing engine's ordered vertex gather without welding."""
import random

import numpy as np
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native
from core.mesh import Edge, Face, Mesh, Vertex, packed_vertex_rows
from formats import igz


def _block():
    a, b, c, d = [Vertex(V(*p)) for p in
                  [(-0., 0., 0.), (1., 2., 3.), (0., 3., 0.), (1., 2., 3.)]]
    mesh = Mesh()
    mesh.edges = [Edge(c, b), Edge(a, d)]
    mesh.faces = [Face([a, b, c]), Face([d, a, c])] * 180
    return mesh, (a, b, c, d)


def _contents(mesh):
    members = {}
    meta = igz._pack_geometry(mesh, members)
    return meta, members


def test_unique_coordinates_match_first_use_and_expanded_drawing():
    native = _native.require()
    rng = random.Random(1843)
    _, points = _block()
    extra = [Vertex(V(v, -v, 1e-38)) for v in [0., -0., 1e25, -8.4, 3.17]]
    for size in (0, 1, 31, 1023, 1024, 6029):
        stream = rng.choices([*points, *extra], k=size)
        first, indices = native.first_use_objects(stream)
        expected = np.array([stream[i].position.toTuple() for i in first],
                            dtype=np.float64).reshape(-1, 3)
        pos, ids = packed_vertex_rows(stream)
        assert pos.shape == expected.shape and pos.dtype == np.float64
        assert ids.dtype == np.int32 and ids.tobytes() == indices.tobytes()
        assert pos.tobytes() == expected.tobytes()
        drawn = native.drawing_mesh_rows(stream, size, size)[0]
        assert drawn.tobytes() == pos[ids].astype(np.float32).tobytes()


def test_first_use_is_edges_then_faces_and_identity_wins(monkeypatch):
    m, (a, b, c, d) = _block()
    meta, members = _contents(m)
    dtype, shape, offset = meta["arrays"]["pos"]
    assert tuple(shape) == (4, 3)
    data = members[meta["member"]]
    xyz = np.frombuffer(data, dtype=dtype, count=12, offset=offset)
    expected = np.array([v.position.toTuple() for v in (c, b, a, d)], np.float32)
    assert xyz.tobytes() == expected.tobytes()
    native = _native.require()
    read = native.first_use_objects
    calls = []

    def observe(items):
        calls.append(len(items))
        return read(items)

    monkeypatch.setattr(native, "first_use_objects", observe)
    assert _contents(m) == (meta, members)
    assert calls == [1084]


def test_custom_position_reader_runs_once_in_order():
    m, (a, b, c, d) = _block()
    seen = []

    class Reader:
        def toTuple(self):
            seen.append("d")
            c.position.setX(22.)
            return (1., 2., 3.)

    d.position = Reader()
    assert packed_vertex_rows([c, b, a, d]) is None
    assert not seen
    meta, members = _contents(m)
    assert seen == ["d"]
    dtype, _, offset = meta["arrays"]["pos"]
    assert np.frombuffer(members[meta["member"]], dtype=dtype, count=1, offset=offset)[0] == 0.
    assert c.position.x() == 22.


def test_instance_override_and_nonfinite_data_are_not_suppressed():
    mesh, (a, b, c, d) = _block()
    seen = []
    d.position.toTuple = lambda: (seen.append(1) or (0., float("inf"), 0.))
    assert packed_vertex_rows([a, b, c, d]) is None
    with pytest.raises(igz.NonFiniteDocumentError):
        _contents(mesh)
    assert seen == [1]
    d.position = V(float("nan"), 0., 0.)
    with pytest.raises(igz.NonFiniteDocumentError):
        _contents(mesh)


def test_plugin_vertex_slots_are_not_invoked_during_preflight(monkeypatch):
    m, vertices = _block()
    slot = vars(Vertex)["position"]
    seen = []

    class Delegate:
        def __get__(self, obj, kind):
            assert obj is not None
            seen.append(obj)
            return slot.__get__(obj, kind)

    with monkeypatch.context() as patch:
        patch.setattr(Vertex, "position", Delegate())
        assert packed_vertex_rows(list(vertices)) is None
        assert not seen
        _contents(m)
    assert seen == [vertices[i] for i in (2, 1, 0, 3)]
