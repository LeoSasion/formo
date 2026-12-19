# SPDX-License-Identifier: GPL-3.0-or-later
"""Family invalidation keys and reported regions share the live modeling path."""
import json

import pytest

from formats import igz
from tests.test_formo_model_api import apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_component_height import resize
from tests.test_formo_model_component_topology import setup, change, definition, DIAGONAL
from tests.test_formo_model_edges import CYLINDER, HOLES
from tests.test_formo_model_linework import as_json, EXAMPLES
from tests.test_formo_model_members import FILE, PAIR, tower  # noqa: F401
from tests.test_formo_model_menu import menu
from tests.test_formo_model_object_state import edit as flag_edit, select
from tests.test_formo_model_observers import NAME, info
from tests.test_formo_model_place_assembly import single
from tests.test_formo_model_spatial import check, invocation
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import bound_flags
from tests.test_formo_wasm_plugins import modules
from tests.test_formo_workbench import request_workbench  # noqa: F401

TOOL = "formo.inspect.features"
ROOT = {"ref": "column"}
PROFILE = [dict(CYLINDER, **{"as": "column"}), {"op": "make_component", "target": ROOT},
           {"op": "place_instances", "target": ROOT, "origins": [[4000, 0, 0], [8000, 0, 0]]}]


def reports(targets, handles=True):
    return {"op": "feature_reports", "targets": targets, "with_handles": handles}


def same_estimates(actual, expected):
    # Staged primitives are projected directly. The live workbench re-centres
    # stored coordinates on the first vertex. Keep identity checks exact.
    if isinstance(expected, dict):
        assert actual.keys() == expected.keys()
        for key in expected:
            same_estimates(actual[key], expected[key])
    elif isinstance(expected, list):
        for a, b in zip(actual, expected, strict=True):
            same_estimates(a, b)
    elif isinstance(expected, float):
        assert actual == pytest.approx(expected, abs=1e-12, rel=1e-12)
    else:
        assert actual == expected


def check_keys(changes, *rows):
    assert changes["definitions"] == [
        {"prototype_id": uid, "geometry": "g" in flags, "membership": "m" in flags,
         "placement": "p" in flags} for uid, flags in sorted(rows)]
    assert ("definitions" in changes["topics"]) == any("g" in f or "m" in f for _, f in rows)


def affected(reply, *rows):
    assert reply["ok"] and len(reply["events"]) == 1, reply.get("error")
    changes = reply["events"][0]["changes"]
    check_keys(changes, *rows)
    return changes


def test_menu_attribute_and_flag_events_keep_the_unselected_first_owner(document):
    made = apply(document, [*PROFILE, {"op": "define_layer", "name": "Plan"},
                            {"op": "define_material", "name": "Red", "rgb": [255, 0, 0]}])
    a, b, c = made["events"][0]["changes"]["created"]
    menu(document, op="object_rename", id=c, name="East")
    menu(document, op="object_layer", ids=[b, c], layer="Plan")
    menu(document, op="apply_material", ids=[b], material="Red")
    menu(document, op="object_hide", ids=[c])
    menu(document, op="undo")
    menu(document, op="redo")
    query = {"op": "changes_since", "since": made["revision"],
             "filter": {"definitions": [a], "origins": ["menu"]}}
    page, = check(document, query)
    assert page["next"] == document.revision and not page["more"]
    assert [e["action"] for e in page["items"]] == ["apply"] * 4 + ["undo", "redo"]
    for event, ids in zip(page["items"], [[c], [b, c], [b], [c], [c], [c]], strict=True):
        check_keys(event["changes"], (a, "p"))
        assert event["changes"]["updated"] == ids
    assert not check(document, dict(query, filter={"definitions": [b, c]}))[0]["items"]


def test_projected_flags_skip_unsupported_component_poses_and_containers(document):
    from core.group import Group

    made = apply(document, PROFILE)
    _, scaled, parent = document.scene.groups
    scaled.xform.scale(1., 2., 3.)
    parent.adopt([Group()])
    ids = [scaled.uid, parent.uid]
    menu(document, op="object_hide", ids=ids)
    assert apply(document, [flag_edit(select(2, hidden=True), "hidden", False)])["ok"]
    page, = check(document, {"op": "changes_since", "since": made["revision"]})
    assert [e["changes"]["updated"] for e in page["items"]] == [ids, ids]
    assert all("definitions" not in e["changes"] for e in page["items"])


@pytest.mark.parametrize("bound", [False, True])
def test_filtered_flag_projection_preserves_family_in_observer_replay(request, bound):
    flags, env = bound_flags(request, bound)
    with connect(*flags, "--plugin", info(), env=env) as call:
        base = call(body=recipe("query"))["revision"]
        made = call(body=recipe("apply", PROFILE, base))
        ids = made["events"][0]["changes"]["created"]
        step = flag_edit(select(3, layer="Layer 0"), "locked")
        cursor = made["revision"]
        events = []
        for action in ("apply", "undo", "redo"):
            result = call(body=recipe(action, [step] if action == "apply" else [], cursor))
            assert affected(result, (ids[0], "p"))["updated"] == ids
            events.extend(result["events"])
            cursor = result["revision"]
        query = {"since": made["revision"], "filter": {"definitions": ids[:1]}}
        page = call(NAME, {"action": "query", "arguments": query})
        assert page["results"] == [{"kind": "changes", "items": events, "next": cursor, "more": False}]
        assert page["plugin"]["data"]["transactions"] == 3


@pytest.mark.parametrize("bound", [False, True])
def test_definition_filter_replays_moves_membership_geometry_and_history(request, bound):
    flags, env = bound_flags(request, bound)
    _, _, inspector = modules()
    with connect(*flags, "--plugin", inspector, "--plugin", info(), env=env) as call:
        origin = cursor = call(body=recipe("query"))["revision"]
        events = []

        def write(steps=(), action="apply"):
            nonlocal cursor
            reply = call(body=recipe(action, list(steps), cursor))
            assert reply["ok"] and len(reply["events"]) == 1, reply.get("error")
            cursor = reply["revision"]
            events.extend(reply["events"])
            return reply

        made = write(PROFILE)
        a, b, c = ids = made["events"][0]["changes"]["created"]
        affected(made, (a, "gm"))
        refs = [{"id": uid} for uid in ids]
        query = reports({"filter": {"instances_of": refs[1]}, "expected": 3})
        before = call(body=recipe("query", [query], cursor))
        assert before["ok"] and not before["events"], before.get("error")
        assert call(TOOL, dict(invocation(query), base=cursor)) == before
        assert call(TOOL, dict(invocation(query), base=origin))["error"]["code"] == "conflict"
        assert call(TOOL, dict(invocation(query), action="apply", base=cursor))["error"]["code"] == "permission"
        report, = before["results"]
        assert [h["path"] for h in report["targets"]] == [[a], [b], [c]]
        assert len({h["owner"] for h in report["targets"]}) == 1
        for row, x in zip(report["items"], [0, 4, 8], strict=True):
            cylinder, = row["cylinders"]
            assert cylinder["center"] == pytest.approx([x, 0, 1.25], abs=1e-6)
            assert cylinder["height_m"] == pytest.approx(2.5)
            assert len(row["planes"]) == 2
        changed = write([resize(refs[2], height=4000), reports(refs)])
        assert affected(changed, (a, "g"))["updated"] == ids
        assert all(x["cylinders"][0]["height_m"] == pytest.approx(4) for x in changed["results"][1]["items"])
        restored = write(action="undo")
        affected(restored, (a, "g"))
        assert call(TOOL, invocation(query))["results"] == before["results"]
        affected(write(action="redo"), (a, "g"))
        persisted = call(TOOL, invocation(query))["results"][0]["items"]
        same_estimates(persisted, changed["results"][1]["items"])
        move = {"op": "translate", "target": refs[1], "delta": [500, 0, 0]}
        affected(write([move]), (a, "p"))
        shifted = call(TOOL, invocation(query))["results"][0]["items"]
        assert shifted[1]["cylinders"][0]["center"][0] == pytest.approx(4.5)
        assert shifted[0] == persisted[0] and shifted[2] == persisted[2]
        bad = [move, {"op": "get", "target": {"id": "missing"}}]
        assert not call(body=recipe("apply", bad, cursor))["ok"]
        assert not call(body=recipe("preview", [move], cursor))["events"]
        fork = write([{"op": "make_unique", "target": refs[0]}])
        affected(fork, (a, "m"), (b, "m"))
        new = write([resize(refs[2], expected=2, height=1800), reports(refs)])
        assert affected(new, (b, "g"))["updated"] == [b, c]
        states = new["results"][-1]["items"]
        assert [r["cylinders"][0]["height_m"] for r in states] == pytest.approx([4, 1.8, 1.8])
        affected(write(action="undo"), (b, "g"))
        affected(write(action="undo"), (a, "m"), (b, "m"))
        affected(write(action="redo"), (a, "m"), (b, "m"))
        for filt, indices in [
            ({"definitions": [a]}, [0, 1, 2, 3, 4, 5, 8, 9]),
            ({"definitions": [b]}, [5, 6, 7, 8, 9]),
            ({"definitions": [c]}, []),
            ({"definitions": [a, b], "actions": ["undo"]}, [2, 7, 8]),
            ({"definitions": [b], "topics": ["geometry"], "ids": [c]}, [6, 7]),
        ]:
            params = {"since": origin, "filter": filt}
            page = call(body=recipe("query", [dict(op="changes_since", **params)]))
            assert page["results"] == [{"kind": "changes", "items": [events[i] for i in indices],
                                        "next": cursor, "more": False}]
            assert call("formo.inspect.changes", {"action": "query", "arguments": params}) == page
            observer = call(NAME, {"action": "query", "arguments": params})
            assert observer["results"] == page["results"]
            assert ("plugin" in observer) == bool(indices)
        for keys, code in [([a, a], "invalid_filter"), ([" "], "invalid_filter"),
                           (["bad\nkey"], "invalid_filter"), (["x" * 257], "invalid_filter"),
                           ([str(i) for i in range(257)], "limit")]:
            step = {"op": "changes_since", "since": cursor, "filter": {"definitions": keys}}
            assert call(body=recipe("query", [step]))["error"]["code"] == code


@pytest.mark.parametrize("whole", [False, True])
def test_component_topology_history_keeps_old_and_new_owners(document, whole):
    refs, _, handles = setup(document)
    a, b, _ = [r["id"] for r in refs]
    scope = definition(3) if whole else {"kind": "instance"}
    edit = change(refs[1], DIAGONAL, handles[1], scope)
    flags = [(a, "g")] if whole else [(a, "m"), (b, "gm")]
    changed = apply(document, [edit, reports(refs)])
    assert "topology" in affected(changed, *flags)["topics"]
    targets = changed["results"][-1]["targets"]
    assert len({item["owner"] for item in targets}) == (1 if whole else 2)
    assert targets[1]["stamp"] != handles[1]["stamp"]
    for action in ("undo", "redo"):
        affected(apply(document, [], action=action), *flags)


def test_nested_membership_and_private_fork_are_scoped_to_the_affected_keys(document):
    made = apply(document, PROFILE)
    a, b, c = made["events"][0]["changes"]["created"]
    nested = apply(document, [single({"id": b})])
    links = affected(nested, (a, "m"))
    assert len(links["created"]) == 1 and not links["updated"]
    affected(apply(document, [], action="undo"), (a, "m"))
    affected(apply(document, [], action="redo"), (a, "m"))
    split = apply(document, [{"op": "make_unique", "target": {"id": c}}])
    affected(split, (a, "m"), (c, "m"))
    affected(apply(document, [resize({"id": c}, expected=1)]), (c, "g"))
    assert not apply(document, [resize({"id": a}, expected=2)])["ok"]


def test_holed_region_survives_file_roundtrip_and_invalid_probe_rolls_back(document, tmp_path):
    made = apply(document, [HOLES, {"op": "linework", "points": [[0, 0, 0], [200, 0, 0]]}])
    slab, wire = [{"id": uid} for uid in made["events"][0]["changes"]["created"]]
    step = reports([slab])
    batch, original = check(document, step, {"op": "features", "target": slab})
    row, = batch["items"]
    plane, = row["planes"]
    assert plane["area_m2"] == pytest.approx(36)
    assert plane["centroid"] == pytest.approx([6, 4, 0])
    assert plane["faces"] > 1 and row["sampled_thickness"] is None
    assert len(row["planes"]) == original["planar_regions"]
    assert len(row["cylinders"]) == original["cylinder_count"] == 0
    file = tmp_path / "带孔构件.fm"
    igz.save_scene(document.scene, file)
    cli, _, inspector = modules()
    flags = [cli, "run", "--open", file]
    assert execute_cli(flags, recipe("query", [step]))["results"] == [batch]
    assert execute_cli([*flags, "--plugin", inspector, "--command", TOOL], invocation(step))["results"] == [batch]
    rev = document.revision
    failed = apply(document, [{"op": "rename", "target": slab, "name": "Failed"}, reports([slab, wire])])
    assert failed["error"]["code"] == "faces_required" and failed["error"]["item"] == 1
    assert not failed["events"] and document.revision == rev
    assert check(document, step) == [batch]
    for invalid in [[], [wire, wire], [slab] * 65]:
        bad = apply(document, [reports(invalid)], action="query")
        assert not bad["ok"] and not bad["events"]


def test_member_features_keep_occurrence_paths_and_handle_guards(tower):
    cli, _, inspector = modules()
    step = reports(PAIR)
    result, = check(tower, step)
    assert [item["path"] for item in result["targets"]] == [[x["root_id"], *x["path"]] for x in PAIR]
    assert all(h["stamp"] for h in result["targets"])
    plugin = execute_cli([cli, "run", "--open", FILE, "--plugin", inspector, "--command", TOOL], invocation(step))
    assert plugin["results"] == [result] and not plugin["events"]


def test_preview_features_on_oriented_and_reflected_sharing(document):
    plan = json.loads((EXAMPLES / "feature-reports.json").read_bytes())
    expected = as_json(apply(document, plan["steps"], action="preview")["results"])
    cli, _, _ = modules()
    assert execute_cli([cli, "run"], plan)["results"] == expected
    rows = expected[-1]["items"]
    assert [row["cylinders"][0]["height_m"] for row in rows] == pytest.approx([3, 3, 3])
    for row, axis in zip(rows, [2, 0, 2], strict=True):
        assert abs(row["cylinders"][0]["axis"][axis]) == pytest.approx(1)
        assert len(row["planes"]) == 2
    assert not document.scene.groups


def test_warm_projection_does_not_leak_a_staged_resize_or_orientation(document):
    made = apply(document, PROFILE)
    refs = [{"id": x} for x in made["events"][0]["changes"]["created"]]
    step = reports(refs, handles=False)
    before, = check(document, step)
    assert not any("stamp" in target for target in before["targets"])
    rotate = {"op": "rotate", "target": refs[1], "axis": "y", "degrees": 90}
    changes = [step, resize(refs[1], height=4000), step, rotate, step]
    rev = document.revision
    dry = apply(document, changes, action="preview", access=False)
    assert dry["ok"] and not dry["events"]
    assert not apply(document, changes + [{"op": "get", "target": {"id": "missing"}}])["ok"]
    assert document.revision == rev and check(document, step) == [before]
    committed = apply(document, changes)
    affected(committed, (refs[0]["id"], "gp"))
    assert committed["results"] == dry["results"]
    start, _, resized, _, turned = as_json(committed["results"])
    assert start == before
    assert all(row["cylinders"][0]["height_m"] == pytest.approx(4) for row in resized["items"])
    assert turned["items"][0] == resized["items"][0]
    assert abs(turned["items"][1]["cylinders"][0]["axis"][0]) == pytest.approx(1)
    same_estimates(check(document, step), [turned])
    for action, expected in [("undo", before), ("redo", turned)]:
        affected(apply(document, [], action=action), (refs[0]["id"], "gp"))
        same_estimates(check(document, step), [expected])


def test_one_invalidation_per_definition_despite_thousands_of_placements(document):
    from tests.test_formo_model_component_height import GRID

    whole = apply(document, GRID)
    ids = whole["events"][0]["changes"]["created"]
    assert len(ids) == 5001
    affected(whole, (ids[0], "gm"))
    reply = apply(document, [resize({"id": ids[-1]}, 5001, 2750)])
    assert affected(reply, (ids[0], "g"))["updated"] == ids
    step = {"op": "changes_since", "since": whole["revision"], "filter": {"definitions": [ids[0]]}}
    assert check(document, step)[0]["items"] == as_json(reply["events"])
