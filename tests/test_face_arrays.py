# SPDX-License-Identifier: GPL-3.0-or-later
"""Export batches keep the caller's paint, corner objects and read order."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native
from core.mesh import Vertex, Face
from formats.meshexport import painted_triangles, export_triangles, SmoothNormals


def _panels(n):
    def ring(x, r):
        return [Vertex(V(x+a, b, .25 if i == 0 else 0.))
                for i, (a, b) in enumerate([(r, r), (3-r, r), (3-r, 3-r), (r, 3-r)])]
    for i in range(n):
        holes = [ring(4*i, .5)[::-1]] if i % 7 == 0 else []
        outer = ring(4*i, 0)
        if i % 5 == 1:
            outer[1] = outer[0]
        yield Face(outer, holes)


@pytest.mark.parametrize("calibrated", [False, True])
def test_holes_repeats_degenerate_rings_and_original_corner_identity(monkeypatch, calibrated):
    if calibrated:
        _native.qt_hypot()
    else:
        monkeypatch.setattr(_native, "qt_hypot", lambda **kw: None)
    faces = list(_panels(131))
    faces.extend(faces[::6])
    pairs = [(f, {"mat": str(i)}) for i, f in enumerate(faces)]
    rows = list(painted_triangles(pairs, SmoothNormals()))
    assert [(f, a) for f, a, _ in rows] == pairs
    for f, _, tris in rows:
        expected = list(export_triangles(f))
        assert [[id(p) for p in t] for t in tris] == [[id(p) for p in t] for t in expected]


def test_a_later_iteration_can_modify_the_same_face():
    faces = list(_panels(4096))
    v = faces[0].loop[0]
    original = v.position

    def parts():
        for f in faces:
            yield f, {}
        v.position = V(0., 0., 5.)
        for f in faces[:70]:
            yield f, {}

    rows = list(painted_triangles(parts()))
    assert any(p is original for t in rows[0][2] for p in t)
    assert any(p is v.position for t in rows[4096][2] for p in t)


def test_coordinate_provider_is_queried_at_every_corner():
    class Dynamic(V):
        calls = 0

        def toTuple(self):
            self.calls += 1
            return list(super().toTuple())

    _native.qt_hypot()
    faces = list(_panels(97))
    xyz = Dynamic(1., .5, .25)
    v = Vertex(xyz)
    v.position = xyz
    for face in faces:
        face.loop[0] = v
    list(painted_triangles([(f, {}) for f in faces]))
    assert xyz.calls == len(faces)

def test_instance_level_coordinate_provider_is_read_on_every_occurrence():
    _native.qt_hypot()
    faces = list(_panels(103))
    xyz = V(1., .5, .25)
    v = Vertex(xyz)
    v.position = xyz
    calls = []

    def point():
        calls.append(1)
        return (float(len(calls)), .5, .25)

    xyz.toTuple = point
    for face in faces:
        face.loop[0] = v
    list(painted_triangles((f, {}) for f in faces + faces[:50]))
    assert len(calls) == len(faces) + 50

@pytest.mark.parametrize("size", [12, 97])
def test_records_with_unpack_side_effects_keep_their_original_read_count(size):
    _native.qt_hypot()
    calls = []

    class Record:
        def __init__(self, f):
            self.face = f

        def __iter__(self):
            calls.append(self)
            return iter((self.face, {}))

    pairs = [Record(f) for f in _panels(size)]
    list(painted_triangles(pairs))
    assert calls == pairs + pairs

@pytest.mark.parametrize("change", ["replace", "remove"])
def test_late_normal_provider_changes_the_points_returned_to_the_painter(change):
    _native.qt_hypot()
    faces = list(_panels(80))
    vertex = faces[-1].loop[0]
    newer = V(12., 3., 4.)
    calls = []

    class Provider:
        @property
        def _flat(self):
            calls.append(1)
            if change == "replace":
                vertex.position = newer
            else:
                faces[-1].loop.clear()
            return {}

    source = painted_triangles(((face, {}) for face in faces), Provider())
    if change == "replace":
        rows = list(source)
        assert any(x is newer for t in rows[-1][2] for x in t)
    else:
        with pytest.raises(IndexError, match="list index out of range"):
            list(source)
    assert calls == [1]
