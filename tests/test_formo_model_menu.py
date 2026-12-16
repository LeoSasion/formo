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


@pytest.mark.parametrize("op", ["object_rename", "object_batch_rename", "object_layer",
                                "object_hide", "object_lock", "move", "rotate"])
def test_late_menu_failure_never_publishes_or_retries_an_edit(document, monkeypatch, op):
    doc = document
    made = apply(doc, create())
    a, b, c = doc.scene.groups
    data = {"move": {"ids": [a.uid, c.uid], "delta": [0.5, 0, 1]},
            "rotate": {"ids": [a.uid, c.uid], "angle_deg": 90, "axis": [0, 0, 1], "center": [1, 2, 0]},
            "object_hide": {"ids": [c.uid, a.uid]},
            "object_lock": {"ids": [c.uid, a.uid]},
            "object_rename": {"id": a.uid, "name": "East"},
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
    assert not any(g.hidden or g.locked for g in doc.scene.groups)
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


@pytest.mark.parametrize("op", ["object_rename", "object_batch_rename", "object_layer",
                                "object_hide", "object_lock", "move", "rotate"])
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
    original = [(g.name, g.layer, g.xform.data()) for g in (a, b, c)]
    data = {"move": {"ids": [a.uid, c.uid], "delta": [0.5, 0, 1]},
            "rotate": {"ids": [a.uid, c.uid], "angle_deg": 90, "axis": [0, 0, 1], "center": [1, 2, 0]},
            "object_hide": {"ids": [a.uid, c.uid]},
            "object_lock": {"ids": [a.uid, c.uid]},
            "object_rename": {"id": c.uid, "name": "East"},
            "object_batch_rename": {"names": {b.uid: "West", c.uid: "East"}},
            "object_layer": {"ids": [a.uid, b.uid, c.uid], "layer": "Plan"}}[op]
    with pytest.raises(ValueError, match="Choose"):
        doc.command({"op": op, **data})
    assert [(g.name, g.layer, g.xform.data()) for g in (a, b, c)] == original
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


@pytest.mark.parametrize("sync", [2, 3])
@pytest.mark.parametrize("op", ["move", "rotate"])
def test_transforming_placements_keeps_incremental_snapshots_and_matching_events(request_workbench, sync, op):
    request = request_workbench
    desktop = {"X-Formo-Client": "desktop"}
    doc = request("/api/session?sync=1", {"kind": "new"}, **desktop)
    route = "/api/session/" + doc["session"]
    created = request(route + "/model", recipe("apply", create(), doc["revision"]), **desktop)
    a, b, c = created["events"][0]["changes"]["created"]
    state = request(route + f"?sync={sync}", **desktop)
    origin = state["mesh"]["instance_placements"]
    action = ({"op": "move", "ids": [c, b, c], "delta": [1.25, -2, .5]} if op == "move" else
              {"op": "rotate", "ids": [c, b, c], "center": [1., 2., 3.], "angle_deg": 90, "axis": [0, 0, 1]})
    actions = [action, {"op": "undo"}, {"op": "redo"}]
    revisions = []
    for cmd in actions:
        ack = request(route + f"/command?sync={sync}&base=" + state["revision"], cmd, **desktop)
        state = request(route + f"?sync={sync}", **desktop)
        assert ack["placement_only"] and "group_splices" not in ack
        assert ack["mesh"]["triangles"] == ack["mesh"]["edges"] == []
        assert state["revision"] == ack["revision"]
        revisions.append(state["revision"])
        poses = state["mesh"]["instance_placements"]
        assert ack["mesh"]["instance_placements"] == {b: poses[b], c: poses[c]}
        assert poses[a] == origin[a]
        for uid in (b, c):
            expected = origin[uid][12:15]
            if cmd["op"] != "undo":
                if op == "move":
                    expected = [p + d for p, d in zip(expected, action["delta"], strict=True)]
                else:
                    x, y, z = expected
                    expected = [3. - y, x + 1., z]
                    assert poses[uid][:6] == [0, 1, 0, 0, -1, 0]
            assert poses[uid][12:15] == expected
    page, = request(route + "/model", query(created["revision"]), **desktop)["results"]
    assert [event["action"] for event in page["items"]] == ["apply", "undo", "redo"]
    assert [event["revision"] for event in page["items"]] == revisions
    assert all(event["changes"]["updated"] == [c, b] for event in page["items"])


def test_moved_placement_preserves_rotation_mirror_shared_mesh_and_exact_undo(document, tmp_path):
    from scripts.formo_workbench import Document

    doc = document
    apply(doc, create())
    a, b, c = doc.scene.groups
    assert apply(doc, [{"op": "rotate_z", "target": {"id": b.uid}, "degrees": 270},
                       {"op": "mirror", "target": {"id": c.uid}, "axis": "x"}])["ok"]
    a.xform.translate(.125, -4, 3)
    b.xform.translate(.25, 2, 3)
    c.material = {"mat": "Stone", "back": {"layer": "A"}}
    paint = c.material
    original = [g.xform for g in (a, b, c)]
    delta = QVector3D(.125, -2.5, 3.25)
    transform = QMatrix4x4()
    transform.translate(delta)
    expected = [(transform * x).data() for x in original]
    mesh = a.mesh
    marker = doc.revision
    selected = [c.uid, a.uid, b.uid]
    menu(doc, op="move", ids=[*selected, a.uid], delta=list(delta.toTuple()))
    assert isinstance(doc.history.undo_stack[-1], ModelBatch)
    assert doc.scene.selection == {a, b, c}
    assert [g.xform.data() for g in doc.scene.groups] == expected
    assert all(g.mesh is mesh for g in (a, b, c)) and c.material is paint
    assert poll(doc, marker)["results"][0]["items"][0]["changes"]["updated"] == selected
    menu(doc, op="undo")
    assert all(g.xform is x for g, x in zip(doc.scene.groups, original, strict=True))
    menu(doc, op="redo")
    assert [g.xform.data() for g in doc.scene.groups] == expected
    assert c.material is paint
    path = tmp_path / "moved.fm"
    igz.save_scene(doc.scene, path)
    reopened = Document(path)
    try:
        assert [g.xform.data() for g in reopened.scene.groups] == expected
        assert [g.uid for g in reopened.scene.groups] == [a.uid, b.uid, c.uid]
        assert len({g.mesh for g in reopened.scene.groups}) == 1
    finally:
        reopened.close()


@pytest.mark.parametrize("kind", ["tilted", "scaled", "children", "copy"])
def test_broader_move_semantics_stay_in_one_workbench_command(document, kind):
    doc = document
    apply(doc, create())
    a, b, c = doc.scene.groups
    if kind == "tilted":
        c.xform.rotate(37., 1., 0., 0.)
    elif kind == "scaled":
        c.xform.scale(1., 2., 3.)
    elif kind == "children":
        c.adopt([Group()])
    before = [g.xform.data() for g in (a, b, c)]
    delta = QMatrix4x4()
    delta.translate(1., 2., 3.)
    moved = [(delta * g.xform).data() for g in (a, c)]
    menu(doc, op="move", ids=[a.uid, c.uid], delta=[1., 2., 3.], copy=kind == "copy")
    assert not isinstance(doc.history.undo_stack[-1], ModelBatch)
    assert len(doc.history.undo_stack) == 2
    if kind == "copy":
        assert len(doc.scene.groups) == 5 and [g.xform.data() for g in (a, b, c)] == before
    else:
        assert [g.xform.data() for g in (a, c)] == moved and b.xform.data() == before[1]
    menu(doc, op="undo")
    assert [g.xform.data() for g in doc.scene.groups] == before


def test_moving_a_wall_with_a_separate_cutting_window_heals_and_restores_its_hole(document):
    from core import openings
    from core.history import InsertGroupCommand
    from tests.test_cut_opening_1272 import _holes, _state, _wall_group, _window

    doc = document
    wall = _wall_group(at=QVector3D())
    window = _window()
    for group in (wall, window):
        doc._execute(InsertGroupCommand(group))
    assert openings.made(window)["host"] == wall.uid and _holes(wall.mesh) == 2
    initial = _state(wall.mesh)
    menu(doc, op="move", id=wall.uid, delta=[0., 3., 0.])
    assert not isinstance(doc.history.undo_stack[-1], ModelBatch)
    assert _holes(wall.mesh) == 0 and openings.made(window)["host"] is None
    assert openings.made(window)["uid"] == window.uid and openings.wants_opening(window)
    menu(doc, op="undo")
    assert _state(wall.mesh) == initial and openings.made(window)["host"] == wall.uid
    menu(doc, op="redo")
    assert _holes(wall.mesh) == 0 and openings.made(window)["host"] is None
    assert openings.made(window)["uid"] == window.uid and openings.wants_opening(window)


@pytest.mark.parametrize("angle", [-270, -180, -90, 90, 180, 270])
@pytest.mark.parametrize("direction", [-1, 1])
@pytest.mark.parametrize("coordinate", ["x", "y", "z"])
def test_turn_matches_tool_and_recipe_across_orientations(document, angle, direction, coordinate):
    from core.history import rotation_matrix

    doc = document
    apply(doc, create())
    a, b, c = doc.scene.groups
    assert apply(doc, [{"op": "rotate_z", "target": {"id": b.uid}, "degrees": 270},
                       {"op": "mirror", "target": {"id": c.uid}, "axis": "x"}])["ok"]
    b.xform.translate(0.25, -0.5, 0.75)
    if coordinate != "z":
        b.xform.rotate(90., 0., 1., 0.)
        c.xform.rotate(270., 1., 0., 0.)
    c.material = {"mat": "Stone", "back": {"layer": "A"}}
    paint = c.material
    original = [g.xform for g in (a, b, c)]
    selected = [c.uid, a.uid, b.uid]
    targets = [{"id": uid} for uid in selected]
    center = [1.25, -2., 14.75]
    axis = [direction * 2. if k == coordinate else 0. for k in "xyz"]
    matrix = rotation_matrix(QVector3D(*center), QVector3D(*axis), angle)
    expected = [(matrix * m).data() for m in original]
    change = ({"op": "rotate_z", "degrees": angle * direction, "pivot": [1250, -2000]}
              if coordinate == "z" else {"op": "rotate", "axis": coordinate,
                                         "degrees": angle * direction, "pivot": [1250, -2000, 14750]})
    edits = [{"op": "edit_objects", "targets": targets, "edit": change}]
    reads = [{"op": "get", "target": target} for target in targets]
    predicted = apply(doc, edits + reads, action="preview", access=False)
    assert predicted["ok"] and len(doc.history.undo_stack) == 2
    marker = doc.revision
    menu(doc, op="rotate", ids=[*selected, a.uid], axis=axis, angle_deg=angle, center=center)
    assert isinstance(doc.history.undo_stack[-1], ModelBatch)
    assert doc.scene.selection == {a, b, c} and len(doc.history.undo_stack) == 3
    assert [g.xform.data() for g in doc.scene.groups] == expected
    assert a.mesh is b.mesh is c.mesh and c.material is paint
    assert apply(doc, reads, action="query", access=False)["results"] == predicted["results"][1:]
    menu(doc, op="undo")
    assert all(g.xform is x for g, x in zip(doc.scene.groups, original, strict=True))
    menu(doc, op="redo")
    assert [g.xform.data() for g in doc.scene.groups] == expected
    assert a.mesh is b.mesh is c.mesh and c.material is paint
    events = poll(doc, marker)["results"][0]["items"]
    assert [e["action"] for e in events] == ["apply", "undo", "redo"]
    assert all(e["changes"]["updated"] == selected for e in events)


@pytest.mark.parametrize("kind", ["tilted", "scaled", "children", "axis", "angle", "full", "fraction", "copy"])
def test_general_rotate_keeps_one_command_and_exact_tool_results(document, kind):
    from core.history import rotation_matrix

    doc = document
    apply(doc, create())
    a, b, c = doc.scene.groups
    if kind == "tilted":
        c.xform.rotate(37., 1., 0., 0.)
    elif kind == "scaled":
        c.xform.scale(1., 2., 3.)
    elif kind == "children":
        c.adopt([Group()])
    elif kind == "fraction":
        c.xform.translate(.1, .2, 0.)
    before = [g.xform.data() for g in (a, b, c)]
    axis = [1, 1, 0] if kind == "axis" else [0, 0, 1]
    degrees = 37 if kind == "angle" else 360 if kind == "full" else 90
    center = [.1, .25, .75] if kind == "fraction" else [2, -3, 4]
    matrix = rotation_matrix(QVector3D(*center), QVector3D(*axis), degrees)
    rotated = [(matrix * g.xform).data() for g in (a, c)]
    menu(doc, op="rotate", ids=[a.uid, c.uid], center=center, angle_deg=degrees, axis=axis, copy=kind == "copy")
    assert not isinstance(doc.history.undo_stack[-1], ModelBatch)
    assert len(doc.history.undo_stack) == 2
    if kind == "copy":
        assert len(doc.scene.groups) == 5 and [g.xform.data() for g in (a, b, c)] == before
    else:
        assert [g.xform.data() for g in (a, c)] == rotated and b.xform.data() == before[1]
    menu(doc, op="undo")
    assert len(doc.history.undo_stack) == 1


def test_rotated_columns_round_trip_with_stable_ids(document, tmp_path):
    from scripts.formo_workbench import Document

    made = apply(document, create())
    a, b, c = document.scene.groups
    ids = made["events"][0]["changes"]["created"]
    menu(document, op="rotate", ids=[a.uid, c.uid], center=[.25, -.5, 0],
         axis=[0, 0, 1], angle_deg=90)
    assert isinstance(document.history.undo_stack[-1], ModelBatch)
    path = tmp_path / "旋转.fm"
    igz.save_scene(document.scene, path)
    reopened = Document(path)
    try:
        groups = reopened.scene.groups
        assert [g.xform.data() for g in groups] == [g.xform.data() for g in (a, b, c)]
        assert [g.uid for g in groups] == ids and len({g.mesh for g in groups}) == 1
    finally:
        reopened.close()

@pytest.mark.parametrize("op,field,value", [
    ("object_hide", "hidden", True), ("object_show", "hidden", False),
    ("object_lock", "locked", True), ("object_unlock", "locked", False),
])
def test_flag_menu_replays_one_attribute_in_requested_order(document, op, field, value):
    doc = document
    made = apply(doc, create())
    a, b, c = doc.scene.groups
    for g in (a, c):
        setattr(g, field, not value)
    before = [(g.xform, g.mesh, g.material, g.layer, g.name) for g in (a, b, c)]
    doc.scene.select([a, b, c] if value else [b])
    menu(doc, op=op, ids=[c.uid, a.uid, c.uid])
    command = doc.history.undo_stack[-1]
    assert isinstance(command, ModelBatch) and command.attribute == field
    assert doc.scene.selection == {b}
    assert [getattr(g, field) for g in (a, b, c)] == [value, False, value]
    menu(doc, op="undo")
    assert [getattr(g, field) for g in (a, b, c)] == [not value, False, not value]
    menu(doc, op="redo")
    assert [getattr(g, field) for g in (a, b, c)] == [value, False, value]
    page = poll(doc, made["revision"])["results"][0]
    assert [e["action"] for e in page["items"]] == ["apply", "undo", "redo"]
    assert [e["changes"]["updated"] for e in page["items"]] == [[c.uid, a.uid]] * 3
    assert [(g.xform, g.mesh, g.material, g.layer, g.name) for g in (a, b, c)] == before


def test_protected_layer_allows_individual_releases_but_no_new_protection(document):
    doc = document
    apply(doc, create())
    a, b, c = doc.scene.groups
    a.hidden, b.locked = True, True
    a.layer = b.layer = c.layer = "Plan"
    doc.scene.layer("Plan").locked = True
    ids = [a.uid, c.uid, b.uid]
    menu(doc, op="object_show", ids=ids)
    assert not a.hidden and b.locked
    menu(doc, op="object_unlock", ids=ids)
    assert not b.locked and doc.scene.layer("Plan").locked
    for op in ("object_hide", "object_lock"):
        with pytest.raises(ValueError, match="editable"):
            menu(doc, op=op, ids=ids)
    menu(doc, op="undo")
    assert b.locked and not a.hidden
    menu(doc, op="undo")
    assert b.locked and a.hidden and not (a.locked or b.hidden or c.locked or c.hidden)


def test_mixed_group_and_mesh_visibility_stays_atomic(document):
    doc = document
    apply(doc, create())
    group = doc.scene.groups[0]
    face = doc.scene.mesh.add_face([QVector3D(0, 0, 5), QVector3D(1, 0, 5), QVector3D(0, 1, 5)])
    doc.snapshot("test")
    ids = [group.uid, doc.face_ids[face]]
    with pytest.raises(ValueError, match="groups"):
        menu(doc, op="object_lock", ids=ids)
    menu(doc, op="object_hide", ids=ids)
    assert not isinstance(doc.history.undo_stack[-1], ModelBatch)
    assert group.hidden and doc.scene.entity_hidden(face)
    menu(doc, op="undo")
    assert not group.hidden and not doc.scene.entity_hidden(face)

def test_desktop_state_events_and_recipe_undo_share_the_open_document(request_workbench):
    request = request_workbench
    client = {"X-Formo-Client": "desktop"}
    state = request("/api/session?sync=1", {"kind": "new"}, **client)
    path = "/api/session/" + state["session"]
    start = request(path + "/model", recipe("apply", create(), state["revision"]), **client)
    a, b, c = start["events"][0]["changes"]["created"]
    first = request(path + "/command?base=" + start["revision"], {"op": "object_hide", "ids": [c, a, c]}, **client)
    second = request(path + "/command?base=" + first["revision"], {"op": "object_lock", "id": b}, **client)
    states = [{"op": "find_objects", "filter": {key: True}} for key in ("hidden", "locked", "editable")]

    def check(current):
        reply = request(path + "/model", recipe("query", states, current["revision"]), **client)
        assert reply["ok"]
        return [[obj["id"] for obj in hit["items"]] for hit in reply["results"]]

    assert check(second) == [[a, c], [b], []]
    back = request(path + "/model", recipe("undo", base=second["revision"]), **client)
    assert back["ok"] and check(back) == [[a, c], [], [b]]
    again = request(path + "/command?base=" + back["revision"], {"op": "redo"}, **client)
    assert check(again) == [[a, c], [b], []]
    page, = request(path + "/model", query(start["revision"]), **client)["results"]
    assert page["next"] == again["revision"] and not page["more"]
    assert [e["changes"]["updated"] for e in page["items"]] == [[c, a], [b], [b], [b]]

@pytest.mark.parametrize("op", ["object_hide", "object_show", "object_lock", "object_unlock"])
def test_root_state_menu_agrees_with_normal_selection_rules(document, op):
    from itertools import product

    doc = document
    group = Group(name="Bay")
    owner = Group()
    layer = layers.Layer("By level")
    doc.scene.layers.append(layer)
    doc.scene.groups.append(group)
    request = {"id": group.uid}
    flag = "hidden" if op in ("object_hide", "object_show") else "locked"
    value = op in ("object_hide", "object_lock")
    for hidden, locked, visible, protected, parent in product((False, True), repeat=5):
        group.layer = layer.name
        group.hidden, group.locked = hidden, locked
        layer.visible, layer.locked = visible, protected
        owner.locked = parent
        group.owner = owner
        before = doc.history.state
        try:
            doc._targets(request, allow_hidden=op == "object_show", allow_locked=op == "object_unlock")
        except ValueError:
            with pytest.raises(ValueError, match="editable"):
                menu(doc, op=op, **request)
        else:
            menu(doc, op=op, **request)
            assert isinstance(doc.history.undo_stack[-1], ModelBatch)
            assert getattr(group, flag) == value
            menu(doc, op="undo")
        assert doc.history.state == before
        assert (group.hidden, group.locked) == (hidden, locked)
        assert (layer.visible, layer.locked, owner.locked) == (visible, protected, parent)
