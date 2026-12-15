# SPDX-License-Identifier: GPL-3.0-or-later
"""Only standard face readers may share active layer flags."""
import pytest
from PySide6.QtGui import QVector3D

from core import layers
from core.group import Group
from core.mesh import Face, Vertex
from core.scene import Scene
from scripts import formo_workbench as wb


def _mesh():
    scene = Scene()
    scene.layers = [layers.Layer("hide", False), layers.Layer("no edit", True, True)]
    owner = Group()
    owner.layer = "no edit"
    scene._edit_stack = [{"group": owner}]
    scene.edit_group = owner
    vertices = [Vertex(QVector3D(x, y, 0.)) for x, y in ((0., 0.), (1., 0.), (1., 1.))]
    faces = scene.mesh.faces = [Face(vertices) for _ in range(145)]
    return scene, faces


def test_visibility_ties_and_live_inheritance():
    scene, faces = _mesh()
    faces[7].hole_loops = [[v for v in faces[10].loop]]
    for i, face in enumerate(faces):
        face.attrs = dict(layer=(None, "", layers.DEFAULT_LAYER, "no edit", "hide", "xyz")[i%6],
                          hidden=i % 11 == 3)
        face.interior = i % 13 == 8
    for label in ("no edit", "hide", None):
        scene.edit_group.layer = label
        flags = wb._active_face_flags(scene, faces)
        assert flags is not None
        for value, face in zip(flags, faces, strict=True):
            visible, editable = scene.entity_display_state(face)
            assert value == (0 if face.interior else int(visible) + 2*int(editable))


def test_point_method_can_hide_a_later_face_during_coordinate_read():
    scene, faces = _mesh()
    calls = []
    point = faces[0].loop[0].position
    reader = point.toTuple

    def visit():
        calls.append(1)
        faces[-1].attrs.update(hidden=True)
        return reader()

    point.toTuple = visit
    assert wb._active_face_flags(scene, faces) is None
    assert not calls


@pytest.mark.parametrize("field", ["attrs", "loop", "hole_loops", "interior"])
def test_missing_fields_are_not_read_before_the_display_loop(field):
    scene, faces = _mesh()
    delattr(faces[11], field)
    assert wb._active_face_flags(scene, faces) is None


def test_live_class_layer_predicate(monkeypatch):
    scene, faces = _mesh()
    monkeypatch.setattr(Scene, "layer", lambda *args: None)
    assert wb._active_face_flags(scene, faces) is None


def test_unusual_owner_and_memo_do_not_change_visibility():
    scene, faces = _mesh()
    assert wb._active_face_flags(scene, faces)
    old = faces[0]
    assert not scene.entity_display_state(old)[1]
    faces[0] = Face(list(old.loop))
    assert scene.entity_display_state(faces[0])[1]
    assert wb._active_face_flags(scene, faces) is None
