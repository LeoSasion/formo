# SPDX-License-Identifier: GPL-3.0-or-later
"""Drawing small instances preserves the face-first copy's weld and layers."""
import numpy as np
import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core import _native, group, hlr
from core.layers import Layer
from core.scene import Scene


def _instance(scene, matrix=None):
    part = group.Group(name="panel")
    part.xform = matrix if matrix is not None else QMatrix4x4()
    part.layer = "Cabinet"
    scene.groups.append(part)
    p = [V(0., 0., 0.), V(1., 0., 0.), V(1., .49, .17), V(0., .49, .17)]
    part.mesh.add_face(p[:3])
    part.mesh.add_face([p[i] for i in (3, 0, 2)]).attrs["layer"] = "Top"
    return part


def _drawing(scene):
    result = []
    for layers in (True, False):
        for x in hlr.collect_geometry(scene, layers=layers, arrays=True):
            if isinstance(x, np.ndarray) and x.dtype != object:
                result.append((x.dtype, x.shape, x.tobytes()))
            else:
                result.append(tuple(x))
    return result


@pytest.mark.parametrize("mirror", [False, True])
def test_plain_instances_use_the_same_face_first_order(monkeypatch, mirror):
    scene = Scene()
    scene.layers.extend([Layer("Top"), Layer("Cabinet")])
    scene.mesh.add_face([V(), V(4., 0., 0.), V(0., 3., 0.)])
    prototype = None
    for i in range(8):
        matrix = QMatrix4x4()
        matrix.translate(i, .2, 13.25)
        matrix.rotate(11.2 * i, 1., 2., .3)
        matrix.scale(-.7 if mirror else .8, 1.1, .9)
        part = _instance(scene, matrix)
        if prototype is not None:
            part.mesh = prototype
        prototype = part.mesh
        points, ends, sizes = group.drawing_part(part)
        baked = group.world_mesh(part)
        assert sizes == [len(f.loop) for f in baked.faces]
        expected = [v.position.toTuple() for f in baked.faces for v in f.loop]
        assert points.tobytes() == np.asarray(expected, np.float32).tobytes()
        expected = [(e.a.toTuple(), e.b.toTuple()) for e in baked.edges]
        assert ends.tobytes() == np.asarray(expected, np.float64).tobytes()

    before = prototype.capture_state()
    native = _native.qt_hypot()
    with monkeypatch.context() as context:
        if native is not None:
            context.setattr(group, "world_mesh", lambda *a: pytest.fail("editable copy"))
        actual = _drawing(scene)
    with monkeypatch.context() as context:
        context.setattr(group, "drawing_part", lambda *_: None)
        assert actual == _drawing(scene)
    assert prototype.capture_state() == before


@pytest.mark.parametrize("kind", ["hidden", "soft", "wire", "curve", "hole", "texture", "large"])
def test_placements_requiring_full_registration_or_special_attributes(kind):
    scene = Scene()
    part = _instance(scene)
    mesh = part.mesh
    if kind == "hidden":
        mesh.faces[0].attrs["hidden"] = True
    elif kind == "soft":
        mesh.edges[0].soft = True
    elif kind == "wire":
        # An isolated edge and an edge joining two already mapped vertices.
        mesh.add_edge(V(2., 3., 4.), V(2., 4., 5.))
        mesh.add_edge(V(1., 0., 0.), V(0., .49, .17))
    elif kind == "curve":
        mesh.edges[0].curve = 41
    elif kind == "texture":
        mesh.faces[0].attrs["texture"] = {"path": "missing.png"}
    elif kind == "hole":
        mesh.add_face([V(2., 2., 0.), V(8., 2., 0.), V(2., 8., 0.)],
                      [[V(3., 3., 0.), V(3., 5., 0.), V(5., 3., 0.)]])
    else:
        part.xform.translate(2.e18, 0., 0.)
    assert group.drawing_part(part) is None


def test_drawing_rereads_matrices_and_ignores_no_new_wires(monkeypatch):
    scene = Scene()
    part = _instance(scene)
    before = _drawing(scene)
    part.xform.translate(0., 1., 0.)
    moved = _drawing(scene)
    assert moved != before
    part.mesh.add_edge(V(1., 0., 0.), V(0., .49, .17))
    with_wire = _drawing(scene)
    assert moved != with_wire
    monkeypatch.setattr(group, "drawing_part", lambda *_: None)
    assert _drawing(scene) == with_wire

@pytest.mark.parametrize("soft", [False, True])
@pytest.mark.parametrize("calibrated", [False, True])
def test_draw_only_requests_normals_for_soft_edges(monkeypatch, soft, calibrated):
    scene = Scene()
    m = scene.mesh
    m.add_face([V(), V(1., 0., 0.), V(0., 1., 0.)])
    m.add_face([V(0., 1., 0.), V(1., 0., 0.), V(.5, .5, .7)])
    for edge in m.edges:
        edge.soft = soft
    mode = _native.qt_hypot() if calibrated else None
    monkeypatch.setattr(_native, "qt_hypot", lambda: mode)
    native = _native.require()
    observed = []
    original = native.triangulate_faces

    def capture(*args, **kwargs):
        assert kwargs["probes"] is False
        observed.append(kwargs.get("normals") is not None)
        return original(*args, **kwargs)

    monkeypatch.setattr(native, "triangulate_faces", capture)
    tri, hard, smooth, normals = hlr.collect_geometry(scene, arrays=True)
    assert observed == [soft and mode is not None]
    assert tri.shape == (2, 3, 3)
    assert len(hard) + len(smooth) == len(m.edges)
    assert normals.shape == (len(smooth), 2, 3)
    assert normals.dtype == np.float64
    if soft:
        assert np.isnan(normals[:, 1, 0]).sum() == 4
        assert np.isfinite(normals[:, 0]).all()
