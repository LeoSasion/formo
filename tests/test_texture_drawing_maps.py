# SPDX-License-Identifier: GPL-3.0-or-later
"""Repeated faces in an export share one inverse, including during progress reporting."""
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core import progress
from core.group import Group
from core.mesh import Mesh
from core.scene import Scene
from core.vista_caras import view_faces
from scripts.workbench_vector import _camera


def test_inverse_is_held_only_while_the_placement_is_unchanged(monkeypatch):
    class Matrix(QMatrix4x4):
        calls = 0

        def inverted(self):
            self.calls += 1
            return super().inverted()

    scene = Scene()
    group = Group(Mesh())
    for i in range(9):
        face = group.mesh.add_face([V(i, 0, 0), V(i+.9, 0, 0), V(i, 1, 0)])
        face.attrs.update(color=[.8, .3, .1],
                          texture={"path": "sample.png", "uvw": [1., 0., 0., 0., 0., 1., 0., 0.]})
    group.xform = Matrix()
    scene.groups.append(group)
    pose = dict(target=[4., .5, 0.], distance=12., yaw=-.6,
                pitch=1.2, fov_deg=50., perspective=False, two_point=False)
    cam = _camera(pose, 1200, 800)
    assert view_faces(scene, cam)
    assert group.xform.calls == 1
    count = 0

    def tick(done=None):
        nonlocal count
        count += 1
        if count == 3:
            group.xform.translate(.125, 0., 0.)

    monkeypatch.setattr(progress, "tick", tick)
    assert view_faces(scene, cam)
    assert group.xform.calls == 3
