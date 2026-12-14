# SPDX-License-Identifier: GPL-3.0-or-later
"""Overlap candidates preserve the insertion order needed by plane reconstruction."""
import math

import pytest
from PySide6.QtGui import QVector3D as V

from core._native import native
from core.group import Group
from core.history import ExplodeGroupCommand, History
from core.mesh import Mesh
from core.scene import Scene


TOL = 0.0001
BASE = (0., 0., 0., 1., 1., 0.)


def test_global_margin_precedes_flat_axis_exception():
    upper = (0., 0., 12., 1., 1., 12.)
    touching = (1., 0., 0., 2., 1., 0.)
    assert native.MergeBoxes([upper], TOL).candidates(BASE) == []
    boxes = [upper, touching, BASE, upper, touching, BASE]
    assert native.MergeBoxes(boxes, TOL).candidates(BASE) == [0, 2, 3, 5]


def test_strict_overlap_margin_and_flat_cutoff():
    window = (0., 0., 0., 1., 1., TOL)
    left = math.nextafter(1. - TOL, 0.)
    boxes = [(x, 0., 0., 2., 1., 0.) for x in (left, 1. - TOL, 1.)]
    assert native.MergeBoxes(boxes, TOL).candidates(BASE) == [0]
    assert native.MergeBoxes(boxes, TOL).candidates(window) == []
    with pytest.raises((TypeError, ValueError)):
        native.MergeBoxes([BASE[:-1]], TOL)


def panel(mesh, x, y, z):
    return mesh.add_face([V(x, y, z), V(x+1, y, z), V(x+1, y+1, z), V(x, y+1, z)])


def test_disjoint_heights_and_seams_survive_real_explode_history():
    scene = Scene()
    history = History(scene)
    other = Mesh()
    for i in range(80):
        panel(scene.mesh, i * 3, 0, 0)
        panel(other, i * 3, 0, 2 if i % 2 else -2)
    panel(other, 1, 0, 0)
    g = Group(other)
    scene.groups.append(g)
    before = scene.mesh.capture_state()
    assert history.execute(ExplodeGroupCommand(g))
    assert len(scene.mesh.faces) == 161
    assert history.undo() and scene.mesh.capture_state() == before
    assert history.redo() and len(scene.mesh.faces) == 161
    assert history.undo() and scene.groups == [g]
