# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
from types import SimpleNamespace

from PySide6.QtGui import QVector3D as V

from core.mesh import Mesh, turn_face_over
from views.viewport.chunks import ChunkCacheMixin


def test_loose_geometry_reuses_only_unchanged_face_rings():
    mesh = Mesh()
    unchanged = mesh.add_face([V(10, 0, 0), V(14, 0, 0), V(10, 4, 0)])
    edited = mesh.add_face(
        [V(0, 0, 0), V(4, 0, 0), V(4, 4, 0), V(0, 4, 0)],
        [[V(1, 1, 0), V(1, 2, 0), V(2, 2, 0), V(2, 1, 0)]],
    )
    scene = SimpleNamespace(loose_mesh=mesh, version=1, edit_group=None)
    view = ChunkCacheMixin()
    view.scene = scene
    view._reuse_loose_face_geometry()
    stable_tris = view._tris_of(unchanged)
    stable_normal = view._newell_of(unchanged)
    edited_tris = view._tris_of(edited)
    snapshot = mesh.capture_state()

    # A pick can start the new version's memo before the first paint.
    edited.hole_loops[0][0].position.setX(1.25)
    scene.version += 1
    moved_tris = view._tris_of(edited)
    view._reuse_loose_face_geometry()
    assert moved_tris is not edited_tris
    assert view._tris_of(edited) is moved_tris
    assert view._tris_of(unchanged) is stable_tris
    assert view._newell_of(unchanged) is stable_normal

    mesh.restore_state(snapshot)
    scene.version += 1
    view._reuse_loose_face_geometry()
    assert view._tris_of(edited) == edited.triangulate()
    assert view._tris_of(edited) is not edited_tris

    turn_face_over(edited)
    mesh.remove_face(unchanged)
    scene.version += 1
    view._reuse_loose_face_geometry()
    assert id(unchanged) not in view._tri_memo[1]
    assert view._newell_of(edited) == edited._newell()
