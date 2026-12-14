# SPDX-License-Identifier: GPL-3.0-or-later
"""Small shared STL placements, mixed with ordinary and nested instances."""
import struct

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core import _native, group
from core.group import Group
from core.mesh import Mesh
from core.scene import Scene
from formats import meshexport, stl


def _plate(mode="plain"):
    m = Mesh()
    m.add_face([V(-0. if mode == "negative" else 0., 0., 1.), V(2., 0., 1.), V(1., .00012, 1.)])
    m.add_face([V(1, 2, 0), V(2, 2, 0), V(2, 3, 0), V(1, 3, 0)])
    if mode == "wire":
        m.add_edge(V(5., -3., 0.), V(2., -3., 7.))
    assert not group._uses_bulk_transform(len(m.edges), len(m.faces))
    return m


def _mixed():
    s = Scene()
    m = _plate()
    for i in range(71):
        g = Group(m)
        g.xform = t = QMatrix4x4()
        t.translate(2.*i, -.75, 2.5 if i % 2 else -.25)
        if i % 11 == 3:
            t.scale(1., -1., .5)
        if i % 7 == 4:
            t.rotate(i, 2., .5, 1.)
        if i % 17 == 12:
            t.translate(2.**26, 2.**14, -1.)
        if i % 19 == 2:
            g.hidden = True
        if i % 13 == 5:
            g.billboard = True
        if i % 10 == 1:
            s.groups.append(Group(_plate()))
        if i % 23 == 20:
            g.children.append(Group(m))
        s.groups.append(g)
    return s


@pytest.mark.parametrize("unit", ["m", "ft", "mm"])
def test_shared_small_weld_and_mixed_instances_are_byte_identical(tmp_path, monkeypatch, unit):
    s = _mixed()
    h = _native.qt_hypot()
    if h is None:
        pytest.skip("Qt supplies projection for this build")
    out = tmp_path / "shared.stl"
    stl.save_stl(s, out, unit)
    result = out.read_bytes()
    # Exercise all original world transforms in order, then re-read the
    # file on the same model without the batch-local prototype mapping.
    batches = meshexport.export_triangle_batches(stl._faces(s))
    body = b"".join(_native.require().binary_facets(
        batch, 1. / stl.STL_UNITS[unit], h, None) for batch in batches)
    assert result[80:] == struct.pack("<I", len(body)//50) + body
    assert list(stl.iter_triangles(s))
    check = s.entity_visible
    monkeypatch.setattr(s, "entity_visible", lambda e: check(e))
    stl.save_stl(s, out, unit)
    assert result == out.read_bytes()


@pytest.mark.parametrize("mode", ["plain", "negative", "wire"])
def test_repeat_large_coordinate_per_instance_weld_and_open_again(tmp_path, monkeypatch, mode):
    s = Scene()
    m = _plate(mode)
    for i in range(20):
        g = Group(m)
        g.xform = QMatrix4x4()
        g.xform.translate(2.5*i, 0., 0.)
        s.groups.append(g)
    p = tmp_path / "together.stl"
    stl.save_stl(s, p, "mm")
    out = stl.parse_stl(p, scale=stl.STL_UNITS["mm"])
    assert out.faces
    before = p.read_bytes()
    if not _native.qt_hypot():
        return
    visited = []
    original = group.world_mesh

    def trace(g):
        visited.append(g)
        return original(g)

    monkeypatch.setattr(group, "world_mesh", trace)
    s.groups[12].xform.translate(0., 2.**21, 0.)
    stl.save_stl(s, p, "mm")
    if mode == "plain":
        assert len(visited) < 20
    else:
        # A signed zero or an unbound wire requires the original mapper.
        assert len(visited) == 20
    assert p.read_bytes() != before
    s.groups[12].xform.translate(0., -2.**21, 0.)
    stl.save_stl(s, p, "mm")
    assert p.read_bytes() == before


@pytest.mark.parametrize("attrs", [None, [], [("color", (.1, .2, .3))]])
def test_custom_attribute_containers_follow_the_ordinary_placement(tmp_path, attrs):
    s = Scene()
    m = _plate()
    m.faces[0].attrs = attrs
    for i in range(4):
        g = Group(m)
        g.xform = QMatrix4x4()
        g.xform.translate(2.5*i, 0., 0.)
        s.groups.append(g)
    path = tmp_path / "freeform.stl"
    key = _native.qt_hypot()
    if key is None:
        pytest.skip("Qt supplies projection")
    expected = b"".join(_native.require().binary_facets(tris, 1., key, None)
                        for tris in meshexport.export_triangle_batches(stl._faces(s)))
    stl.save_stl(s, path, "m")
    assert path.read_bytes()[84:] == expected
