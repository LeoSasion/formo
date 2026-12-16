# SPDX-License-Identifier: GPL-3.0-or-later
"""Workbench metadata actions use model transactions without touching the user's geometry."""
import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D

from core import layers
from core.group import Group
from formats import igz
from scripts.workbench_model_api import ModelBatch
from tests.test_formo_model_api import WALL, apply, document, recipe  # noqa: F401
from tests.test_formo_model_events import poll, query
from tests.test_formo_workbench import request_workbench  # noqa: F401


def menu(doc, **command):
    doc.command(command)
    doc.api_generation += 1


def create():
    return [
        *WALL, {"op": "make_component", "target": {"ref": "wall"}},
        {"op": "place_instances", "target": {"ref": "wall"},
         "origins": [[0, 0, 3000], [6000, 0, 3000]]},
        {"op": "define_layer", "name": "Plan"},
    ]


def test_desktop_group_attributes_and_shared_events_have_the_same_revision(request_workbench):
    request = request_workbench
    flags = {"X-Formo-Client": "desktop"}
    state = request("/api/session?sync=1", {"kind": "new"}, **flags)
    path = "/api/session/" + state["session"]
    result = request(path + "/model", recipe("apply", create(), state["revision"]), **flags)
    a, b, c = result["events"][0]["changes"]["created"]

    def change(previous, op, **args):
        return request(path + "/command?base=" + previous["revision"], {"op": op, **args}, **flags)

    one = change(result, "object_rename", id=a, name="  底座  ")
    two = change(one, "object_batch_rename", names={c: "东", a: "底座", b: "西"})
    three = change(two, "object_layer", ids=[b, c, c], layer="Plan")
    back = change(three, "undo")
    forward = change(back, "redo")
    page, = request(path + "/model", query(result["revision"]), **flags)["results"]
    assert page["next"] == forward["revision"] and not page["more"]
    assert [e["revision"] for e in page["items"]] == [
        x["revision"] for x in (one, two, three, back, forward)]
    assert [e["changes"]["updated"] for e in page["items"]] == [[a], [c, b], [b, c], [b, c], [b, c]]
    assert [e["action"] for e in page["items"]] == ["apply", "apply", "apply", "undo", "redo"]
    results = request(path + "/model", recipe("query", [
        {"op": "get", "target": {"id": key}} for key in (a, b, c)], forward["revision"]), **flags)["results"]
    groups = [r["object"] for r in results]
    assert [g["name"] for g in groups] == ["底座", "西", "东"]
    assert [g["layer"] for g in groups] == [None, "Plan", "Plan"]
    assert all(g["prototype_id"] == a for g in groups)


@pytest.mark.parametrize("op", ["object_rename", "object_batch_rename", "object_layer"])
def test_late_menu_failure_never_publishes_or_retries_an_edit(document, monkeypatch, op):
    doc = document
    made = apply(doc, create())
    a, b, c = doc.scene.groups
    data = {"object_rename": {"id": a.uid, "name": "East"},
            "object_batch_rename": {"names": {a.uid: "East", b.uid: "West"}},
            "object_layer": {"ids": [c.uid, a.uid], "layer": "Plan"}}[op]
    doc.scene.selection.add(c)
    before = (doc.history.state, doc.scene.version, doc.revision)
    state = [(g.name, g.layer, g.mesh, g.xform, g.material) for g in doc.scene.groups]
    attempted = []

    def interrupt():
        attempted.append(type(doc.history.undo_stack[-1]))
        raise RuntimeError("reject publication")

    with monkeypatch.context() as m:
        m.setattr(doc.history, "_rebind_dimensions", interrupt)
        with pytest.raises(ValueError, match="commit"):
            doc.command({"op": op, **data})
    assert attempted == [ModelBatch]
    assert before == (doc.history.state, doc.scene.version, doc.revision)
    assert [(g.name, g.layer, g.mesh, g.xform, g.material) for g in doc.scene.groups] == state
    assert len(doc.history.undo_stack) == 1 and not doc.history.redo_stack
    assert poll(doc, made["revision"])["results"][0]["items"] == []
    assert doc.scene.selection == {c}
    menu(doc, op=op, **data)
    assert isinstance(doc.history.undo_stack[-1], ModelBatch)
    assert len(poll(doc, made["revision"])["results"][0]["items"]) == 1
    menu(doc, op="undo")
    assert [(g.name, g.layer, g.mesh, g.xform, g.material) for g in doc.scene.groups] == state


def test_renaming_needs_no_geometry_and_replay_owns_only_the_edited_field(document):
    doc = document
    apply(doc, create())
    a, b, c = doc.scene.groups
    vertex = doc.scene.mesh.add_edge(QVector3D(), QVector3D(1, 2, 3)).v0
    original = vertex.position.toTuple
    reads = []

    def record():
        reads.append(True)
        return original()

    vertex.position.toTuple = record
    try:
        menu(doc, op="object_batch_rename", names={b.uid: "窗", a.uid: "门"})
        assert (b.name, a.name) == ("窗", "门")
        assert isinstance(doc.history.undo_stack[-1], ModelBatch)
        # Re-entering a group can temporarily replace its placement matrix.
        actual = QMatrix4x4()
        actual.translate(4, 0, 0)
        a.xform = actual
        menu(doc, op="undo")
        assert a.xform is actual and a.name == "Wall"
        menu(doc, op="redo")
        assert a.xform is actual and (b.name, a.name) == ("窗", "门")
        assert b.mesh is c.mesh is a.mesh
        assert not reads
    finally:
        del vertex.position.toTuple


def test_layer_menu_accepts_faces_and_groups_together_and_respects_locked_destinations(document):
    doc = document
    apply(doc, create())
    a, b, c = doc.scene.groups
    face = doc.scene.mesh.add_face([QVector3D(), QVector3D(2, 0, 0), QVector3D(1, 1, 0)])
    doc.snapshot("check")
    doc.command(dict(op="object_layer", ids=[b.uid, doc.face_ids[face]], layer="Plan"))
    assert b.layer == "Plan" and layers.layer_of(face) == "Plan"
    assert a.layer is None and c.layer is None
    doc.command(dict(op="undo"))
    assert b.layer is None and layers.layer_of(face) == layers.DEFAULT_LAYER

    doc.scene.layer("Plan").locked = True
    cmd = {"op": "assign_layer", "target": {"id": a.uid}, "layer": "Plan"}
    assert apply(doc, [cmd])["error"]["code"] == "layer"
    doc.command(dict(op="object_layer", id=a.uid, layer="Plan"))
    assert a.layer == "Plan" and doc.scene.layer("Plan").locked
    doc.command(dict(op="undo"))
    assert a.layer is None


def test_group_menu_does_not_change_hidden_names_or_existing_model_fields_by_accident(document, tmp_path):
    doc = document
    apply(doc, create())
    a, b, c = doc.scene.groups
    a.hidden = True
    b.ifc = {"class": "IfcSlab", "name": "Podium"}
    b.children = [Group(name="Nested")]
    b.children[0].layer = "Plan"
    doc.command(dict(op="object_batch_rename", names={b.uid: "窗", a.uid: "门"}))
    assert a.hidden and a.name == "门" and b.name == "窗"
    doc.command(dict(op="undo"))
    assert a.hidden and a.name == "Wall"
    label = "长" * 240
    doc.command(dict(op="object_rename", id=c.uid, name=label))
    assert c.name == label
    menu(doc, op="object_layer", ids=[b.uid, b.uid], layer="Plan")
    assert b.layer == "Plan" and b.ifc["name"] == "Podium" and b.children[0].name == "Nested"
    assert isinstance(doc.history.undo_stack[-1], ModelBatch)
    menu(doc, op="undo")
    assert b.layer is None and b.children[0].layer == "Plan"
    menu(doc, op="redo")
    file = tmp_path / "batch.fm"
    igz.save_scene(doc.scene, file)
    from core.scene import Scene
    loaded = Scene()
    igz.load_into(loaded, file)
    first, second, last = loaded.groups
    assert first.hidden and first.uid == a.uid and last.name == label
    assert second.uid == b.uid and second.layer == "Plan" and second.ifc == b.ifc
    assert second.children[0].name == "Nested" and second.children[0].layer == "Plan"


@pytest.mark.parametrize("op", ["object_rename", "object_batch_rename", "object_layer"])
@pytest.mark.parametrize("lock", ["object", "layer", "owner"])
def test_locked_group_in_a_menu_selection_rejects_every_write(document, op, lock):
    doc = document
    made = apply(doc, create())
    a, b, c = doc.scene.groups
    if lock == "object":
        c.locked = True
    elif lock == "layer":
        doc.scene.layers.append(layers.Layer("Private", locked=True))
        c.layer = "Private"
    else:
        c.owner = Group()
        c.owner.locked = True
    state = doc.history.state
    original = [(g.name, g.layer) for g in (a, b, c)]
    data = {"object_rename": {"id": c.uid, "name": "East"},
            "object_batch_rename": {"names": {b.uid: "West", c.uid: "East"}},
            "object_layer": {"ids": [a.uid, b.uid, c.uid], "layer": "Plan"}}[op]
    with pytest.raises(ValueError, match="Choose"):
        doc.command({"op": op, **data})
    assert [(g.name, g.layer) for g in (a, b, c)] == original
    assert doc.history.state == state and made["revision"] == doc.revision
    assert not poll(doc, doc.revision)["results"][0]["items"]


def test_shared_resource_is_resolved_once_per_step_after_checking_source_access(document, monkeypatch):
    from scripts.workbench_model_api import _LiveScene

    doc = document
    made = apply(doc, [*create(), {"op": "define_material", "name": "Red", "rgb": [255, 0, 0]}])
    targets = [{"id": key} for key in made["events"][0]["changes"]["created"]]
    calls = []
    original_layer, original_material = _LiveScene.layer, _LiveScene.material

    def layer(view, name):
        calls.append(("layer", name))
        return original_layer(view, name)

    def material(view, name):
        calls.append(("material", name))
        return original_material(view, name)

    monkeypatch.setattr(_LiveScene, "layer", layer)
    monkeypatch.setattr(_LiveScene, "material", material)
    new_layer = {"op": "edit_objects", "targets": targets,
                 "edit": {"op": "assign_layer", "layer": "Plan"}}
    paint = {"op": "edit_objects", "targets": targets, "edit": {"op": "paint", "material": "Red"}}
    doc.scene.groups[0].locked = True
    err = apply(doc, [new_layer, paint])["error"]
    assert (err["code"], err["step"], err["item"]) == ("locked", 0, 0) and not calls
    doc.scene.groups[0].locked = False
    assert apply(doc, [new_layer, paint, new_layer])["ok"]
    assert calls == [("layer", "Plan"), ("material", "Red"), ("layer", "Plan")]
    assert all(g.layer == "Plan" and g.material["mat"] == "Red" for g in doc.scene.groups)
    doc.scene.layer("Plan").locked = True
    assert apply(doc, [paint])["error"]["code"] == "locked"
    assert len(calls) == 3
