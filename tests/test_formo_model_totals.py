# SPDX-License-Identifier: GPL-3.0-or-later
"""One quantity result for the same ordered placements through every host."""
import json

import pytest

from core import lazy_mesh
from formats import igz
from scripts import workbench_model_api as model
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_linework import EXAMPLES, SQUARE, as_json, examine
from tests.test_formo_wasm_plugins import modules

STEPS = json.loads((EXAMPLES / "summarize.json").read_bytes())["steps"]
GRID = json.loads((EXAMPLES / "column-grid.json").read_bytes())["steps"][:5]
P = {"ref": "p"}
Q = {"ref": "q"}
TOOL = "formo.inspect.totals"


def summary(targets):
    return {"op": "summarize_objects", "targets": targets}


def layer(n, name="Layer 0"):
    return {"filter": {"layer": name}, "expected": n}


def read(doc, steps):
    before = doc.revision, doc.history.state
    result = apply(doc, steps, action="query", access=False)
    assert result["ok"] and not result["events"], result.get("error")
    assert before == (doc.revision, doc.history.state)
    return as_json(result["results"])


def check_reference(doc, ids, sources):
    exact = [op for uid in ids for op in examine(uid)]
    rows = read(doc, [summary([{"id": uid} for uid in ids]), *exact])
    geometry = [row["geometry"] for row in rows[1::2]]
    topo = [row["topology"] for row in rows[2::2]]
    counts = {key: sum(g[key] for g in geometry) for key in ("vertices", "edges", "faces")}
    counts["bounds"] = [[combine(g["bounds"][j][k] for g in geometry) for k in range(3)]
                        for j, combine in enumerate((min, max))]
    area, solids, volume = 0., 0, 0.
    for t in topo:
        area += t["area_m2"]
        if t["volume_m3"] is not None:
            solids += 1
            volume += t["volume_m3"]
    assert rows[0] == {"kind": "summary", "placements": len(ids), "sources": sources,
                       "solids": solids, "geometry": counts, "area_m2": area,
                       "volume_m3": volume if solids == len(ids) else None}
    return rows[0]


def test_slabs_with_holes_and_wire_reopen_in_both_hosts(document, tmp_path):
    cli, _, inspector = modules()
    doc = document
    start = doc.revision
    dry = apply(doc, STEPS, action="preview", access=False)
    assert dry["ok"] and not dry["events"], dry.get("error")
    assert apply(doc, STEPS, action="validate", access=False)["ok"]
    assert doc.revision == start and not doc.scene.groups
    assert as_json(dry["results"]) == execute_cli([cli, "run"], recipe("preview", STEPS))["results"]
    made = apply(doc, STEPS)
    ids = made["events"][0]["changes"]["created"]
    assert len(ids) == 4
    slabs = check_reference(doc, ids[:3], 1)
    mixed = check_reference(doc, ids, 2)
    assert [slabs, mixed] == as_json(made["results"][4::2])
    assert slabs["geometry"] == {"vertices": 48, "edges": 72, "faces": 30,
                                "bounds": [[0, 0, 3], [6, 4, 9.25]]}
    assert slabs["area_m2"] == 141 and slabs["volume_m3"] == 15
    assert mixed["area_m2"] == 141 and mixed["volume_m3"] is None and mixed["solids"] == 3
    assert mixed["geometry"]["bounds"] == [[-.5, 0, 0], [6.5, 4, 9.25]]
    step = summary(layer(4))
    assert model.execute(doc, recipe("query", [step], start), allow_edit=False)["error"]["code"] == "conflict"
    path = tmp_path / "楼板.fm"
    igz.save_scene(doc.scene, path)
    original = path.read_bytes()
    cmd = [cli, "run", "--open", path]
    direct = execute_cli(cmd, recipe("query", [step]))
    guest = execute_cli(cmd + ["--plugin", inspector, "--command", TOOL],
                        {"action": "query", "arguments": {"targets": layer(4)}})
    assert guest["results"] == direct["results"] == [mixed]
    assert not guest["events"] and original == path.read_bytes()
    other = Document(path)
    try:
        assert read(other, [step]) == [mixed] and check_reference(other, ids[:3], 1) == slabs
    finally:
        other.close()
    assert doc.history.undo() and not doc.scene.groups
    assert doc.history.redo() and read(doc, [step]) == [mixed]


def test_reuse_follows_staged_geometry_orientation_and_ownership(document):
    one, pair = summary([P]), summary([P, Q])
    steps = [{"op": "linework", "as": "p", "points": SQUARE}, one,
             {"op": "fill_profile", "target": P}, one,
             {"op": "extrude", "target": P, "height": 1000}, one,
             {"op": "set_height", "target": P, "height": 2000}, one,
             {"op": "make_component", "target": P},
             {"op": "instance", "as": "q", "target": P, "origin": [0, 0, 0]}, pair,
             {"op": "rotate", "target": Q, "axis": "x", "degrees": 90},
             {"op": "mirror", "target": Q, "axis": "x"}, pair,
             {"op": "make_unique", "target": P}, summary(layer(2))]
    made = apply(document, steps)
    assert made["ok"], made.get("error")
    ids = made["events"][0]["changes"]["created"]
    rows = as_json(made["results"])
    assert [(rows[k]["area_m2"], rows[k]["volume_m3"]) for k in (1, 3, 5, 7, 10)] == [
        (0, None), (1, None), (6, 1), (10, 2), (20, 4)]
    assert rows[10]["sources"] == rows[13]["sources"] == 1
    assert rows[13]["geometry"]["bounds"] == [[-1, -2, 0], [1, 1, 2]]
    assert rows[-1] == dict(rows[13], sources=2) == check_reference(document, ids, 2)
    assert read(document, [summary(layer(2))]) == [rows[-1]]


@pytest.mark.parametrize("bad, code, item", [
    (summary([]), "limit", None),
    (summary(layer(8193)), "limit", None),
    (summary(layer(2)), "count_mismatch", None),
    (summary([P, P]), "duplicate_target", 1),
    (summary([P, {"id": "missing"}]), "not_found", 1),
])
def test_aborted_summary_preserves_redo(document, bad, code, item):
    first = apply(document, STEPS)
    assert document.history.undo()
    rev = document.revision
    steps = [{"op": "box", "as": "p", "size": [1, 2, 3]}, summary([P]), bad]
    aborted = apply(document, steps)
    assert not aborted["ok"] and not aborted["events"] and not aborted["results"]
    error = aborted["error"]
    assert (error["code"], error.get("item"), error["step"]) == (code, item, 2)
    assert not document.scene.groups and document.revision == rev and document.history.redo()
    assert [g.uid for g in document.scene.groups] == first["events"][0]["changes"]["created"]


def test_large_array_reuses_shared_mesh_and_enforces_both_limits(document):
    placed = summary(layer(5000, "东区"))
    result = apply(document, [*GRID, placed])
    assert result["ok"], result.get("error")
    doc = document
    root = doc.scene.groups[0]
    plan = lazy_mesh.plan_of(root.mesh)
    assert plan is not None
    row, = read(doc, [placed])
    assert row == as_json(result["results"][-1])
    assert row["placements"] == row["solids"] == 5000 and row["sources"] == 1
    assert row["geometry"]["faces"] == 3850000
    assert row["geometry"]["edges"] == 11520000
    assert row["geometry"]["vertices"] == 7680000
    t, = read(doc, [{"op": "inspect", "target": {"id": root.uid}}])
    for field in ["area_m2", "volume_m3"]:
        value = 0.
        for _ in range(5000):
            value += t["topology"][field]
        assert row[field] == value
    err = apply(doc, [placed, placed], action="query", access=False)["error"]
    assert (err["code"], err["step"]) == ("limit", 1)
    assert lazy_mesh.plan_of(root.mesh) is plan
    assert doc.history.undo() and not doc.scene.groups
    boxes = [{"op": "box", "size": [1000, 1000, 1000]}] * 65
    err = apply(doc, [*boxes, summary(layer(65))])["error"]
    assert (err["code"], err["step"], err["item"]) == ("limit", 65, 64)
    assert not doc.scene.groups and doc.history.redo()


def test_nonmanifold_locked_leaf_retains_counts_and_nested_rejects(document):
    from PySide6.QtGui import QVector3D as V
    from core.group import Group

    group = Group(name="Shared edge")
    document.scene.groups.append(group)
    graph = group.mesh
    a, b = V(0, 0, 0), V(3, 4, 0)
    for p in [V(0, 0, 1), V(0, 1, -1), V(0, -1, -1)]:
        graph.add_face([a, b, p])
    group.locked = True
    row = check_reference(document, [group.uid], 1)
    assert row["geometry"]["faces"] == 3 and row["volume_m3"] is None
    group.children.append(Group(name="child"))
    err = apply(document, [summary([{"id": group.uid}])], action="query", access=False)["error"]
    assert (err["code"], err["item"]) == ("placement", 0)
