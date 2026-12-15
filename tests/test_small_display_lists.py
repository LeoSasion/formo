# SPDX-License-Identifier: GPL-3.0-or-later
"""The workbench retains its live layer reads for small display lists."""
from PySide6.QtGui import QVector3D

from core.mesh import Edge, Face, Vertex
from core.scene import Scene
from scripts import formo_workbench as wb


def test_small_lists_use_live_display_readers():
    scene = Scene()
    a, b, c = (Vertex(QVector3D(*xyz)) for xyz in ((0, 0, 0), (1, 0, 0), (1, 2, 3)))
    edges = [Edge(a, b) for _ in range(256)]
    faces = [Face([a, b, c]) for _ in range(128)]
    scene.mesh.faces = faces
    scene.mesh.edges = edges
    assert wb._active_face_flags(scene, faces[:-1]) is None
    assert wb._active_edge_flags(scene, edges[:-1], {}) is None
    assert list(wb._active_face_flags(scene, faces)) == [3] * len(faces)
    assert list(wb._active_edge_flags(scene, edges, {})) == [3] * len(edges)
