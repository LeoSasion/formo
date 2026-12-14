# SPDX-License-Identifier: GPL-3.0-or-later
"""Layer-only work leaves mesh identity, active layer and rollback intact."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import layers
from core.history import CommandRejected
from scripts import formo_workbench as wb


def setup_doc():
    doc = wb.Document()
    scene = doc.scene
    scene.layers.extend([layers.Layer("Active"), layers.Layer("Other", locked=True)])
    layers.set_active(scene, "Active")
    face = scene.mesh.add_face([V(), V(3, 0, 0), V(0, 6, 0)])
    layers.assign_layer(face, "Active")
    scene.selection.add(face)
    return doc, face


def fail(*args, **kwargs):
    pytest.fail("a layer control traversed the mesh")


CONTROLS = (
    dict(op="layer_add", name="New"),
    dict(op="layer_color", layer="Active", rgba=[45, 88, 91, 200]),
    dict(op="layer_lock", layer="Active", locked=True),
    dict(op="layer_active", layer="Other"),
    dict(op="layer_visible", layer="Active", visible=False),
)


@pytest.mark.parametrize("args", CONTROLS)
def test_layer_display_assigns_no_geometry(monkeypatch, args):
    doc, face = setup_doc()
    try:
        scene = doc.scene
        mesh = scene.mesh
        capture = mesh.capture_state
        before = capture()
        monkeypatch.setattr(mesh, "_capture_state", fail)
        monkeypatch.setattr(layers, "object_ids", fail)
        monkeypatch.setattr(layers, "auto_ids", fail)
        doc.command(args.copy())
        assert layers.layer_of(face) == "Active" and len(doc.history.undo_stack) == 1
        for _ in range(2):
            doc.command({"op": "undo"})
            assert layers.active_layer(scene) == "Active"
            doc.command({"op": "redo"})
        monkeypatch.undo()
        assert scene.mesh is mesh and capture() == before
    finally:
        doc.close()


@pytest.mark.parametrize("args", CONTROLS)
@pytest.mark.parametrize("error", (CommandRejected, RuntimeError))
def test_failure_after_control_write(monkeypatch, args, error):
    doc, face = setup_doc()
    try:
        scene, history = doc.scene, doc.history
        original = scene.layers.copy()
        original_state = layers.layer_state(scene)
        snapshot = scene.mesh.capture_state()

        def interrupted(*args, **kwargs):
            raise error("interrupted control")

        monkeypatch.setattr(history, "_tag_new_objects", interrupted)
        monkeypatch.setattr(history, "_log_failure", lambda *args: None)
        with pytest.raises(ValueError, match="interrupted control"):
            doc.command(args.copy())
        assert scene.layers == original and layers.layer_state(scene) == original_state
        assert scene.layer("Active").color is None
        assert scene.mesh.capture_state() == snapshot
        assert not history.undo_stack and not history.redo_stack
        if error is CommandRejected:
            assert scene.selection == {face}
        else:
            assert not scene.selection
    finally:
        doc.close()


def test_renames_and_custom_edits_keep_the_mesh_guard(monkeypatch):
    doc, face = setup_doc()
    try:
        scene, mesh = doc.scene, doc.scene.mesh
        calls = []
        original = mesh.capture_state

        def capture():
            calls.append(1)
            return original()

        monkeypatch.setattr(mesh, "capture_state", capture)
        doc.command(dict(op="layer_rename", layer="Active", name="Walls"))
        assert calls == [1] and layers.layer_of(face) == "Walls"
        doc.command(dict(op="undo"))
        assert layers.layer_of(face) == "Active"
        before = original()

        def custom(sc):
            sc.mesh.clear()
            raise CommandRejected("custom")

        cmd = wb.EditLayerCommand("layer_add", "Changed")
        cmd.do = custom
        assert not doc.history.execute(cmd)
        assert original() == before and len(calls) == 2
    finally:
        doc.close()
