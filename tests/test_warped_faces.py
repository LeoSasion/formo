# SPDX-License-Identifier: GPL-3.0-or-later
"""Planarity in the editor, including changes to adjacent faces during a fold."""
import math

from PySide6.QtGui import QVector3D as V

from core._native import native
from core.mesh import Mesh
from core.topology import _LINE_GAP, fold_nonplanar_faces, is_planar


def test_original_order_breaks_farthest_ties():
    x, y, z = (5, 0, 0), (4, 3, 0), (1, 0, 4)
    threshold = 2.98
    o = (0., 0., 0.)
    rows = [[o, x, y, z], [o, y, x, z]]
    assert native.warped_faces(rows, threshold, _LINE_GAP) == [0]
    assert not is_planar([V(*p) for p in rows[0]], threshold)
    assert is_planar([V(*p) for p in rows[1]], threshold)


def test_original_order_breaks_equal_cross_products():
    o, a = (0., 0., 0.), (6., 0., 0.)
    b, c, d = (0., 3., 4.), (0., 4., 3.), (0., 0., 4.)
    assert native.warped_faces([[o, a, b, c, d], [o, a, c, b, d]], 2.8, _LINE_GAP) == [1]


def test_closed_boundary_and_triangle_rules():
    height = 2.**-10
    row = [V(), V(2, 0, 0), V(0, 1, 0), V(.5, .25, height)]
    assert is_planar(row, height)
    assert not is_planar(row, math.nextafter(height, 0.))
    assert not is_planar(row, float('nan'))
    assert is_planar(row[:3])
    same = [V(), V(1, 0, 0), V(2, 0, 0)]
    assert not is_planar(same)
    assert not is_planar(same + [V(4, 0, 0)])
    assert not is_planar(row[:3] + [V(float('nan'), 0, 0)], float('inf'))
    assert native.warped_faces([[], [p.toTuple() for p in same]], height, _LINE_GAP) == []


def test_holes_participate_in_warped_face_test():
    outer = [V(), V(4, 0, 0), V(0, 4, 0)]
    hole = [V(.25, .25, 0), V(.25, 1, .002), V(1, .25, 0)]
    rows = [[v.toTuple() for v in r] for r in (outer, hole, outer + hole)]
    assert native.warped_faces(rows, .001, _LINE_GAP) == [2]
    mesh = Mesh()
    face = mesh.add_face(outer, [hole])
    face.attrs["mat"] = "glass"
    assert fold_nonplanar_faces(mesh) == [face]
    assert all(f.attrs["mat"] == "glass" for f in mesh.faces)


def test_replacing_earlier_faces_does_not_shift_later_targets():
    mesh = Mesh()
    targets = []
    for j in range(526):
        x = j*2
        z = float(j in (0, 3, 255, 256, 257, 510, 524))
        ring = [V(x, 0, 0), V(x+1, 0, 0), V(x+1, 1, z), V(x, 1, 0)]
        face = mesh.add_face(ring)
        face.attrs["code"] = j
        if z:
            targets.append(face)
    unwarped = [f for f in mesh.faces if f not in targets]
    assert fold_nonplanar_faces(mesh) == targets
    assert mesh.faces[:len(unwarped)] == unwarped
    assert [f.attrs["code"] for f in mesh.faces[len(unwarped):]] == [
        f.attrs["code"] for f in targets for _ in range(2)]
    assert fold_nonplanar_faces(mesh) == []
