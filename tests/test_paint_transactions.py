# SPDX-License-Identifier: GPL-3.0-or-later
"""Applying an existing material cannot create geometry or assign a layer."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import history, layers
from core.group import Group
from core.history import CompoundCommand, History
from core.materials import Material
from core.scene import Scene
from scripts.workbench_materials import _paint_commands


def _paint():
    scene = Scene()
    face = scene.mesh.add_face([V(), V(2., 0., 0.), V(0., 2., 0.)])
    face.attrs.update(back={"mat": "retained"}, color=[1., .5, .1], layer="Base")
    edge = scene.mesh.edges[0]
    edge.material = {"mat": "edge"}
    group = Group(name="g")
    group.material = {"mat": "group"}
    scene.groups.append(group)
    scene.layers.extend([layers.Layer("New"), layers.Layer("Base")])
    layers.set_active(scene, "New")
    mat = Material("Stucco", (.8, .2, .35), opacity=.72)
    scene.materials[mat.name] = mat
    return scene, face, edge, group, mat


def test_paint_never_tags_unchanged_geometry(monkeypatch):
    scene, face, edge, group, mat = _paint()
    cmd = CompoundCommand(_paint_commands([face, edge], [group], mat))
    h = History(scene)
    old = face.attrs.copy()
    monkeypatch.setattr(layers, "object_ids", lambda *_: pytest.fail("scanned loose faces"))
    assert h.execute(cmd)
    for _ in range(2):
        assert face.attrs["mat"] == edge.material["mat"] == group.material["mat"] == mat.name
        assert face.attrs["layer"] == "Base"
        assert face.attrs["back"] is old["back"]
        assert h.undo() and face.attrs == old
        assert edge.material == {"mat": "edge"} and group.material == {"mat": "group"}
        assert h.redo()


def test_registration_override_and_subclass_do_not_bypass_general_history():
    scene, face, _, _, material = _paint()
    assert not History._paint_only(CompoundCommand(
        _paint_commands([face], [], material, register=True)))

    class Other(history.SetFaceColorCommand):
        pass

    assert not History._paint_only(CompoundCommand([Other([face], None)]))
    cmd = CompoundCommand(_paint_commands([face], [], material))
    cmd.commands[0].do = lambda scene: None
    assert not History._paint_only(cmd)

@pytest.mark.parametrize("exc", [RuntimeError, history.CommandRejected])
def test_interrupted_paint_restores_all_targets_without_geometry(monkeypatch, tmp_path, exc):
    scene, face, edge, group, mat = _paint()
    pieces = _paint_commands([face, edge], [group], mat)
    # Change the group and edge first. A cache exception then interrupts a face edit.
    cmd = CompoundCommand(pieces[-2:] + pieces[:-2])
    h = History(scene)
    h.error_log = str(tmp_path / "paint.log")
    old = face.attrs.copy()
    original = face.attrs, edge.material, group.material
    vertices = scene.mesh.vertices[:]

    def interrupt(*args):
        raise exc("paint exception")

    monkeypatch.setattr(scene.mesh, "capture_state", lambda: pytest.fail("full mesh copy"))
    monkeypatch.setattr(history, "_dirty_group_chunks", interrupt)
    assert not h.execute(cmd)
    assert not h.undo_stack and not h.redo_stack
    assert face.attrs == old and face.attrs is original[0]
    assert edge.material is original[1] and group.material is original[2]
    assert scene.mesh.vertices == vertices
    assert "paint exception" in (h.last_error or h.last_rejected)

def test_paint_ownership_is_identity_only():
    from core._native import require

    class FaceLike:
        __hash__ = None

        def __eq__(self, other):
            raise AssertionError("painting should never call equality")

    owns = require().owns_paint_targets
    a, b, c = FaceLike(), FaceLike(), FaceLike()
    assert owns([], []) and not owns([], [b])
    assert owns([a, b], [b]) and owns([a, b], [b, a, b])
    assert not owns([a, b], [c]) and not owns([a, b], [a, c])
    assert not owns([a, a, a], [b, b])

def test_single_material_stroke_checks_its_face_ownership_once(monkeypatch):
    scene, face, _, _, material = _paint()
    material.texture = {"path": "paint.jpg", "sw": .5, "sh": .3}
    calls = []
    original = history._dirty_group_chunks

    def notify(sc, faces=None):
        calls.append(tuple(faces))
        original(sc, faces)

    monkeypatch.setattr(history, "_dirty_group_chunks", notify)
    h = History(scene)
    before = face.attrs.copy()
    cmd = CompoundCommand(_paint_commands([face], [], material))
    for step in (lambda: h.execute(cmd), h.undo, h.redo):
        calls.clear()
        scene.mesh._chunk_dirty = scene.mesh._attrs_dirty = False
        assert step()
        assert calls == [(face,)]
        assert scene.mesh._chunk_dirty and scene.mesh._attrs_dirty
        if not h.undo_stack:
            assert face.attrs == before
    assert face.attrs["texture"] == material.texture

    for part in (history.SetFaceOpacityCommand([face], .8),
                 history.SetFaceTextureCommand([face], None)):
        calls.clear()
        part.do(scene)
        part.undo(scene)
        assert calls == [(face,), (face,)]
