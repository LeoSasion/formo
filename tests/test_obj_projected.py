# SPDX-License-Identifier: GPL-3.0-or-later
"""One OBJ material stream can contain both projected and supplied corners."""
from decimal import Decimal

import pytest
from PySide6.QtGui import QVector3D as V

from core._native import native

_NORMAL = (0., 0., 1.)
_MAP = (1., 0., 0., .25, 0., 1., 0., -.5)


def _tri(x=0.):
    return V(x, -0., 0.), V(1., 0., 0.), V(1., 1., 0.)


def _file(tmp_path, mesh, name, names):
    path = tmp_path / name
    mesh.write_indexed(path, "maps.mtl", names)
    return path.read_bytes()


def test_irregular_tail_rejects_the_whole_face(tmp_path):
    tri = _tri()
    mesh = native.ObjMesh()
    for bad in (tri[:2], [*tri], (object(), *tri[1:])):
        assert not mesh.add_projected([tri, bad], V, _NORMAL, 0, affine=_MAP)
    with pytest.raises(ValueError, match="material index"):
        mesh.add_projected([tri], V, _NORMAL, 2, affine=_MAP)
    with pytest.raises(ValueError, match="texture map"):
        mesh.add_projected([tri], V, _NORMAL, 0)
    assert _file(tmp_path, mesh, "actual.obj", []) == _file(
        tmp_path, native.ObjMesh(), "blank.obj", [])
    assert mesh.uv_index((90., 100.)) == 1


@pytest.mark.parametrize("x", [-0., float("nan"), 1.+2.**-23])
def test_projected_faces_and_supplied_corners_share_order(tmp_path, x):
    batched = native.ObjMesh()
    streamed = native.ObjMesh()
    tri = _tri(x)
    for material in (0, 1, 0):
        assert streamed.add_projected([tri, tri], V, _NORMAL, material, affine=_MAP)
        indices = batched.projected_indices([tri, tri], V, affine=_MAP)
        batched.add_corners([p.toTuple() for p in tri]*2, [_NORMAL]*6,
                            indices[0]+indices[1], [material]*2)
        for mesh in (batched, streamed):
            refs = [mesh.uv_index(pair) for pair in ((1.25, -.5), (.25, .5), (2., 4.))]
            mesh.add_corners([p.toTuple() for p in _tri(2.)], [(0., 1., 0.)]*3, refs, [0])
    names = ["oak", "木"]
    assert _file(tmp_path, streamed, "fresh.obj", names) == _file(
        tmp_path, batched, "supplied.obj", names)


def test_keep_a_custom_projection_in_control_of_later_values(tmp_path):
    mesh = native.ObjMesh()
    assert mesh.uv_index((Decimal(".25"), Decimal("-.5"))) == 1
    assert not mesh.add_projected([_tri()], V, _NORMAL, 0, affine=_MAP)
    assert mesh.uv_index((1.25, -.5)) == 2
    assert b"\nf " not in _file(tmp_path, mesh, "live.obj", [])
