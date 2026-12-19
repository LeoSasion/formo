# SPDX-License-Identifier: GPL-3.0-or-later
"""A subtree summary counts each placed mesh in the same order as an explicit selection."""
import json

import pytest
from PySide6.QtGui import QMatrix4x4

from core.group import Group
from formats import igz
from tests.test_formo_model_api import apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_component_height import resize
from tests.test_formo_model_hierarchy import FILE, tower, world_measurement  # noqa: F401
from tests.test_formo_model_height import fixture
from tests.test_formo_model_linework import EXAMPLES, as_json
from tests.test_formo_model_members import ROOT, SECOND, TIP
from tests.test_formo_model_place_assembly import STEPS, BUILDING, single
from tests.test_formo_model_totals import read, summary, TOOL
from tests.test_formo_wasm_plugins import modules

PLAN = json.loads((EXAMPLES / "summarize-assembly.json").read_bytes())


def collect(target):
    return {"op": "summarize_assembly", "target": target}


def compare_guest(path, target, expected):
    cli, _, inspector = modules()
    command = [cli, "run", "--open", path, "--plugin", inspector, "--command", TOOL]
    reply = execute_cli(command, {"action": "query", "arguments": {"assembly": target}})
    assert reply["ok"] and reply["results"] == [expected] and not reply["events"]


def test_saved_hidden_and_locked_columns_match_full_selection_and_one_floor(tower):
    root, = tower.scene.groups
    targets = [{"root_id": root.uid, "path": [level.uid, part.uid]}
               for level in root.children for part in level.children]
    assert [s["target"] for s in PLAN["steps"]] == [ROOT, SECOND]
    items = read(tower, PLAN["steps"])
    assert items == read(tower, [summary(targets), summary(targets[3:])])
    assert items[0]["geometry"] == world_measurement(root)
    assert [item["placements"] for item in items] == [6, 3]
    assert [item["sources"] for item in items] == [1, 1]
    assert read(tower, [collect(TIP)]) == read(tower, [summary([TIP])])
    cli, _, _ = modules()
    assert items == execute_cli([cli, "run", "--open", FILE], PLAN)["results"]
    for target, expected in zip((ROOT, SECOND), items, strict=True):
        compare_guest(FILE, target, expected)


def test_staged_assembly_preview_current_world_and_undo(document, tmp_path):
    cli, _, _ = modules()
    stages = [*STEPS[:7], collect(BUILDING), *STEPS[7:], collect(BUILDING)]
    validation = apply(document, stages, action="validate", access=False)
    assert validation["ok"] and not validation["results"] and not document.scene.groups
    dry = apply(document, stages, action="preview", access=False)
    assert dry["ok"] and not dry["events"] and not document.scene.groups
    assert execute_cli([cli, "run"], recipe("preview", stages))["results"] == as_json(dry["results"])
    result = apply(document, stages)
    assert result["ok"] and len(result["events"]) == 1
    base, group = document.scene.groups
    original, mirrored = [as_json(result["results"])[i] for i in (7, 11)]
    assert original["geometry"]["bounds"] != mirrored["geometry"]["bounds"]
    for i, total in zip((6, 10), (original, mirrored), strict=True):
        assert total["geometry"] == as_json(result["results"][i]["geometry"])
        assert total["volume_m3"] == 18 and total["area_m2"] == 66
        assert total["placements"] == total["solids"] == 3
    target = {"id": group.uid}
    assert read(document, [collect(target)]) == [mirrored]
    assert read(document, [collect({"id": base.uid})]) == read(document, [summary([{"id": base.uid}])])
    assert document.history.undo() and not document.scene.groups
    assert document.history.redo() and read(document, [collect(target)]) == [mirrored]
    path = tmp_path / "assembly.fm"
    igz.save_scene(document.scene, path)
    compare_guest(path, target, mirrored)


@pytest.mark.parametrize("shape", ["box", "slab", "12", "768"])
def test_staged_height_orientation_and_definition_handoff(document, tmp_path, shape):
    start = fixture(shape)
    col = {"ref": start[0]["as"]}
    stages = [*start, {"op": "make_component", "target": col}, resize(col, 1, 5000),
              single(col), collect({"ref": "block"})]
    made = apply(document, stages)
    assert made["ok"], made.get("error")
    root, block = document.scene.groups
    target = {"id": block.uid}
    check = collect(target)
    first = as_json(made["results"][-1])
    assert first["geometry"] == world_measurement(block)
    assert first["placements"] == first["solids"] == 3 and first["sources"] == 1
    assert [first] == read(document, [check])
    path = tmp_path / "source.fm"
    igz.save_scene(document.scene, path)
    cli, _, _ = modules()
    changes = [check, {"op": "make_unique", "target": {"id": root.uid}}, check,
               {"op": "rotate", "target": target, "axis": "y", "degrees": 90}, check]
    applied = apply(document, changes)
    assert applied["ok"], applied.get("error")
    rows = as_json(applied["results"])
    assert rows == execute_cli([cli, "run", "--open", path], recipe("apply", changes))["results"]
    assert rows[0] == rows[2] == first and rows[4]["geometry"] == world_measurement(block)
    assert rows[4]["geometry"] != rows[0]["geometry"]
    assert document.history.undo() and read(document, [check]) == [first]
    assert document.history.redo() and read(document, [check]) == [rows[4]]


def test_container_and_child_share_one_mesh_but_both_count(document, tmp_path):
    start = fixture("box")
    t = {"ref": "b"}
    assert apply(document, [*start, {"op": "make_component", "target": t},
                            {"op": "instance", "target": t, "origin": [10000, 0, 0]}])["ok"]
    root, leaf = document.scene.groups
    root.adopt([leaf])
    document.scene.groups[:] = [root]
    path = {"root_id": root.uid, "path": [leaf.uid]}
    target = {"id": root.uid}
    check = [collect(target), summary([path]), {"op": "list_edges", "target": path}, collect(path)]
    before = read(document, check)
    assert before[0]["placements"] == 2 and before[0]["sources"] == 1
    assert before[0]["geometry"] == world_measurement(root)
    assert before[0]["volume_m3"] == 2 * before[1]["volume_m3"]
    assert before[1] == before[3] and before[2]["total"] == 12
    file = tmp_path / "own-geometry.fm"
    igz.save_scene(document.scene, file)
    cli, _, _ = modules()
    assert execute_cli([cli, "run", "--open", file], recipe("query", check))["results"] == before
    failed = apply(document, [*check, {"op": "inspect", "target": target}], action="query")
    assert failed["error"]["code"] == "placement" and not failed["results"]


def test_incomplete_geometry_counts_wire_and_nonmanifold_faces_in_original_order(document):
    from PySide6.QtGui import QVector3D as V
    wire, open_face, radial = [Group(name=name) for name in ("轴线", "开面", "共边")]
    a, b = V(), V(1, 0, 0)
    wire.mesh.add_edge(a, b)
    open_face.mesh.add_face([a, b, V(0, 2, 0)])
    for p in (V(0, 1, 0), V(0, -1, 0), V(0, 0, 1)):
        radial.mesh.add_face([a, b, p])
    wire.adopt([radial, open_face])
    open_face.locked, radial.hidden = True, True
    document.scene.groups.append(wire)
    check = collect({"id": wire.uid})
    item, = read(document, [check])
    assert item["geometry"] == world_measurement(wire)
    assert item["placements"] == item["sources"] == 3
    assert item["solids"] == 0 and item["area_m2"] == 2.5 and item["volume_m3"] is None


def test_large_shared_tree_enforces_summary_budget_without_losing_redo(document):
    part = {"op": "place_instances", "target": {"ref": "column"},
            "grid": {"counts": [64, 64, 1], "spacing": [4000, 5000, 0]}}
    setup = [*STEPS[:2], {"op": "place_assembly", "as": "building", "name": "West",
                          "children": [part]}, collect(BUILDING)]
    made = apply(document, setup)
    assert made["ok"], made.get("error")
    target = {"id": document.scene.groups[-1].uid}
    expected = as_json(made["results"][-1])
    assert expected["placements"] == expected["solids"] == 4096 and expected["sources"] == 1
    step = collect(target)
    assert read(document, [step, step]) == [expected] * 2
    rename = {"op": "rename", "target": target, "name": "New"}
    assert apply(document, [rename])["ok"] and document.history.undo()
    before = document.revision, document.history.state
    failed = apply(document, [rename, step, step, step])
    assert not failed["ok"] and not failed["results"] and not failed["events"]
    assert (failed["error"]["code"], failed["error"]["step"]) == ("limit", 3)
    assert before == (document.revision, document.history.state)
    assert document.scene.groups[-1].name == "West" and document.history.redo()


def test_limits_count_distinct_sources_even_if_shapes_look_identical(document):
    from PySide6.QtGui import QVector3D as V
    root = Group(name="many")
    nodes = []
    for n in range(65):
        node = Group(name=str(n))
        node.xform = QMatrix4x4()
        node.xform.translate(0, 0, n)
        node.mesh.add_edge(V(), V(1, 0, 0))
        nodes.append(node)
    root.adopt(nodes[:64])
    document.scene.groups.append(root)
    step = collect({"id": root.uid})
    assert read(document, [step])[0]["sources"] == 64
    root.adopt(nodes)
    failed = apply(document, [step], action="query")
    assert not failed["results"] and failed["error"]["code"] == "limit"


@pytest.mark.parametrize("issue", ["empty", "managed", "orientation", "same_id"])
def test_bad_subtree_aborts_prior_changes(tower, issue):
    root, = tower.scene.groups
    level = root.children[-1]
    last = level.children[-1]
    if issue == "empty":
        level.adopt([*level.children, Group()])
    elif issue == "managed":
        last.ifc = {"type": "IfcColumn"}
    elif issue == "orientation":
        last.xform.rotate(15, 1, 0, 0)
    else:
        last.uid = root.uid
    before = root.name, tower.revision, tower.history.state
    failed = apply(tower, [{"op": "rename", "target": ROOT, "name": "partial"}, collect(ROOT)])
    assert not failed["ok"] and not failed["results"] and not failed["events"]
    assert failed["error"]["step"] == 1
    assert failed["error"]["code"] == {"orientation": "placement", "same_id": "definition_conflict"}.get(issue, "geometry")
    assert before == (root.name, tower.revision, tower.history.state)


@pytest.mark.parametrize("container_first", [True, False])
def test_reading_container_mesh_never_grants_definition_edit_rights(document, tmp_path, container_first):
    from tests.test_formo_model_mixed_definitions import refused
    source = {"ref": "b"}
    assert apply(document, [*fixture("box"), {"op": "make_component", "target": source},
                            {"op": "instance", "target": source, "origin": [4000, 0, 0]},
                            {"op": "box", "size": [700, 700, 700]}])["ok"]
    root, peer, child = document.scene.groups
    root.adopt([child])
    document.scene.groups[:] = [root, peer] if container_first else [peer, root]
    initial = root.mesh
    assert peer.mesh is initial and child.mesh is not initial
    path = tmp_path / "root-owner.fm"
    igz.save_scene(document.scene, path)
    target = {"id": root.uid}
    before, = read(document, [collect(target)])
    assert before["sources"] == before["placements"] == 2
    steps = [{"op": "rename", "target": target, "name": "pending"}, collect(target),
             resize({"id": peer.uid}, 1, 7000)]
    expected = document.revision, document.history.state, root.name
    for result in (apply(document, steps), refused(path, steps)):
        assert not result["ok"] and not result["events"] and not result["results"]
        assert (result["error"]["code"], result["error"]["step"]) == ("definition_conflict", 2)
    assert expected == (document.revision, document.history.state, root.name)
    assert peer.mesh is root.mesh is initial and read(document, [collect(target)]) == [before]
