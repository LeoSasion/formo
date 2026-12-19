# SPDX-License-Identifier: GPL-3.0-or-later
"""An untagged DXF drawing may carry its own rings only when the order matches."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import hlr, progress
from core.camera import OrbitCamera
from core.hatches import WOOD
from core.scene import Scene
from core.section import SectionBox, SectionPlane
from formats.dxf_out import dxf_bytes
from scripts import workbench_vector as output


def _box(kind):
    scene = Scene()
    camera = OrbitCamera()
    camera.target = V(.5, .5, .5)
    camera.pitch = .9
    camera.yaw = -.5
    camera.perspective = False
    pts = [V(i & 1, (i >> 1) & 1, i >> 2) for i in range(8)]
    for i, corners in enumerate(((0,1,3,2),(4,5,7,6),(0,1,5,4),(1,3,7,5),
                                  (3,2,6,7),(2,0,4,6))):
        face = scene.mesh.add_face([pts[j] for j in corners])
        if kind == "missing" and i % 2:
            face.attrs["layer"] = "Undefined"
    scene.section_planes.append(SectionPlane(V(0.,0.,.3), V(0.,0.,1.), active=True))
    if kind == "clip":
        scene.section_boxes.append(SectionBox(V(.15,-.4,-.25), V(1.25,.75,1.)))
    scene.layers[0].hatch = sorted(WOOD)[0] if kind == "grain" else "solid"
    scene.layers[0].hatch_cross = kind == "grain"
    return scene, camera


@pytest.mark.parametrize("kind", ["flat", "clip", "grain", "missing"])
def test_fill_projection_matches_a_fresh_tagged_pass(monkeypatch, kind):
    scene, camera = _box(kind)
    visitor = hlr.hlr_drawing
    calls = []

    def visit(*args, **kwargs):
        calls.append(kwargs.get("layers"))
        return visitor(*args, **kwargs)

    monkeypatch.setattr(hlr, "hlr_drawing", visit)
    monkeypatch.setattr(output, "hlr_drawing", visit)
    fast = dxf_bytes(*output._parallel(scene, camera, fills=True))
    assert calls == ([False, True] if kind in ("grain", "missing") else [False])
    calls.clear()
    with progress.reporting(lambda *args: None):
        slow = dxf_bytes(*output._parallel(scene, camera, fills=True))
    assert calls == [False, True]
    assert fast == slow
    if kind == "flat":
        assert b"SOLID" in fast
