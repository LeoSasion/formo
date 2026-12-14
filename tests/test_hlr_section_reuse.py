# SPDX-License-Identifier: GPL-3.0-or-later
"""Reuse within one drawing must respect clipping order and numeric boundaries."""
import numpy as np
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native, hlr
from core.camera import OrbitCamera
from core.layers import Layer
from core.scene import Scene
from core.section import SectionBox, SectionPlane


def _section():
    scene = Scene()
    scene.layers.append(Layer("Walls"))
    p = [V(i & 1, (i >> 1) & 1, i >> 2) for i in range(8)]
    for i, row in enumerate(((0, 1, 3, 2), (4, 5, 7, 6), (0, 1, 5, 4), (1, 3, 7, 5),
                             (3, 2, 6, 7), (2, 0, 4, 6))):
        face = scene.mesh.add_face([p[j] for j in row])
        if i % 2:
            face.attrs["layer"] = "Walls"
    scene.section_planes.append(SectionPlane(V(0, 0, .7), V(0, 0, 1), active=True))
    scene.section_boxes.append(SectionBox(V(.15, -.4, -.25), V(1.25, .75, 1.)))
    return scene


@pytest.mark.parametrize("layers,expected", [(False, 6), (True, 13)])
def test_only_the_original_order_reuses_chords(monkeypatch, layers, expected):
    scene = _section()
    assert len(hlr.scene_cut_planes(scene)) == 7
    camera = OrbitCamera()
    camera.target = V(.5, .5, .4)
    camera.pitch = .9
    camera.yaw = -.5
    camera.perspective = False
    native = _native.require()
    actual = native.clip_section_triangles
    calls = []

    def count(tris, equation, chords_only):
        calls.append((len(tris), tuple(equation), chords_only))
        return actual(tris, equation, chords_only)

    monkeypatch.setattr(native, "clip_section_triangles", count)
    first = hlr.hlr_drawing(scene, camera, layers=layers)
    assert len(calls) == expected and all(row[-1] for row in calls)
    calls.clear()
    scene.section_planes[0].point.setZ(.3)
    second = hlr.hlr_drawing(scene, camera, layers=layers)
    assert len(calls) == expected
    assert first.segs.tobytes() != second.segs.tobytes()
    assert first.loop_layers is None if not layers else first.loop_layers is not None


@pytest.mark.parametrize("axis", range(3))
@pytest.mark.parametrize("offset,sign", [(0., 1.), (.125, 1.), (-.25, -1.), (2**-120, -1.)])
def test_axis_distances_match_each_ring_down_to_signed_zero(monkeypatch, axis, offset, sign):
    n = np.eye(3)[axis] * sign
    origin = np.eye(3)[axis] * offset
    plane = SectionPlane(V(*origin), V(*n), active=True)
    rng = np.random.default_rng(2345)
    rings = []
    for i in (4, 5, 7, 8, 17, 64, 359):
        points = rng.normal(size=(i, 3))
        points[:4, axis] = [0., -0., offset, np.nextafter(offset + 1.e-9, np.inf)]
        rings.append((points, str(i)))
    native = _native.require()
    clip = native.clip_section_rings
    called = []

    def check(points, starts, distances):
        rows = starts.tolist()
        reference = np.concatenate([points[lo:hi] @ n - float(n @ origin)
                                    for lo, hi in zip(rows, rows[1:])])
        assert reference.tobytes() == distances.tobytes()
        called.append(len(distances))
        return clip(points, starts, distances)

    monkeypatch.setattr(native, "clip_section_rings", check)
    hlr._clip_rings(rings, [plane])
    assert called == [sum(len(ring) for ring, _ in rings)]
