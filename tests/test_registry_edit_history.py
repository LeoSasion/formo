# SPDX-License-Identifier: GPL-3.0-or-later
"""Named paint edits don't draw new geometry, even in an active layer."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import history, layers
from core.history import CompoundCommand, EditTexturedMaterialCommand, RestampMaterialCommand
from core.materials import Material
from scripts.formo_workbench import Document


@pytest.fixture
def painted():
    d = Document()
    scene = d.scene
    scene.layers.append(layers.Layer("Active"))
    layers.set_active(scene, "Active")
    old = Material("Old", (.5, .25, .75), {"path": "old.png", "sw": 1., "sh": 2.})
    scene.materials["Old"] = old
    face = scene.mesh.add_face([V(), V(2., 0., 0.), V(0., 1., 0.)])
    face.attrs.update(old.face_attrs())
    scene.mesh.edges[0].material = old.face_attrs()
    try:
        yield d, face
    finally:
        d.close()


def test_registry_edit_does_not_collect_layer_geometry(painted, monkeypatch):
    d, face = painted
    edge = d.scene.mesh.edges[0]
    monkeypatch.setattr(layers, "object_ids", lambda *_: pytest.fail("collected geometry"))
    d.command(dict(op="material_edit", material="Old", name="Other", opacity=.4))
    assert d.history.undo() and d.history.redo()
    assert layers.layer_of(face) == layers.layer_of(edge) == layers.DEFAULT_LAYER
    d._execute(EditTexturedMaterialCommand("Other", None, size=(1., 1., 90.)))
    assert d.history.undo() and d.history.redo()
    assert layers.layer_of(face) == layers.DEFAULT_LAYER
    assert face.attrs["texture"]["rot"] == 90.


def test_mixed_custom_and_followed_edits_keep_drawing_support(painted):
    d, _ = painted
    h = d.history
    change = RestampMaterialCommand("Old", Material("New"))
    change._followers = [object()]
    assert not h._registry_edit(change)
    change._followers = []
    change.do = lambda s: s.mesh.add_edge(V(7., 8., 0.), V(8., 8., 0.))
    assert h.execute(CompoundCommand([change]))
    assert layers.layer_of(d.scene.mesh.edges[-1]) == "Active"

    class Custom(RestampMaterialCommand):
        pass

    assert not h._registry_edit(Custom("Old", Material("New")))
    assert not h._registry_edit(CompoundCommand([
        RestampMaterialCommand("Old", Material("New")),
        history.AddEdgeCommand(V(2., 0., 0.), V(4., 0., 0.))]))


def test_success_does_not_copy_topology(painted, monkeypatch):
    d, face = painted
    old = face.attrs.copy()
    monkeypatch.setattr(type(d.scene.mesh), "capture_state",
                        lambda *_: pytest.fail("copied topology"))
    d.command(dict(op="material_edit", material="Old", name="New"))
    assert face.attrs["mat"] == "New"
    assert d.history.undo() and face.attrs == old
    assert d.history.redo()


def test_rejected_after_restamping_restores_active_mesh(painted, monkeypatch):
    d, face = painted
    mesh = d.scene.mesh
    edge = mesh.edges[0]
    material = edge.material
    face.attrs["opacity"] = None
    state = mesh.capture_state()
    old = list(face.attrs.items())

    def reject(*a, **kw):
        assert face.attrs["mat"] == edge.material["mat"] == "New"
        raise history.CommandRejected("after paint")

    monkeypatch.setattr(RestampMaterialCommand, "_count_meshes", reject)
    assert not d.history.execute(RestampMaterialCommand("Old", Material("New")))
    assert d.history.last_rejected == "after paint"
    assert not d.history.undo_stack
    assert list(face.attrs.items()) == old and edge.material is material
    assert mesh.capture_state() == state


def test_custom_edits_still_restore_real_geometry(painted):
    d, face = painted
    mesh = d.scene.mesh
    before = mesh.capture_state()
    cmd = RestampMaterialCommand("Old", Material("New"))

    def destructive(s):
        s.mesh.clear()
        raise history.CommandRejected("extension")

    cmd.do = destructive
    assert not d.history.execute(CompoundCommand([cmd]))
    assert d.history.last_rejected == "extension"
    assert mesh.capture_state() == before and mesh.faces == [face]


@pytest.mark.parametrize("hook", ["_capture", "_count_meshes", "batch_undo"])
def test_custom_material_hooks_restore_unrelated_targets(painted, hook):
    from core.group import Group

    d, _ = painted
    outer = Group()
    d.scene.groups.append(outer)
    edge = outer.mesh.add_edge(V(0., 0., 1.), V(1., 0., 1.))
    sand = Material("Sand", texture={"path": "sand.png", "sw": 1., "sh": 2.})
    d.scene.materials["Sand"] = sand
    texture = sand.texture
    change = RestampMaterialCommand("Old", Material("New"))
    batch = CompoundCommand([change])

    def reject(*_args, **_kwargs):
        edge.material = {"mat": "New"}
        texture["path"] = "interrupted.png"
        raise history.CommandRejected("extension aborted")

    if hook == "batch_undo":
        d._execute(batch)
        batch.undo = reject
        with pytest.raises(history.CommandRejected, match="extension aborted"):
            d.history.undo()
        assert d.history.undo_stack == [batch]
    else:
        setattr(change, hook, reject)
        assert not d.history.execute(batch)
        assert d.history.last_rejected == "extension aborted"
        assert d.history.undo_stack == []
    assert d.history.redo_stack == []
    assert edge.material is None
    assert sand.texture is texture and texture["path"] == "sand.png"
