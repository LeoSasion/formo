# SPDX-License-Identifier: GPL-3.0-or-later
"""Projection is allowed to call back into the mesh before resolving the corners."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native
from core.mesh import Face, Vertex
from formats.meshexport import painted_triangles, SmoothNormals


def _block():
    ring = [Vertex(V(x, y, 0.)) for x, y in ((0, 0), (2, 0), (0, 2))]
    return [(Face(ring), {}) for _ in range(80)]


@pytest.mark.parametrize("event", ["replace", "drop", "projection"])
def test_resolve_corner_references_after_native_normal_request(monkeypatch, event):
    items = _block()
    vertex = items[0][0].loop[0]
    point = V(0., .125, .5)
    calls = []

    calibrated = _native.qt_hypot()

    def mode(**_):
        calls.append(1)
        if event == "replace":
            vertex.position = point
        else:
            items[-1][0].loop.clear()
        return None if event == "projection" else calibrated

    monkeypatch.setattr(_native, "qt_hypot", mode)
    iterator = painted_triangles(items)
    if event == "replace":
        for _, _, triangles in iterator:
            assert triangles[0][0] is point
    elif event == "projection" or calibrated is None:
        with pytest.raises(ValueError, match="invalid face rings or projection"):
            list(iterator)
    else:
        with pytest.raises(IndexError, match="list index out of range"):
            list(iterator)
    assert calls == [1]


def test_normal_cache_descriptor_is_queried_once(monkeypatch):
    items = _block()
    smoother = SmoothNormals()
    calls = []

    def read(self):
        calls.append(1)
        return {}

    monkeypatch.setattr(SmoothNormals, "_flat", property(read), raising=False)
    assert len(list(painted_triangles(items, smoother))) == 80
    assert calls == [1]


@pytest.mark.parametrize("cls,name,per_face", [
    (Vertex, "position", 6), (Face, "loop", 2), (Face, "hole_loops", 2)
])
def test_mesh_descriptor_preserves_original_read_order(monkeypatch, cls, name, per_face):
    _native.qt_hypot()
    items = _block()
    calls = []
    original = getattr(cls, name)

    def read(self):
        calls.append(self)
        return original.__get__(self, cls)

    monkeypatch.setattr(cls, name, property(read))
    assert len(list(painted_triangles(items))) == 80
    assert len(calls) == per_face * len(items)
    expected = [f for f, _ in items]
    if cls is Vertex:
        expected = [v for f in expected for v in f.loop]
    assert calls == expected * 2
