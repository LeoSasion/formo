# SPDX-License-Identifier: GPL-3.0-or-later
"""All-pairs checks through real hosts. Each pair uses the single-query semantics."""
from itertools import combinations
import json
from pathlib import Path

import pytest
from PySide6.QtGui import QVector3D

from formats import igz
from tests.test_formo_model_api import apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_wasm_plugins import modules

EXAMPLES = Path(__file__).resolve().parents[1] / "examples" / "model"


def read(name):
    return json.loads((EXAMPLES / (name + ".json")).read_text(encoding="utf8"))


def ref(name):
    return {"ref": name}


def box(name, origin):
    return {"op": "box", "as": name, "name": name, "origin": origin, "size": [1000, 1000, 1000]}


def scan(targets, gap=0, **kw):
    return {"op": "check_clearances", "targets": targets, "max_gap": gap, **kw}


def comparable(row):
    assert row["kind"] == "clearance"
    return {k: v for k, v in row.items() if k != "kind"}


def test_shared_cylinders_native_and_guest_on_a_live_file(document, tmp_path):
    cli, _, inspector = modules()
    source = read("shared-columns")
    query = read("check-clearances")
    ids = apply(document, source["steps"])["events"][0]["changes"]["created"]
    state = document.revision, document.history.state
    live = apply(document, query["steps"], action="query", access=False)
    assert state == (document.revision, document.history.state) and not live["events"]
    row, = live["results"]
    assert row["kind"] == "clearances" and row["ids"] == ids
    assert row["pairs"] == 3 and row["max_gap_m"] == .1 and row["total"] == 1
    hit, = row["items"]
    assert (hit["a"], hit["b"]) == (ids[0], ids[2])
    assert hit["gap_m"] == 0 and hit["contact"] == "contact_or_thin_overlap"
    model = tmp_path / "间距.fm"
    igz.save_scene(document.scene, model)
    before = model.read_bytes()
    run = [cli, "run", "--open", model]
    native = execute_cli(run, query)
    args = {k: v for k, v in query["steps"][0].items() if k != "op"}
    guest = execute_cli([*run, "--plugin", inspector, "--command", "formo.inspect.clearances"],
                        {"action": "query", "arguments": args})
    assert native["results"] == guest["results"] == [row]
    assert before == model.read_bytes()


def test_ordered_pages_equal_individual_pairs_and_history_sees_staged_transforms(document):
    setup = [box("a", [0, 0, 0]), box("b", [1500, 0, 0]),
             box("c", [0, 1000, 0]), box("d", [500, 500, 0])]
    targets = [ref(n) for n in "cadb"]
    individual = [{"op": "clearance", "a": a, "b": b} for a, b in combinations(targets, 2)]
    shift = {"op": "translate", "target": ref("b"), "delta": [-500, 0, 0]}
    steps = setup + individual + [scan(targets, 500), scan(targets, 500, limit=2),
                                  scan(targets, 500, offset=2), scan(targets, 500, offset=200),
                                  scan(targets), shift, scan(targets)]
    for action in ("validate", "preview", "apply"):
        reply = apply(document, steps, action=action, access=action == "apply")
        assert reply["ok"], reply.get("error")
        if action == "validate":
            assert not reply["results"]
            continue
        rows = reply["results"]
        wanted = [comparable(r) for r in rows[4:10] if r["gap_m"] <= .5]
        full, first, second, beyond, old, _, moved = rows[10:]
        assert full["items"] == wanted == first["items"] + second["items"]
        assert full["pairs"] == 6 and full["total"] == first["total"] == beyond["total"] == len(wanted)
        assert not beyond["items"] and len(first["items"]) == 2
        assert set(r["contact"] for r in wanted) == {
            "separated", "contact_or_thin_overlap", "likely_overlap"}
        assert any(r["gap_m"] == .5 for r in wanted)
        assert old["items"] == [r for r in wanted if r["gap_m"] == 0]
        assert moved["total"] > old["total"]
        if action == "preview":
            assert not document.scene.groups and not document.history.undo_stack
            assert full["ids"] == ["preview:2", "preview:0", "preview:3", "preview:1"]
    assert len(document.history.undo_stack) == 1 and len(reply["events"]) == 1
    check = scan([{"id": uid} for uid in moved["ids"]])
    assert apply(document, [], action="undo")["ok"] and not document.scene.groups
    assert apply(document, [], action="redo")["ok"]
    assert apply(document, [check], action="query", access=False)["results"] == [moved]


@pytest.mark.parametrize("query,code,item", [
    (scan([ref("a")]), "limit", None),
    (scan([ref("a")] * 65), "limit", None),
    (scan([ref("a"), ref("b")], -1), "range", None),
    (scan([ref("a"), ref("b")], limit=101), "limit", None),
    (scan([ref("a"), ref("a")]), "duplicate_target", 1),
    (scan({"filter": {"layer": "Layer 0"}, "expected": 3}), "count_mismatch", None),
    (scan({"filter": {}, "expected": 2}), "invalid_filter", None),
    (scan([ref("a"), ref("b")]), "solid_required", 1),
])
def test_rejected_selection_rolls_back_even_distant_geometry(document, query, code, item):
    before = document.revision
    steps = [box("a", [0, 0, 0]), {"op": "define_material", "name": "red", "rgb": [255, 0, 0]},
             {"op": "rectangle", "as": "b", "size": [400, 200], "origin": [999900, 0, 0]}, query]
    bad = apply(document, steps)
    assert bad["error"]["code"] == code and bad["error"]["step"] == 3
    assert bad["error"].get("item") == item
    assert not bad["results"] and not bad["events"] and document.revision == before
    assert not document.scene.groups and not document.scene.materials and not document.history.undo_stack


def test_existing_loose_edge_and_locked_object_survive_failed_edit(document):
    assert apply(document, [box("a", [0, 0, 0]), box("b", [3000, 0, 0])])["ok"]
    a, b = document.scene.groups
    a.locked = True
    ids = [{"id": g.uid} for g in (a, b)]
    row, = apply(document, [scan(ids)], action="query", access=False)["results"]
    assert not row["items"] and row["pairs"] == 1
    edge = b.mesh.add_edge(QVector3D(20, 0, 0), QVector3D(40, 0, 0))
    state = document.revision, document.history.state
    result = apply(document, [{"op": "rename", "target": ids[1], "name": "edited"}, scan(ids)])
    assert result["error"]["code"] == "solid_required" and result["error"]["item"] == 1
    assert state == (document.revision, document.history.state)
    assert b.name == "b" and a.locked and edge in b.mesh.edges


def test_discovery_shows_pair_range_for_model_and_plugin():
    cli, _, inspector = modules()
    tools = execute_cli([cli, "schema", "--plugin", inspector], None)["tools"]
    schemas = {t["name"]: t["inputSchema"] for t in tools}
    model = schemas["formo_model"]
    operations = {v["properties"]["op"]["const"]: v["properties"] for v in model["$defs"]["Step"]["oneOf"]}
    guest = schemas["formo.inspect.clearances"]
    assert set(guest["properties"]["action"]["enum"]) == {"query", "preview", "validate"}
    for s, args in ((model, operations["check_clearances"]), (guest, guest["properties"]["arguments"]["properties"])):
        ref_name = args["targets"]["$ref"].split("/")[-1]
        explicit, filtered = s["$defs"][ref_name]["anyOf"]
        count = filtered["properties"]["expected"]
        assert explicit["minItems"] == count["minimum"] == 2
        assert explicit["maxItems"] == count["maximum"] == 64
        assert args["max_gap"]["minimum"] == 0 and args["limit"]["maximum"] == 100


@pytest.mark.parametrize("threshold", [0, 120, 125, 4000])
def test_exact_pairs_near_contact_inside_a_hole_and_after_mirroring(document, threshold):
    # Contacts around zero exercise Sculta's scale-dependent comparison.
    setup = [box("a", [-1000, 0, 0]), box("b", [1e-10, 0, 0]), box("c", [1e-6, 0, 0]),
             {"op": "polygon", "as": "plate", "origin": [5000, 0, 0],
              "vertices": [[0, 0], [3000, 0], [3000, 3000], [0, 3000]],
              "holes": [[[1000, 1000], [1000, 2000], [2000, 2000], [2000, 1000]]]},
             {"op": "extrude", "target": ref("plate"), "height": 500},
             {"op": "cylinder", "as": "post", "origin": [6500, 1500, 0],
              "radius": 375, "height": 1000, "segments": 48},
             {"op": "make_component", "target": ref("post")},
             {"op": "instance", "target": ref("post"), "as": "other", "origin": [8500, 1500, 0]},
             {"op": "mirror", "target": ref("other"), "axis": "x"}]
    targets = [ref(name) for name in ("plate", "post", "a", "b", "c", "other")]
    pairs = [{"op": "clearance", "a": a, "b": b} for a, b in combinations(targets, 2)]
    result = apply(document, setup + pairs + [scan(targets, threshold)], action="preview", access=False)
    assert result["ok"], result.get("error")
    items = [comparable(r) for r in result["results"][len(setup):-1]]
    row = result["results"][-1]
    assert row["pairs"] == len(items) == 15
    assert items[0]["gap_m"] == pytest.approx(.125)
    by_pair = {(x["a"], x["b"]): x for x in items}
    assert by_pair["preview:0", "preview:1"]["gap_m"] == 0
    assert by_pair["preview:0", "preview:2"]["gap_m"] > 0
    assert row["items"] == [r for r in items if r["gap_m"] <= threshold / 1000]
    assert not result["events"] and not document.scene.groups

def test_spacing_is_never_shared_across_orientations_definitions_or_queries(document):
    steps = [{"op": "box", "size": [2000, 1000, 1000], "as": "a"},
             {"op": "make_component", "target": ref("a")},
             {"op": "instance", "as": "b", "target": ref("a"), "origin": [2500, 0, 0]},
             {"op": "instance", "as": "c", "target": ref("a"), "origin": [0, 10000, 0]},
             {"op": "instance", "as": "d", "target": ref("a"), "origin": [2500, 10000, 0]},
             box("e", [0, 20000, 0]), {"op": "make_component", "target": ref("e")},
             {"op": "instance", "as": "f", "target": ref("e"), "origin": [2500, 20000, 0]}]
    subset = [ref(n) for n in "abcdef"]
    turn = {"op": "edit_objects", "targets": subset[2:4], "edit": {"op": "rotate_z", "degrees": 90}}
    shift = {"op": "translate", "target": subset[1], "delta": [500, 0, 0]}
    query = scan(subset, 2000)
    dry = apply(document, steps + [query, turn, query, shift, query], action="preview", access=False)
    assert dry["ok"], dry.get("error")
    rows = dry["results"][-5::2]
    assert [[q["gap_m"] for q in row["items"]] for row in rows] == [
        [.5, .5, 1.5], [.5, 1.5, 1.5], [1., 1.5, 1.5]]
    assert not document.scene.groups and not dry["events"]


@pytest.mark.parametrize("columns", [6, 128])
def test_current_pose_after_filtering_across_an_uncommitted_split(document, columns):
    # A small workbench scene returns complete records, a large scene streams
    # selected columns only. Both must honor the same uncommitted edits.
    start = [box("seed", [-3000, 0, 0]), {"op": "make_component", "target": ref("seed")},
             {"op": "place_instances", "target": ref("seed"),
              "grid": {"counts": [columns, 1, 1], "spacing": [2000, 0, 0]}}]
    ids = apply(document, start)["events"][0]["changes"]["created"]
    targets = {"filter": {"origin": {"min": [0, 0, 0], "max": [5100, 0, 0]}}, "expected": 3}
    placed = [{"id": uid} for uid in ids[1:4]]
    moved = [{"op": "make_unique", "target": {"id": ids[0]}},
             {"op": "translate", "target": placed[1], "delta": [1000, 0, 0]}]
    check = scan(targets, 1500)
    assert apply(document, [check], action="query", access=False)["results"][0]["total"] == 2
    dry = apply(document, moved + [check, scan(placed, 1500)], action="preview", access=False)
    assert dry["ok"], dry.get("error")
    filtered, explicit = dry["results"][-2:]
    assert filtered == explicit and filtered["ids"] == ids[1:4] and filtered["total"] == 1
    hit, = filtered["items"]
    assert (hit["a"], hit["b"], hit["gap_m"]) == (ids[2], ids[3], 0.)
    assert apply(document, [check], action="query", access=False)["results"][0]["total"] == 2
    published = apply(document, moved + [check])
    assert published["results"][-1] == filtered
    assert apply(document, [], action="undo")["ok"]
    assert apply(document, [], action="redo")["ok"]
    assert apply(document, [check], action="query", access=False)["results"] == [filtered]


def test_a_new_orientation_uses_its_own_extent_in_the_same_recipe(document):
    pair = [ref("p"), ref("q")]
    steps = [{"op": "box", "as": "p", "size": [2000, 1000, 1000]},
             {"op": "make_component", "target": ref("p")},
             {"op": "instance", "target": ref("p"), "origin": [-1000, 2000, 0], "as": "q"},
             scan(pair), {"op": "rotate_z", "target": ref("p"), "degrees": 90}, scan(pair),
             {"op": "mirror", "target": ref("p"), "axis": "y"}, scan(pair)]
    dry = apply(document, steps, action="preview", access=False)
    assert dry["ok"], dry.get("error")
    assert [row["total"] for row in dry["results"][3::2]] == [0, 1, 0]
    assert not document.scene.groups and not dry["events"]
