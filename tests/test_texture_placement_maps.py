# SPDX-License-Identifier: GPL-3.0-or-later
"""Several faces of a placed prototype share one world mapping per operation."""
import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core.group import Group, _TransformedAttrs, world_mesh
from core.history import ExplodeGroupCommand, History
from core.mesh import Mesh
from core.scene import Scene


class Counted(QMatrix4x4):
    def __init__(self):
        super().__init__()
        self.calls = 0

    def inverted(self):
        self.calls += 1
        return super().inverted()


def painted():
    m = Mesh()
    tex = dict(path="stone.png", uvw=[1., 0., 0., 0., 0., 1., 0., 0.])
    for x in range(0, 24, 2):
        face = m.add_face([V(x, 0, 0), V(x+1, 0, 0), V(x, 1, 0)])
        face.attrs["texture"] = tex
    g = Group(m)
    g.xform = Counted()
    g.xform.translate(2., 3., 0.)
    return g


@pytest.mark.parametrize("singular", (False, True))
def test_explicit_maps_share_the_inverse_without_sharing_changes(singular):
    g = painted()
    if singular:
        g.xform.scale(1., 1., 0.)
    transform = _TransformedAttrs(g.xform)
    plain = {"texture": {"width": 2.}}
    unset = transform(plain)
    assert unset is not plain and unset["texture"] is plain["texture"]
    assert g.xform.calls == 0
    mapped = [transform(f.attrs) for f in g.mesh.faces]
    assert g.xform.calls == 1
    uvw = g.mesh.faces[0].attrs["texture"]["uvw"]
    if singular:
        assert all(item["texture"]["uvw"] is uvw for item in mapped)
    else:
        assert len({id(item["texture"]["uvw"]) for item in mapped}) == len(mapped)
        assert all(item["texture"]["uvw"][3::4] == [-2., -3.] for item in mapped)
    assert uvw[3::4] == [0., 0.]


def test_explode_one_inverse_on_each_history_pass():
    g = painted()
    s = Scene()
    h = History(s)
    s.groups.append(g)
    assert h.execute(ExplodeGroupCommand(g))
    assert g.xform.calls == 1
    assert all(f.attrs["texture"]["uvw"][3::4] == [-2., -3.] for f in s.mesh.faces)
    assert h.undo()
    assert g.mesh.faces[0].attrs["texture"]["uvw"][3::4] == [0., 0.]
    assert h.redo()
    assert g.xform.calls == 2


def test_merged_copy_reads_current_matrix_even_when_reused():
    g = painted()
    parent = Group(Mesh())
    parent.children.append(g)
    for offset in (2., 3.):
        merged = world_mesh(parent)
        assert len(merged.faces) == 12
        assert all(f.attrs["texture"]["uvw"][3] == -offset for f in merged.faces)
        g.xform.translate(1., 0., 0.)
    assert g.xform.calls == 2
