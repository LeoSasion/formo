# SPDX-License-Identifier: GPL-3.0-or-later
"""Materialized coordinate rows resolve the same triangle corner order."""
from PySide6.QtGui import QVector3D as V

from core.mesh import Face, Vertex
from core.orient import _face_shape
from scripts import formo_workbench as wb


def _rect(a, b):
    return [Vertex(V(x, y, 0.)) for x, y in ((a,a), (b,a), (b,b), (a,b))]


def test_indexed_hole_and_hidden_sliver_resolve_existing_snapshots():
    faces = [Face(_rect(0., 1.), [_rect(.1, .9)[::-1]]),
             Face(_rect(0., 1.e-9)), Face(_rect(-2., 0.))]
    shapes = {face: _face_shape(face) for face in faces}
    original = wb._triangles_from_shapes(shapes, calibrate=True, nonplanar=set())
    captured = wb._triangles_from_shapes(shapes, calibrate=True, nonplanar=set(), coordinates=True)
    assert len(captured[faces[0]]) == 8 and not captured[faces[1]]
    for face in faces:
        outer, holes = shapes[face]
        points = {id(p) for ring in (outer, *holes) for p in ring}
        assert captured[face] == [tuple(p.toTuple() for p in tri) for tri in original[face]]
        assert all(id(p) in points for tri in captured[face] for p in tri)
