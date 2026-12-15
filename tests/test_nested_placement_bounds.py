# SPDX-License-Identifier: GPL-3.0-or-later
"""All placed vertices affect selection bounds, even for invisible children."""
import json
from unittest.mock import patch

import numpy as np
import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core import _native, group
from core.group import Group
from core.image_plane import ImagePlane
from core.mesh import Mesh
from scripts import formo_workbench as wb


def _floor():
    mesh = Mesh()
    mesh.add_edge(V(1., 1., 0.), V(3., 2., 0.))
    owner = Group()
    for i in range(10):
        child = Group(mesh)
        child.xform = QMatrix4x4()
        child.xform.translate(i * 11., 1., 0.)
        owner.children.append(child)
    owner.children[-1].hidden = True
    return owner


def _body(doc, wire):
    snap = doc.snapshot("x", _wire=wire, prototypes=True)
    return wb._snapshot_json(snap) if wire else wb._compact_json(snap).encode()


@pytest.mark.parametrize("mode", [
    "usual", "parent", "nested", "rotate", "other", "custom", "matrix", "identity", "shift", "rotate_parent",
    "root_image", "hidden_image", "position",
])
def test_wire_and_public_bounds_agree(mode, monkeypatch):
    doc = wb.Document()
    try:
        g = _floor()
        doc.scene.groups.append(g)
        kid = g.children[-1]
        if mode == "parent":
            g.mesh.add_edge(V(-170., 4., 0.), V(0., 0., 0.))
        elif mode == "nested":
            kid.children.append(_floor())
        elif mode == "rotate":
            kid.xform.rotate(19., 0., 1., 0.)
        elif mode == "other":
            kid.mesh = Mesh()
        elif mode == "custom":
            original = group._local_points

            def offset(mesh):
                points = original(mesh)
                return points if points is None else points + 29.

            monkeypatch.setattr(group, "_local_points", offset)
        elif mode in ("identity", "shift", "rotate_parent"):
            g.xform = QMatrix4x4()
            if mode == "shift":
                g.xform.translate(17., -5.25, 13.)
            elif mode == "rotate_parent":
                g.xform.rotate(15., 1., 2., 3.)
        elif mode == "position":
            kid.mesh.vertices[0].position.x = lambda: 200.
        elif mode in ("root_image", "hidden_image"):
            node = g if mode == "root_image" else kid
            node.images.append(ImagePlane("", V(1000., 1., 2.), V(1., 0., 0.), V(0., 1., 0.)))
        elif mode == "matrix":
            columns = list(kid.xform.data())
            columns[12] += 33.
            kid.xform.data = lambda: columns
        expected = _body(doc, False)
        assert _body(doc, True) == expected
        high = {"root_image": 1001., "hidden_image": 1100., "position": 299.}
        if mode in high:
            assert json.loads(expected)["objects"][0]["bounds"][1][0] == high[mode]
        if mode == "usual":
            assert wb.placement_points(g)[:, 0].max() == 102.
            kid.xform.translate(1000., 0., 0.)
            assert _body(doc, True) == _body(doc, False) != expected
    finally:
        doc.close()


def test_enter_the_new_bounds_batch_only_in_an_ordinary_tree():
    doc = wb.Document()
    try:
        g = _floor()
        doc.scene.groups.append(g)
        original = _native.native.repeated_bounds
        seen = []

        def measure(points, matrices):
            def rows():
                for pose in matrices:
                    seen.append(pose)
                    yield pose
            return original(points, rows())

        with patch.object(_native.native, "repeated_bounds", side_effect=measure) as get:
            _body(doc, True)
            assert len(seen) == len(g.children)
            get.assert_called_once()
            g.children[2].mesh = Mesh()
            _body(doc, True)
            get.assert_called_once()
    finally:
        doc.close()


def test_enter_the_new_bounds_batch_preserves_double_precision_offsets():
    points = np.array([[1., 1., -.5], [2., 1., -1.]])
    pose = QMatrix4x4()
    pose.translate(16777216., 0., 0.)
    get = _native.native.repeated_bounds
    assert np.array_equal(get(points, [pose.data()]), [[16777217., 1., -1.], [16777218., 1., -.5]])
    assert get(points, []) is None
    assert get(points[:, :2], [pose.data()]) is None
    assert get(points[:0], [pose.data()]) is None
    assert get(points, [pose.data(), [1.]]) is None
    for bad in (np.nan, np.inf, .1, -0.):
        changed = points.copy()
        changed[0, 0] = bad
        assert get(changed, [pose.data()]) is None
    rotated = QMatrix4x4()
    rotated.rotate(17., 0., 0., 1.)
    assert get(points, [pose.data(), rotated.data()]) is None


def test_bounds_stop_at_first_ineligible_transform():
    points = np.array([[0., 0., 0.], [3., 4., 5.]])
    rot = QMatrix4x4()
    rot.rotate(18., 1., 0., 0.)

    def poses():
        yield QMatrix4x4().data()
        yield rot.data()
        pytest.fail("read past a rotation")

    assert _native.native.repeated_bounds(points, poses()) is None

    def failed():
        yield QMatrix4x4().data()
        raise LookupError("second matrix")

    with pytest.raises(LookupError, match="second matrix"):
        _native.native.repeated_bounds(points, failed())
