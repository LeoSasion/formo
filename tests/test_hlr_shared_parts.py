# SPDX-License-Identifier: GPL-3.0-or-later
"""Shared inputs must be welded independently at their final placement."""

from itertools import count
from types import SimpleNamespace

import numpy as np
import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core import _native, group, hlr, progress
from core.mesh import _KEY_DECIMALS, _KEY_SCALE
from core.layers import Layer
from core.scene import Scene


def _repeated(n=9):
    scene = Scene()
    scene.layers.extend([Layer("Base"), Layer("Top")])
    first = group.Group(name="panel")
    pts = [V(0, 0, 0), V(1, 0, 0), V(1, .25, .17), V(.125, .25, .17)]
    first.mesh.add_face(pts[:3])
    first.mesh.add_face([pts[i] for i in (3, 0, 2)]).attrs["layer"] = "Top"
    for i in range(n):
        instance = group.Group(first.mesh, name=f"panel {i}")
        instance.xform = QMatrix4x4()
        instance.xform.translate(i * .5625, .1 * i, i % 3)
        instance.layer = "Base" if i % 2 else None
        scene.groups.append(instance)
    return scene


def _digest(scene):
    result = []
    for layers in (False, True):
        for data in hlr.collect_geometry(scene, arrays=True, layers=layers):
            result.append((data.dtype, data.shape, list(data) if data.dtype == object else data.tobytes()))
    return result


def test_one_local_template_per_drawing_and_no_reuse_after_mutation(monkeypatch):
    scene = _repeated()
    mesh = scene.groups[0].mesh
    builds = []
    prepare = group._drawing_template

    def observe(src, sizes):
        builds.append(src)
        return prepare(src, sizes)

    monkeypatch.setattr(group, "_drawing_template", observe)
    first = _digest(scene)
    if _native.qt_hypot() is not None:
        assert builds == [mesh, mesh]
    scene.groups[3].xform.translate(.8, 1., .2)
    mesh.vertices[0].position.setX(.123)
    mesh.faces[0].attrs["layer"] = "Top"
    scene.groups[6].xform.scale(-.625, .8, 1.25)
    scene.groups[7].xform.rotate(23., 3., .5, -1.)
    scene.groups[5].hidden = True
    after = _digest(scene)
    assert after != first
    with monkeypatch.context() as original:
        original.setattr(group, "drawing_part", lambda *_: None)
        original.setattr(group, "repeated_part", lambda *_: None)
        assert after == _digest(scene)
    mesh.edges[1].soft = True
    edited = _digest(scene)
    assert after != edited
    with monkeypatch.context() as original:
        original.setattr(group, "drawing_part", lambda *_: None)
        original.setattr(group, "repeated_part", lambda *_: None)
        assert edited == _digest(scene)


def test_callbacks_and_custom_visibility_can_change_the_shared_mesh(monkeypatch):
    scene = _repeated()
    monkeypatch.setattr(group, "_drawing_template", lambda *_: pytest.fail("mutable read"))
    monkeypatch.setattr(progress, "time", SimpleNamespace(monotonic=count().__next__))
    called = []

    def edit(done):
        called.append(done)
        if len(called) == 3:
            scene.groups[0].mesh.vertices[0].position.setY(.05)

    with progress.reporting(edit):
        tri = hlr.collect_geometry(scene, arrays=True)[0]
    assert len(called) == 18
    scene.entity_visible = lambda _obj: True
    new = hlr.collect_geometry(scene, arrays=True)[0]
    assert not np.array_equal(new[:4], tri[:4])
    np.testing.assert_array_equal(new[4:], tri[4:])


def test_template_rejects_ambiguous_input_and_invalid_indices():
    make = _native.require().HlrPart.from_rows
    pts = [(0., 0., 0.), (1., 0., 0.), (0., 1., 0.)]
    assert make(pts, [0, 1, 2], [2], []) is None
    assert make(pts, [0, 1, 3], [3], []) is None
    assert make(pts, [0, 1, 2], [3], [(0, 3)]) is None
    assert make(pts, [0, 1, 2], [3, 0], []) is None
    assert make(pts, [0], [2**63 - 1], []) is None
    for x in (-0., float("inf"), float("nan"), 1.+2**-41):
        assert make([(x, 0., 0.), *pts[1:]], [0, 1, 2], [3], []) is None


@pytest.mark.parametrize("offset", [0., -1., 2.**-140, 2.**20, 2.**24, -2.**31, 2.e18])
def test_each_pose_uses_the_original_weld_and_edge_order(offset):
    part = _repeated(1).groups[0]
    sizes = [len(f.loop) for f in part.mesh.faces]
    template = group._drawing_template(part.mesh, sizes)
    assert template is not None
    part.xform.translate(offset, 0., .25)
    want = group.drawing_part(part)
    batch = _native.require().HlrPlanBatch(5, 6, 7)
    n = template.append(batch, part.xform.data(), _KEY_SCALE, (10.0 ** -_KEY_DECIMALS) ** 2)
    part.xform.rotate(10., 0., 0., 1.)
    assert template.append(batch, part.xform.data(), 1.e4, 1.e-8) is None
    points, rings, faces, hard, *_ = batch.take()
    if want is None:
        assert n is None and not any(map(len, (points, rings, faces, hard)))
    else:
        assert n == len(want[1]) and rings == [8, 11] and faces == [7, 8]
        for old, new in zip(want[:2], (points, hard), strict=True):
            assert (old.dtype, old.shape, old.tobytes()) == (new.dtype, new.shape, new.tobytes())


@pytest.mark.parametrize("base", [(0, 0, -1), (0, 2**63 - 1, 0), (2**63 - 3, 0, 0)])
def test_bad_offsets_do_not_modify_the_batch(base):
    part = _repeated(1).groups[0]
    template = group._drawing_template(part.mesh, [3, 3])
    batch = _native.require().HlrPlanBatch(*base)
    with pytest.raises(ValueError, match="layout"):
        template.append(batch, part.xform.data(), 1.e4, 1.e-8)
    assert all(len(column) == 0 for column in batch.take())

def test_deferred_and_shared_sources_use_one_face_index_space(tmp_path, monkeypatch):
    from core.mesh import DeferredMesh
    from formats import igz

    parts = _repeated(9)
    source = Scene()
    source.layers = parts.layers.copy()
    for i in range(5):
        panel = group.Group(name="plate")
        panel.layer = "Top"
        panel.mesh.add_face([V(i, 0, 0), V(i, 1, 0), V(i, 1, 1), V(i, 0, 1)])
        panel.mesh.add_face([V(i, 0, 0), V(i, 0, 1), V(i + .25, 0, 0)])
        panel.mesh.edges[0].soft = True
        panel.mesh.edges[3].soft = True
        panel.mesh.faces[1].attrs["layer"] = "Base"
        source.groups.append(panel)
    path = tmp_path / "hybrid.igz"
    igz.save_scene(source, path)
    doc = Scene()
    igz.load_into(doc, path)
    assert all(type(p.mesh) is DeferredMesh for p in doc.groups)
    p = parts.groups
    p[4].xform.scale(-1., 1., 1.)
    p[5].xform.rotate(46., 0., 1., 0.)
    a, b, c, d, e = doc.groups
    doc.groups = [p[0], a, *p[1:3], b, p[3], c, p[4], d, p[5], p[6], e, *p[7:]]
    actual = _digest(doc)
    with monkeypatch.context() as reference:
        reference.setattr(group, "repeated_part", lambda *_: None)
        assert actual == _digest(doc)
    assert all(type(plate.mesh) is DeferredMesh for plate in (a, b, c, d, e))
