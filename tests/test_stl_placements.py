# SPDX-License-Identifier: GPL-3.0-or-later
"""Placed STL output must match the ordered, fully realized world mesh."""
import struct

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core import _native, group
from core.group import Group
from core.mesh import Mesh
from core.scene import Scene
from formats import meshexport, stl


def _solid(count=122, *, holes=False):
    m = Mesh()
    # A loose edge participates in the weld even though STL carries no lines.
    m.add_edge(V(.000001, 0, 0), V(2, 3, -1))
    for i in range(count):
        x, y = 5 * (i % 18), 4 * (i // 18)

        def ring(k):
            return [V(x + a, y + b, 1.25 if i % 3 else 0)
                    for a, b in [(k, k), (4-k, k), (4-k, 3-k), (k, 3-k)]]
        face = m.add_face(ring(0), [ring(.7)[::-1]] if holes and i % 7 == 0 else [])
        face.attrs.update(hidden=i % 7 == 3, color=[1, 0, 1])
        face.interior = i % 11 == 9
    assert group._uses_bulk_transform(len(m.edges), len(m.faces))
    return m


def _placed(mesh, index):
    g = Group(mesh)
    g.xform = QMatrix4x4()
    g.xform.translate(index * 3, .125, -1.25)
    g.xform.rotate(31 * index, .25, .5, 1.)
    g.xform.scale(-1.25 if index % 2 else 2., .75, .00001)
    return g


def _reference(scene, unit):
    # Use the public face iterator and ordinary batch writer. This includes
    # world_mesh's edge-first weld, per-group copies and attribute remapping.
    batches = meshexport.export_triangle_batches(stl._faces(scene))
    scale = 1. / stl.STL_UNITS[unit]
    hypot = _native.qt_hypot()
    if hypot is None:
        pytest.skip("unrecognised Qt length kernel")
    body = b"".join(_native.require().binary_facets(batch, scale, hypot, None)
                    for batch in batches)
    return struct.pack("<I", len(body) // 50) + body


@pytest.mark.parametrize("unit", ["m", "mm", "ft"])
@pytest.mark.parametrize("holes", [False, True])
def test_world_weld_mirrors_holes_and_mixed_runs(tmp_path, monkeypatch, unit, holes):
    s = Scene()
    tri = [V(0, 0, 0), V(1, 0, 0), V(1, 1, 0)]
    s.mesh.add_face(tri)
    mesh = _solid(holes=holes)
    small = Group()
    small.mesh.add_face(tri)
    first, second, last = [_placed(mesh, i) for i in (1, 2, 4)]
    flat = _placed(mesh, 3)
    flat.xform.scale(0., 0., 0.)
    board = _placed(mesh, 5)
    board.billboard = True
    s.groups.extend([first, small, second, flat, board, last])
    expected = _reference(s, unit)
    seen = []
    original = group.world_mesh

    def check(g, *args, **kwargs):
        seen.append(g)
        return original(g, *args, **kwargs)

    monkeypatch.setattr(group, "world_mesh", check)
    path = tmp_path / "mirrors.stl"
    monkeypatch.setattr(stl, "_BATCH_SIZE", 37)
    stl.save_stl(s, path, unit)
    assert path.read_bytes()[80:] == expected
    assert seen == [small]


@pytest.mark.parametrize("mode", ["children", "paint", "curve", "texture", "custom"])
def test_placements_requiring_full_copy(tmp_path, monkeypatch, mode):
    s = Scene()
    m = _solid()
    g = _placed(m, 2)
    s.groups.append(g)
    if mode == "children":
        g.children = [_placed(_solid(), 5)]
    elif mode == "paint":
        m.edges[0].material = {"color": [0., .6, .5]}
    elif mode == "curve":
        m.edges[0].curve = 42
    elif mode == "texture":
        m.faces[0].attrs["texture"] = {"uvw": [.1, 1., 0., 1., .1, .5, 0., 1.]}
    else:
        class Transform(QMatrix4x4):
            pass
        g.xform = Transform(g.xform)
    expected = _reference(s, "in")
    original = group.world_mesh
    seen = []

    def check(placed):
        seen.append(placed)
        return original(placed)

    monkeypatch.setattr(group, "world_mesh", check)
    path = tmp_path / "whole.stl"
    stl.save_stl(s, path, "in")
    assert path.read_bytes()[80:] == expected
    assert seen == [g]


def test_a_late_invalid_map_does_not_truncate_the_destination(tmp_path):
    s = Scene()
    s.groups.extend([_placed(_solid(), i) for i in [2, 3]])
    s.groups[-1].mesh.faces[-1].attrs["texture"] = "bad"
    path = tmp_path / "existing.stl"
    path.write_bytes(b"previous")
    with pytest.raises(AttributeError):
        stl.save_stl(s, path)
    assert path.read_bytes() == b"previous"


def test_reuse_is_scoped_to_one_export(tmp_path):
    s = Scene()
    m = _solid()
    s.groups.extend(_placed(m, i) for i in range(1, 6))
    path = tmp_path / "repeat.stl"
    stl.save_stl(s, path)
    first = path.read_bytes()
    m.faces[-1].loop[-1].position.setZ(-500.)
    expected = _reference(s, "m")
    stl.save_stl(s, path)
    assert path.read_bytes()[80:] == expected
    assert path.read_bytes() != first


def test_a_visibility_hook_can_edit_a_shared_source(tmp_path):
    s = Scene()
    m = _solid()
    s.groups.extend(_placed(m, i) for i in range(1, 6))

    def visible(g):
        m.faces[-1].loop[-1].position.setZ(-s.groups.index(g))
        return True

    s.entity_visible = visible
    expected = _reference(s, "cm")
    path = tmp_path / "visible.stl"
    stl.save_stl(s, path, "cm")
    assert path.read_bytes()[80:] == expected


def test_custom_coordinate_source_is_read_per_instance(tmp_path):
    class Moving(V):
        reads = 0

        def toTuple(self):
            self.reads += 1
            x, y, z = super().toTuple()
            return x, y, z + self.reads

    s = Scene()
    mesh = _solid()
    v = mesh.faces[-1].loop[1]
    p = v.position = Moving(v.position)
    s.groups.extend(_placed(mesh, i) for i in (2, 4, 6))
    expected = _reference(s, "cm")
    reads = p.reads
    p.reads = 0
    path = tmp_path / "custom-source.stl"
    stl.save_stl(s, path, "cm")
    assert p.reads == reads == 3
    assert path.read_bytes()[80:] == expected


def test_later_visibility_callback_can_move_an_unflushed_loose_face(tmp_path):
    s = Scene()
    first = s.mesh.add_face([V(-2., 0., 0.), V(-1., 0., 0.), V(-2., 1., 0.)])
    m = _solid()
    s.groups.extend(_placed(m, i) for i in (2, 4))
    moved = first.loop[0].position

    def visible(entity):
        if entity is s.groups[-1]:
            moved.setZ(7.)
        return True

    s.entity_visible = visible
    expected = _reference(s, "mm")
    moved.setZ(0.)
    path = tmp_path / "mid-read.stl"
    stl.save_stl(s, path, "mm")
    assert moved.z() == 7.
    assert path.read_bytes()[80:] == expected
