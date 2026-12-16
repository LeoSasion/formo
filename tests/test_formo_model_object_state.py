# SPDX-License-Identifier: GPL-3.0-or-later
"""Per-placement protection and display flags through one typed edit path."""
import json

import pytest

from core import lazy_mesh
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_component_height import resize
from tests.test_formo_model_layer_state import state
from tests.test_formo_model_linework import EXAMPLES, as_json
from tests.test_formo_model_totals import GRID, read

EXAMPLE = json.loads((EXAMPLES / "object-state.json").read_bytes())["steps"]
TOOL = "formo.example.object_state"


def edit(targets, key, value=True):
    return {"op": "edit_objects", "targets": targets, "edit": {"op": "set_" + key, key: value}}


def select(n, **conditions):
    return {"filter": conditions, "expected": n}


def find(**conditions):
    return {"op": "find_objects", "filter": conditions}


def member(g):
    return {"id": g.uid}


def test_state_survives_fm_and_guest_actions_without_duplicating_the_mesh(document, tmp_path):
    doc = document
    cli, guest = binaries()
    dry = apply(doc, EXAMPLE, action="preview", access=False)
    assert dry["ok"] and not dry["events"], dry.get("error")
    assert apply(doc, EXAMPLE, action="validate", access=False)["ok"] and not doc.scene.groups
    assert as_json(dry["results"]) == execute_cli([cli, "run"], recipe("preview", EXAMPLE))["results"]
    made = apply(doc, EXAMPLE)
    assert made["ok"], made.get("error")
    ids = made["events"][0]["changes"]["created"]
    a, b, c = doc.scene.groups
    assert a.mesh is b.mesh is c.mesh
    check = [*EXAMPLE[-3:], {"op": "list"}]
    old = read(doc, check)
    assert old[:3] == as_json(made["results"][-3:])
    assert [q["items"][0]["id"] for q in old[:3]] == [ids[1], ids[2], ids[0]]
    assert [q["editable"] for q in old[3]["items"]] == [True, False, False]
    assert b.hidden and c.locked and not (a.hidden or a.locked or b.locked or c.hidden)
    assert all(q["prototype_id"] == a.uid for q in old[3]["items"])
    start, native, live = [tmp_path / (x + ".fm") for x in ("start", "native", "live")]
    igz.save_scene(doc.scene, start)
    raw = json.loads(start.read_bytes())["scene"]
    assert len(raw["protos"]) == 1 and raw["groups"][1]["hidden"] and raw["groups"][2]["locked"]
    assert execute_cli([cli, "run", "--open", start], recipe("query", check))["results"] == old
    show = edit(select(1, hidden=True), "hidden", False)
    unlock = edit([member(c)], "locked", False)
    assert apply(doc, [resize(member(a))])["error"]["code"] == "locked"
    assert apply(doc, [show], access=False)["error"]["code"] == "permission"
    assert apply(doc, [show], action="query")["error"]["code"] == "read_only"
    changed = apply(doc, [show])
    assert changed["events"][0]["changes"]["updated"] == [ids[1]]
    assert not b.hidden and c.locked
    igz.save_scene(doc.scene, live)
    args = {"action": "apply", "arguments": {"operation": "show", "targets": show["targets"]}}
    result = execute_cli([cli, "run", "--open", start, "--output", native,
                          "--plugin", guest, "--command", TOOL], args)
    assert result["results"] == as_json(changed["results"])
    assert json.loads(native.read_bytes()) == json.loads(live.read_bytes())
    other = Document(native)
    try:
        assert read(other, check) == read(doc, check)
        assert apply(other, [unlock, resize(member(a))])["ok"]
        assert len({g.mesh for g in other.scene.groups}) == 1
        assert other.history.undo() and read(other, check) == read(doc, check)
    finally:
        other.close()
    assert doc.history.undo() and read(doc, check) == old
    assert doc.history.redo() and not b.hidden and c.locked


def test_object_and_layer_state_are_independent_at_each_step(document):
    doc = document
    assert apply(doc, EXAMPLE)["ok"]
    a, b, c = doc.scene.groups
    show = edit([member(b)], "hidden", False)
    release = edit([member(c)], "locked", False)
    lock = state("审核", locked=True)
    activate = state("审核", locked=False)
    operations = [lock, show, release, find(hidden=False, locked=False), find(editable=True),
                  activate, find(editable=True), {"op": "list"}]
    start = doc.revision
    failed = apply(doc, [*operations[:3], {"op": "translate", "target": member(c), "delta": [1, 2, 3]}])
    assert failed["error"]["code"] == "locked" and not failed["events"] and not failed["results"]
    assert doc.revision == start and b.hidden and c.locked and not doc.scene.layer("审核").locked
    current = apply(doc, operations)
    assert current["ok"], current.get("error")
    rows = current["results"]
    assert [rows[k]["total"] for k in (3, 4, 6)] == [3, 1, 3]
    assert rows[4]["items"][0]["id"] == a.uid
    assert all(item["editable"] for item in rows[-1]["items"])
    assert doc.history.undo() and b.hidden and c.locked
    assert doc.history.redo() and not b.hidden and not c.locked


@pytest.mark.parametrize("flag", ["hidden", "locked"])
def test_rejection_rollback_after_actual_publication_restores_selection_and_redo(document, flag, monkeypatch):
    doc = document
    assert apply(doc, EXAMPLE[:5])["ok"]
    groups = doc.scene.groups[:]
    a, b, c = groups
    assert apply(doc, [edit([member(c)], "locked")])["ok"] and doc.history.undo()
    doc.scene.select(groups)
    rev = doc.revision, doc.history.state
    op = edit([member(a), member(b)], flag)
    rebind = doc.history._rebind_dimensions
    seen = []

    def failure():
        rebind()
        seen.append(([getattr(g, flag) for g in groups], doc.scene.selection.copy()))
        raise ValueError("Fail after flags were applied")

    with monkeypatch.context() as m:
        m.setattr(doc.history, "_rebind_dimensions", failure)
        assert apply(doc, [op])["error"]["code"] == "commit"
    assert seen[0] == ([True, True, False], {c})
    assert doc.scene.selection == set(groups) and (doc.revision, doc.history.state) == rev
    assert all(not getattr(g, flag) for g in groups)
    assert doc.history.redo() and c.locked
    assert doc.history.undo()
    doc.scene.select(groups)
    assert apply(doc, [op])["ok"] and doc.scene.selection == {c}
    assert doc.history.undo() and all(not getattr(g, flag) for g in groups)
    doc.scene.select(groups)
    assert doc.history.redo() and doc.scene.selection == {c}


def test_pending_and_loaded_grids_project_both_flags_and_keep_hidden_geometry(document):
    doc = document
    hide = edit(select(5000, layer="东区"), "hidden")
    show = edit(select(5000, hidden=True), "hidden", False)
    lock = edit(select(5000, layer="东区"), "locked")
    unlock = edit(select(5000, locked=True, hidden=False), "locked", False)
    created = apply(doc, [*GRID, hide, find(hidden=True), find(locked=False, editable=True)])
    assert created["ok"], created.get("error")
    ids = created["events"][0]["changes"]["created"]
    root = doc.scene.groups[0]
    plan = lazy_mesh.plan_of(root.mesh)
    assert plan is not None
    assert [r["total"] for r in created["results"][-2:]] == [5000, 1]
    assert all(g.hidden and not g.locked and g.mesh is root.mesh for g in doc.scene.groups[1:])
    checks = [find(hidden=True), find(locked=True), find(hidden=False, locked=False), find(editable=True)]
    assert [r["total"] for r in read(doc, checks)] == [5000, 0, 1, 1]
    assert apply(doc, [show, lock])["error"]["code"] == "limit"
    assert apply(doc, [show])["events"][0]["changes"]["updated"] == ids[1:]
    made = apply(doc, [lock, *checks])
    assert made["ok"] and made["events"][0]["changes"]["updated"] == ids[1:]
    assert [q["total"] for q in made["results"][1:]] == [0, 5000, 1, 1]
    assert read(doc, checks) == as_json(made["results"][1:])
    assert apply(doc, [unlock, *checks])["ok"]
    assert [q["total"] for q in read(doc, checks)] == [0, 0, 5001, 5001]
    assert lazy_mesh.plan_of(root.mesh) is plan and all(g.mesh is root.mesh for g in doc.scene.groups)


def test_flag_edits_in_existing_grid_disable_compact_transfer_only_when_needed(document):
    doc = document
    made = apply(doc, GRID[:4])
    source = {"id": made["events"][0]["changes"]["created"][0]}
    grid = dict(GRID[4], target=source, grid={"spacing": [1000, 0, 0], "counts": [160, 1, 1]})
    hidden = edit([{"ref": grid["last_as"]}], "hidden")
    locked = edit([{"ref": grid["first_as"]}], "locked")
    result = apply(doc, [grid, hidden, locked, find(hidden=True), find(locked=True)])
    assert result["ok"], result.get("error")
    a, b = doc.scene.groups[1], doc.scene.groups[-1]
    assert b.hidden and a.locked
    assert [r["items"][0]["id"] for r in result["results"][-2:]] == [b.uid, a.uid]
    assert all(not g.hidden and not g.locked for g in doc.scene.groups[2:-1])
    assert doc.history.undo() and len(doc.scene.groups) == 1
    assert doc.history.redo() and doc.scene.groups[-1] is b and b.hidden


@pytest.mark.parametrize("flag", ["hidden", "locked"])
def test_mixed_pose_changes_protection_and_direct_rejections(document, flag):
    doc = document
    assert apply(doc, EXAMPLE[:5])["ok"]
    a, b, c = doc.scene.groups
    move = {"op": "translate", "target": member(b), "delta": [500, 0, 0]}
    before = b.xform
    one = edit([member(b)], flag)
    result = apply(doc, [move, one, {"op": "get", "target": member(b)}])
    assert result["ok"] and getattr(b, flag)
    assert result["results"][-1]["object"][flag]
    assert not result["results"][-1]["object"]["editable"]
    assert result["events"][0]["changes"]["updated"] == [b.uid]
    rev = doc.revision
    for bad, code, item in [
        (edit([member(a), member(b)], "locked"), "locked", 1),
        (edit([member(c), member(c)], "hidden"), "duplicate_target", 1),
        (edit(select(3, editable=True), flag), "count_mismatch", None),
    ]:
        aborted = apply(doc, [bad])
        error = aborted["error"]
        assert (error["code"], error.get("item")) == (code, item)
        assert not aborted["events"] and not aborted["results"] and doc.revision == rev
    assert doc.history.undo() and not getattr(b, flag) and b.xform is before
    assert doc.history.redo() and getattr(b, flag)
    recovered = apply(doc, [edit([member(b)], flag, False), move, {"op": "get", "target": member(b)}])
    assert recovered["ok"] and recovered["results"][-1]["object"]["editable"]
    assert not getattr(b, flag) and b.xform.data()[12] == 1.


def test_both_flags_loaded_from_file_require_explicit_release(document, tmp_path):
    cli, _ = binaries()
    doc = document
    assert apply(doc, EXAMPLE[:5])["ok"]
    group = doc.scene.groups[-1]
    group.hidden = group.locked = True
    target = [member(group)]
    file = tmp_path / "both.fm"
    igz.save_scene(doc.scene, file)
    q = {"op": "get", "target": target[0]}
    steps = [q, edit(target, "hidden", False), q, edit(target, "locked", False), q]
    preview = apply(doc, steps, action="preview")
    assert preview["ok"]
    assert as_json(preview["results"]) == execute_cli(
        [cli, "run", "--open", file], recipe("preview", steps))["results"]
    rows = [entry["object"] for entry in preview["results"][::2]]
    assert [(q.get("hidden", False), q.get("locked", False), q["editable"]) for q in rows] == [
        (True, True, False), (False, True, False), (False, False, True)]
    assert group.hidden and group.locked


@pytest.mark.parametrize("flag", ["hidden", "locked"])
def test_state_projection_keeps_names_and_geometry_on_partial_releases(document, flag):
    doc = document
    assert apply(doc, EXAMPLE[:5])["ok"]
    source, left, right = doc.scene.groups
    left.name, right.name = "Left", "Right"
    right.material = {"mat": "Interior", "opacity": 0.35}
    setattr(right, flag, True)
    # Both are on the protected layer. Left is already clear.
    assert apply(doc, [state("审核", locked=True)])["ok"]
    before = [(g.name, g.layer, g.mesh, g.material, g.xform) for g in doc.scene.groups]
    release = edit(select(2, layer="审核", editable=False), flag, False)
    rev = doc.revision
    result = apply(doc, [release])
    assert result["ok"] and doc.revision != rev
    assert result["events"][0]["changes"]["updated"] == [left.uid, right.uid]
    assert not any(getattr(g, flag) for g in doc.scene.groups)
    assert [q["total"] for q in read(doc, [find(editable=True), find(**{flag: False})])] == [1, 3]
    assert doc.history.undo() and getattr(right, flag) and not getattr(left, flag)
    assert doc.history.redo() and not getattr(right, flag)
    for g, (name, layer, mesh, paint, pose) in zip(doc.scene.groups, before):
        assert (g.name, g.layer) == (name, layer)
        assert g.mesh is mesh is source.mesh and g.material is paint and g.xform is pose
    assert apply(doc, [state("审核", locked=False)])["ok"]
    one = edit(select(1, name="Right", instances_of=member(source), material="Interior"), flag)
    result = apply(doc, [one])
    assert result["ok"] and result["events"][0]["changes"]["updated"] == [right.uid]
    assert getattr(right, flag) and not getattr(left, flag) and doc.history.undo()
    both = [edit(select(2, layer="审核"), flag),
            {"op": "get", "target": member(right)}, find(instances_of=member(source))]
    result = apply(doc, both)["results"]
    assert result[1]["object"]["name"] == "Right" and result[1]["object"]["material"] == "Interior"
    assert result[2]["total"] == 3 and result[2]["items"][2]["prototype_id"] == source.uid
