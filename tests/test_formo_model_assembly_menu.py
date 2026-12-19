# SPDX-License-Identifier: GPL-3.0-or-later
"""The workbench and recipe move precisely the same root placements."""
import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D

from core.group import iter_placements
from core.history import rotation_matrix
from formats import igz
from scripts.workbench_model_api import ModelBatch
from tests.test_formo_model_api import apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_assembly_totals import collect
from tests.test_formo_model_events import poll
from tests.test_formo_model_hierarchy import children, tower, world_measurement  # noqa: F401
from tests.test_formo_model_linework import as_json
from tests.test_formo_model_members import ROOT, TIP
from tests.test_formo_model_menu import menu
from tests.test_formo_model_place_assembly import STEPS
from tests.test_formo_model_totals import read
from tests.test_formo_wasm_plugins import modules


def commands(ids, axis):
    if axis == "move":
        transform = QMatrix4x4()
        transform.translate(2, -3, 1)
        gesture = {"op": "move", "ids": ids, "delta": [2, -3, 1]}
        operation = {"op": "translate", "delta": [2000, -3000, 1000]}
    else:
        xyz = {"x": [1, 0, 0], "y": [0, 1, 0], "z": [0, 0, 1]}[axis]
        center = [1.25, -2, 4]
        gesture = {"op": "rotate", "axis": xyz, "angle_deg": 90, "center": center, "ids": ids}
        transform = rotation_matrix(QVector3D(*center), QVector3D(*xyz), 90)
        operation = {"op": "rotate", "axis": axis, "degrees": 90, "pivot": [1250, -2000, 4000]}
    targets = [{"id": key} for key in dict.fromkeys(ids)]
    return gesture, {"op": "edit_objects", "targets": targets, "edit": operation}, transform


@pytest.mark.parametrize("action", ["move", "x", "y", "z"])
def test_root_transform_keeps_every_child_and_publishes_one_event(tower, tmp_path, action):
    root, = tower.scene.groups
    start = root.xform
    checks = [children(root), {"op": "measure", "target": ROOT}, collect(ROOT),
              {"op": "get", "target": TIP}, {"op": "list_edges", "target": TIP}]
    before = read(tower, checks)
    nodes = [(n, n.xform, n.uid, n.mesh, n.layer, n.material, n.hidden, n.locked)
             for n, _ in iter_placements(root) if n is not root]
    gesture, step, transform = commands([root.uid, root.uid], action)
    preview = apply(tower, [step, *checks], action="preview", access=False)
    assert preview["ok"] and not preview["events"]
    assert root.xform is start and not tower.history.undo_stack
    since = tower.revision
    menu(tower, **gesture)
    assert isinstance(tower.history.undo_stack[-1], ModelBatch) and len(tower.history.undo_stack) == 1
    assert root.xform.data() == (transform * start).data()
    after = read(tower, checks)
    assert after == as_json(preview["results"][1:]) and tower.scene.selection == {root}
    assert after[1]["geometry"] == after[2]["geometry"] == world_measurement(root)
    assert after[3]["object"]["translation"] != before[3]["object"]["translation"]
    menu(tower, op="undo")
    assert root.xform is start and read(tower, checks) == before
    menu(tower, op="redo")
    assert read(tower, checks) == after
    events = poll(tower, since)["results"][0]["items"]
    assert [e["action"] for e in events] == ["apply", "undo", "redo"]
    assert all(e["changes"]["updated"] == [root.uid] for e in events)
    assert all(g.xform is pose and g.uid == uid and g.mesh is mesh and g.layer == layer
               and g.material is paint and g.hidden == hidden and g.locked == locked
               for g, pose, uid, mesh, layer, paint, hidden, locked in nodes)
    saved = tmp_path / "moved.fm"
    igz.save_scene(tower.scene, saved)
    cli, _, _ = modules()
    assert execute_cli([cli, "run", "--open", saved], recipe("query", checks))["results"] == after


@pytest.mark.parametrize("action", ["move", "x", "y", "z"])
def test_one_gesture_can_include_a_shared_leaf_and_the_assembly(document, action):
    assert apply(document, STEPS)["ok"]
    column, root = document.scene.groups
    leaf = root.children[-1].children[-1]
    start = [g.xform for g in (root, column, leaf)]
    gesture, _, transform = commands([root.uid, column.uid, root.uid], action)
    since = document.revision
    menu(document, **gesture)
    assert isinstance(document.history.undo_stack[-1], ModelBatch)
    assert document.scene.selection == {column, root}
    for g, old in zip((root, column), start[:2], strict=True):
        assert g.xform.data() == (transform * old).data()
    assert column.mesh is leaf.mesh and leaf.xform is start[2]
    menu(document, op="undo")
    assert root.xform is start[0] and column.xform is start[1]
    menu(document, op="redo")
    assert column.mesh is leaf.mesh and leaf.xform is start[2]
    events = poll(document, since)["results"][0]["items"]
    assert len(events) == 3 and all(e["changes"]["updated"] == [root.uid, column.uid] for e in events)


@pytest.mark.parametrize("action", ["move", "x"])
def test_failed_publication_never_moves_twice_or_clears_redo(tower, action, monkeypatch):
    root, = tower.scene.groups
    gesture, _, _ = commands([root.uid], action)
    menu(tower, **gesture)
    menu(tower, op="undo")
    before = tower.history.state, tower.revision, tower.scene.version, tower.scene.selection.copy()
    pose = root.xform
    calls = []

    def fail_once():
        calls.append(type(tower.history.undo_stack[-1]))
        raise RuntimeError("reject assembly publication")

    with monkeypatch.context() as fault:
        fault.setattr(tower.history, "_rebind_dimensions", fail_once)
        with pytest.raises(ValueError, match="commit"):
            tower.command(gesture)
    assert calls == [ModelBatch] and root.xform is pose
    assert before == (tower.history.state, tower.revision, tower.scene.version, tower.scene.selection)
    assert poll(tower, before[1])["results"][0]["items"] == []
    menu(tower, op="redo")
    assert root.xform.data() != pose.data()


@pytest.mark.parametrize("kind", ["locked", "hidden", "layer"])
def test_root_access_is_checked_before_editing_the_other_placement(document, kind):
    assert apply(document, STEPS)["ok"]
    column, root = document.scene.groups
    if kind == "layer":
        document.scene.layer("主体").locked = True
    else:
        setattr(root, kind, True)
    before = document.history.state, document.revision, root.xform, column.xform
    with pytest.raises(ValueError):
        menu(document, op="move", ids=[column.uid, root.uid], delta=[1, 2, 3])
    assert before == (document.history.state, document.revision, root.xform, column.xform)


@pytest.mark.parametrize("kind", ["tilted", "depth"])
@pytest.mark.parametrize("action", ["move", "y"])
def test_unrepresentable_member_keeps_the_complete_workbench_gesture(tower, kind, action):
    from core.group import Group

    root, = tower.scene.groups
    if kind == "tilted":
        root.children[-1].children[-1].xform.rotate(33., 1., 0., 0.)
    else:
        for _ in range(31):
            parent = Group()
            parent.adopt(root.children)
            root.adopt([parent])
    gesture, step, transform = commands([root.uid], action)
    start = root.xform
    members = [(g, g.xform.data()) for g, _ in iter_placements(root) if g is not root]
    refused = apply(tower, [step], action="preview", access=False)
    assert not refused["ok"] and root.xform is start and not tower.history.undo_stack
    menu(tower, **gesture)
    assert len(tower.history.undo_stack) == 1 and not isinstance(tower.history.undo_stack[-1], ModelBatch)
    assert root.xform.data() == (transform * start).data()
    menu(tower, op="undo")
    assert root.xform.data() == start.data()
    menu(tower, op="redo")
    assert root.xform.data() == (transform * start).data()
    assert all(g.xform.data() == local for g, local in members)
