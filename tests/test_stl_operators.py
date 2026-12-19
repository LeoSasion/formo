# SPDX-License-Identifier: GPL-3.0-or-later
"""A foreign mapping may edit a different component during a read."""
from PySide6.QtGui import QMatrix4x4, QVector3D as V
import pytest

from core import _native
from core.group import Group
from core.mesh import Mesh
from core.scene import Scene
from formats import stl, meshexport


def _mesh(n):
    m = Mesh()
    for i in range(n):
        m.add_face([V(2*i, 0., .5), V(2*i+1, 0., 0.), V(2*i+1, 1., 0.)])
    return m


@pytest.mark.parametrize("n", [1, 176])
@pytest.mark.parametrize("target", ["prototype", "loose"])
def test_foreign_transform_can_modify_an_existing_component(tmp_path, n, target):
    key = _native.qt_hypot()
    if key is None:
        pytest.skip("calibrated normal unavailable")
    s = Scene()
    m = _mesh(n)
    s.mesh = _mesh(1)
    moved = (s.mesh if target == "loose" else m).faces[0].loop[0].position

    class Transform(QMatrix4x4):
        def map(self, p):
            moved.setZ(5.)
            return super().map(p)

    for i in range(5):
        g = Group(_mesh(1) if i == 2 else m)
        g.xform = Transform() if i == 2 else QMatrix4x4()
        g.xform.translate(float(i), 1., -1.)
        s.groups.append(g)
    expected = b"".join(_native.require().binary_facets(batch, 1., key, None)
                        for batch in meshexport.export_triangle_batches(stl._faces(s)))
    assert moved.z() == 5.
    moved.setZ(.5)
    path = tmp_path / "changed.stl"
    stl.save_stl(s, path)
    assert path.read_bytes()[84:] == expected


@pytest.mark.parametrize("detached", [True, False])
def test_foreign_coordinate_conversion_can_move_an_earlier_prototype(tmp_path, detached):
    key = _native.qt_hypot()
    if key is None:
        pytest.skip("calibrated normal unavailable")
    from core.mesh import Vertex
    s = Scene()
    m = _mesh(1)
    moved = m.faces[0].loop[0].position

    class Moving(V):
        def toTuple(self):
            moved.setZ(7.)
            return super().toTuple()

    large = _mesh(176)
    if detached:
        large.faces[-1].loop[1] = Vertex(V(300., 0., .5))
    v = large.faces[-1].loop[1]
    v.position = Moving(v.position)
    for i, src in enumerate([m, m, large, m, m]):
        g = Group(src)
        g.xform = QMatrix4x4()
        g.xform.translate(i*2., 1., -1.)
        s.groups.append(g)
    expected = b"".join(_native.require().binary_facets(batch, 1., key, None)
                        for batch in meshexport.export_triangle_batches(stl._faces(s)))
    assert moved.z() == 7.
    moved.setZ(.5)
    path = tmp_path / "moved.stl"
    stl.save_stl(s, path)
    assert path.read_bytes()[84:] == expected
