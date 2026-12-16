# SPDX-License-Identifier: GPL-3.0-or-later
"""Read-only child addresses use the parent's latest pose and the original geometry."""
import json

import pytest
from PySide6.QtGui import QVector3D

from core.group import iter_placements
from formats import igz
from tests.test_formo_model_api import apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_component_height import resize
from tests.test_formo_model_height import fixture
from tests.test_formo_model_hierarchy import FILE, tower  # noqa: F401
from tests.test_formo_model_linework import EXAMPLES, as_json
from tests.test_formo_model_place_assembly import single
from tests.test_formo_model_preview import decoded
from tests.test_formo_model_rays import cast, ray
from tests.test_formo_model_snap import snap
from tests.test_formo_model_totals import read
from tests.test_formo_wasm_plugins import modules

PLAN = json.loads((EXAMPLES / "query-members.json").read_bytes())
STEPS = PLAN["steps"]
SECOND = STEPS[0]["target"]
TIP = STEPS[1]["target"]
ROOT = {"id": TIP["root_id"]}
PAIR = STEPS[-1]["targets"]


def world_bounds(root, nodes):
    import numpy as np
    world = dict(iter_placements(root))
    points = np.array([world[group].map(vertex.position).toTuple()
                       for group in nodes for vertex in group.mesh.vertices])
    return [points.min(axis=0).tolist(), points.max(axis=0).tolist()]


def test_member_addresses_agree_with_real_matrices_and_guest(tower):
    cli, _, inspector = modules()
    root, = tower.scene.groups
    level = root.children[-1]
    tip = level.children[-1]
    rows = read(tower, STEPS)
    assert rows == execute_cli([cli, "run", "--open", FILE], PLAN)["results"]
    assert rows[0]["id"] == level.uid and rows[0]["geometry"]["bounds"] == world_bounds(root, level.children)
    member = rows[1]["object"]
    assert member["id"] == tip.uid and member["editable"] is False
    assert member["translation"] == [11, 15, 6.5]
    assert rows[2]["geometry"]["bounds"] == world_bounds(root, [tip])
    assert rows[3]["topology"]["watertight"]
    assert rows[5]["sources"] == 1 and rows[5]["placements"] == rows[5]["solids"] == 2
    matrix = dict(iter_placements(root))[tip]
    data = matrix.data()
    for edge, stored in zip(rows[4]["items"], tip.mesh.edges[:2], strict=True):
        for key, point in (("start", stored.v0.position), ("end", stored.v1.position)):
            # list_edges keeps the f64 sum of the stored coordinates. The
            # workbench display rounds it once more when writing QVector3D.
            xyz = point.toTuple()
            exact = tuple(data[i+12] + sum(data[i+4*j]*xyz[j] for j in range(3)) for i in range(3))
            assert tuple(edge[key]) == exact
            assert QVector3D(*edge[key]).toTuple() == matrix.map(point).toTuple()

    def plugin(name, arguments):
        return execute_cli([cli, "run", "--open", FILE, "--plugin", inspector,
                            "--command", "formo.inspect." + name],
                           {"action": "query", "arguments": arguments})["results"]

    assert plugin("solids", {"ids": [TIP], "include_bounds": True}) == rows[2:4]
    assert plugin("totals", {"targets": PAIR}) == [rows[5]]
    assert plugin("edges", {"id": root.uid, "path": TIP["path"], "limit": 2}) == [rows[4]]


def test_rays_snaps_clearance_topology_selection_and_preview_share_the_leaf(tower):
    cli, _, _ = modules()
    steps = [
        cast(ray(10000, 15250, 20000), targets=PAIR),
        snap([11000, 15000, 6500], targets=PAIR, tolerance=1),
        {"op": "check_clearances", "targets": PAIR, "max_gap": 25000},
        {"op": "features", "target": TIP},
        {"op": "select_faces", "target": TIP, "by": "top"},
        {"op": "section", "target": TIP, "z": 6600},
        {"op": "render_selection", "targets": PAIR, "view": "iso", "size": 128},
    ]
    rows = read(tower, steps)
    native = execute_cli([cli, "run", "--open", FILE], recipe("query", steps))
    assert native["results"] == rows
    assert rows[0]["items"][0]["id"] == rows[1]["items"][0]["id"] == TIP["path"][-1]
    assert rows[0]["items"][0]["point"] == [10, 15.25, 6.75]
    assert rows[2]["total"] == 1
    assert rows[4]["total"] == 1
    assert rows[-1]["ids"] == [p["path"][-1] for p in PAIR]
    decoded(rows[-1], "iso", 128)
    export = {"op": "export_step", "target": TIP, "representation": "planar"}
    item, = read(tower, [export])
    assert item["faces"] == 6 and item["id"] == TIP["path"][-1]
    assert item["text"].startswith("ISO-10303-21;")


@pytest.mark.parametrize("shape", ["box", "slab", "12", "768"])
def test_mixed_leaf_and_top_level_summary_follow_the_current_owner(document, tmp_path, shape):
    cli, _, inspector = modules()
    start = fixture(shape)
    t = {"ref": start[0]["as"]}
    setup = [*start, {"op": "make_component", "target": t}, single(t),
             {"op": "instance", "target": t, "origin": [12000, 0, 0]}]
    result = apply(document, setup)
    assert result["ok"], result.get("error")
    a, block, b = document.scene.groups
    leaf, floor = block.children
    first = {"id": a.uid}
    next_id = {"id": b.uid}
    nested = {"root_id": block.uid, "path": [leaf.uid]}
    end = {"root_id": block.uid, "path": [floor.uid, floor.children[-1].uid]}
    targets = [first, nested, next_id, end]
    totals = {"op": "summarize_objects", "targets": targets}
    steps = [totals, {"op": "make_unique", "target": first}, totals,
             {"op": "make_unique", "target": next_id}, totals,
             {"op": "list_edges", "target": end, "limit": 3}]
    path, saved = tmp_path / "mixed.fm", tmp_path / "after.fm"
    igz.save_scene(document.scene, path)
    native = execute_cli([cli, "run", "--open", path, "--output", saved], recipe("apply", steps))
    before = read(document, [totals])[0]
    made = apply(document, steps)
    assert made["ok"], made.get("error")
    rows = as_json(made["results"])
    assert rows == native["results"]
    assert [rows[i]["sources"] for i in (0, 2, 4)] == [1, 2, 3]
    assert rows[0] == before and read(document, [totals]) == [rows[4]]
    assert [rows[i]["geometry"] for i in (0, 2, 4)] == [before["geometry"]] * 3
    assert len({a.mesh, b.mesh, leaf.mesh}) == 3
    assert document.history.undo() and a.mesh is b.mesh is leaf.mesh
    assert read(document, [totals]) == [before]
    assert document.history.redo() and read(document, [totals]) == [rows[4]]
    result = execute_cli([cli, "run", "--open", saved, "--plugin", inspector,
                          "--command", "formo.inspect.totals"], {"action": "query", "arguments": {"targets": targets}})
    assert result["results"] == [rows[4]]
    assert apply(document, [resize(first, 1, 5000)])["ok"]
    assert read(document, [totals])[0]["volume_m3"] != before["volume_m3"]


def test_world_pose_refresh_and_failure_leave_exact_redo(tower):
    cli, _, _ = modules()
    start = read(tower, STEPS)
    move = {"op": "translate", "target": ROOT, "delta": [1000, 0, 0]}
    plan = [*STEPS, move, *STEPS]
    result = apply(tower, plan)
    assert result["ok"] and result["events"][0]["changes"]["updated"] == [ROOT["id"]]
    assert as_json(result["results"]) == execute_cli([cli, "run", "--open", FILE], recipe("apply", plan))["results"]
    after = read(tower, STEPS)
    assert after[1]["object"]["translation"] == [12, 15, 6.5] and after[3] == start[3]
    assert tower.history.undo() and read(tower, STEPS) == start
    before = tower.revision, tower.history.state
    for bad, error in [
        ({"op": "get", "target": {**TIP, "path": []}}, "limit"),
        ({"op": "get", "target": {**TIP, "path": ["x"] * 33}}, "limit"),
        ({"op": "get", "target": {**TIP, "path": ["preview:child:0"]}}, "id"),
        ({"op": "get", "target": {**TIP, "path": [PAIR[0]["path"][0], TIP["path"][1]]}}, "not_found"),
        ({"op": "get", "target": {"id": TIP["path"][-1]}}, "not_found"),
        ({"op": "inspect", "target": SECOND}, "placement"),
        ({"op": "make_component", "target": TIP}, "read_only"),
        ({"op": "edit_objects", "targets": [ROOT, TIP], "edit": {"op": "set_locked", "locked": False}},
         "read_only"),
        ({"op": "summarize_objects", "targets": [TIP, TIP]}, "duplicate_target"),
    ]:
        rejected = apply(tower, [move, STEPS[3], bad])
        assert not rejected["ok"] and not rejected["results"] and not rejected["events"]
        assert (rejected["error"]["step"], rejected["error"]["code"]) == (2, error)
        assert (tower.revision, tower.history.state) == before
    assert tower.history.redo() and read(tower, STEPS) == after


@pytest.mark.parametrize("issue", ["duplicate", "ancestor", "image", "non_axis"])
def test_invalid_branch_cannot_shadow_or_bypass_parent_restrictions(tower, issue):
    root, = tower.scene.groups
    level = root.children[-1]
    tip = level.children[-1]
    if issue == "duplicate":
        level.children[0].uid = tip.uid
    elif issue == "ancestor":
        level.source = "linked"
    elif issue == "image":
        tip.images = [object()]
    else:
        level.xform.rotate(17, 0, 0, 1)
    code = {"duplicate": "ambiguous", "non_axis": "placement"}.get(issue, "geometry")
    name, rev, state = root.name, tower.revision, tower.history.state
    for step in STEPS[2:5]:
        result = apply(tower, [{"op": "rename", "target": ROOT, "name": "partial"}, step])
        assert not result["ok"] and result["error"]["code"] == code
        assert (root.name, tower.revision, tower.history.state) == (name, rev, state)


@pytest.mark.parametrize("visible_first", [True, False])
def test_nested_address_keeps_saved_source_after_owner_split_and_resize(document, tmp_path, visible_first):
    from tests.test_formo_model_mixed_definitions import make_file, native, refused
    source = tmp_path / "before.fm"
    dest = tmp_path / "after.fm"
    block, first, _, leaf, (owner, peer, _) = make_file(document, source, "box", visible_first)
    path = {"root_id": block.uid, "path": [leaf.uid]}
    checks = [{"op": "inspect", "target": path}, {"op": "measure", "target": path},
              {"op": "list_edges", "target": path}, {"op": "inspect", "target": owner},
              {"op": "summarize_objects", "targets": [path, peer, owner]}]
    start = read(document, checks)
    detach = {"op": "make_unique", "target": owner}
    height = resize(owner, 1, 5000)
    blocked = [*checks, detach, height, *checks]
    for error in (apply(document, blocked), refused(source, blocked)):
        assert not error["results"] and not error["events"] and not error["ok"]
        assert (error["error"]["code"], error["error"]["step"]) == ("definition_conflict", 6)
    assert first.mesh is leaf.mesh and read(document, checks) == start
    # Cross-scope definitions must first be separated in a committed batch.
    mid = tmp_path / "split.fm"
    split = [*checks, detach, *checks]
    result = apply(document, split)
    assert result["ok"] and native(source, mid, split)["results"] == as_json(result["results"])
    separate = read(document, checks)
    assert separate == as_json(result["results"][-5:])
    steps = [*checks, height, *checks]
    reply = apply(document, steps)
    assert reply["ok"], reply.get("error")
    actual = as_json(reply["results"])
    assert actual == native(mid, dest, steps)["results"]
    after = read(document, checks)
    assert separate == actual[:5] and after == actual[-5:]
    assert start[:3] == after[:3] and first.mesh is not leaf.mesh
    assert start[3]["topology"]["volume_m3"] != after[3]["topology"]["volume_m3"]
    assert (start[4]["sources"], after[4]["sources"]) == (1, 2)
    cli, _, _ = modules()
    assert execute_cli([cli, "run", "--open", dest], recipe("query", checks))["results"] == after
    assert document.history.undo() and read(document, checks) == separate
    assert document.history.undo() and read(document, checks) == start
    assert document.history.redo() and read(document, checks) == separate
    assert document.history.redo() and read(document, checks) == after


def test_path_index_is_request_local_and_disambiguates_only_the_requested_id(tower):
    root, = tower.scene.groups
    level = root.children[-1]
    first, middle, last = level.children
    expected = read(tower, [STEPS[1]])[0]
    first.uid = middle.uid
    assert read(tower, [STEPS[1]] * 2) == [expected, expected]
    ambiguous = {"op": "get", "target": {"root_id": root.uid, "path": [level.uid, middle.uid]}}
    failed = apply(tower, [STEPS[1], ambiguous], action="query")
    assert not failed["results"] and failed["error"]["code"] == "ambiguous"
    assert failed["error"]["step"] == 1
    level.children.reverse()
    assert level.children[0] is last and read(tower, [STEPS[1]]) == [expected]


def test_repeated_path_keeps_original_logical_scan_limit(tower):
    from core.group import Group
    root, = tower.scene.groups
    root.adopt([*root.children, *(Group() for _ in range(512 - len(root.children)))])
    step = {"op": "get", "target": SECOND}
    assert len(read(tower, [step] * 128)) == 128
    failed = apply(tower, [step] * 129, action="query")
    assert not failed["results"] and not failed["events"]
    assert (failed["error"]["code"], failed["error"]["step"]) == ("limit", 128)
