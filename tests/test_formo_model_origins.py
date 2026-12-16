# SPDX-License-Identifier: GPL-3.0-or-later
"""Placement queries use the same stable IDs in live, native and WASM sessions."""
import json
import subprocess

import pytest
from PySide6.QtGui import QMatrix4x4

from core import lazy_mesh
from core.group import Group
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import (
    _cylinder, _turn, apply, binaries, document, execute_cli, recipe,  # noqa: F401
)
from tests.test_formo_model_grid import GRID, positions


@pytest.mark.parametrize("count", [10, 150, 513, 5000])
def test_origin_boundary_in_complete_and_projected_rows(document, count, tmp_path):
    doc = document
    t = {"ref": "round"}
    assert apply(doc, [_cylinder(768), {"op": "make_component", "target": t},
                       _turn(t, 90), {"op": "define_layer", "name": "柱"},
                       {"op": "activate_layer", "name": "柱"},
                       {"op": "place_instances", "target": t, "origins": positions()[:count]}])["ok"]
    owner, *copies = doc.scene.groups
    middle = count // 2
    g = copies[middle]
    start = positions()[middle]
    end = [start[0], start[1]+1000, start[2]]
    mesh = owner.mesh
    plan = lazy_mesh.plan_of(mesh)
    assert plan is not None
    select = {"op": "find_objects", "as": "at", "filter": {
        "instances_of": {"id": owner.uid}, "origin": start, "layer": "柱", "editable": True}, "limit": 1}
    where = dict(select, filter={"origin": start})
    step = {"op": "translate", "target": {"ref": "at"}, "delta": [0, 1000, 0]}
    rows = [select, step, {"op": "find_objects", "filter": {"origin": start}},
            {"op": "find_objects", "filter": {"origin": {"min": start, "max": end}},
             "as": "moved", "limit": 1}, {"op": "rename", "target": {"ref": "moved"}, "name": "中段"}]
    checkpoint = doc.revision, doc.history.state
    preview = apply(doc, rows, action="preview", access=False)
    assert preview["ok"], preview.get("error")
    assert (doc.revision, doc.history.state) == checkpoint and g.name == owner.name
    result = apply(doc, rows)
    assert result["results"] == preview["results"]
    found, moved, empty, exact, renamed = result["results"]
    assert found["total"] == exact["total"] == 1 and empty["total"] == 0
    assert found["items"][0]["id"] == moved["object"]["id"] == renamed["object"]["id"] == g.uid
    assert exact["items"] == [moved["object"]] and moved["object"]["rotation_z"] == 90
    assert list(moved["object"]["translation"]) == [v / 1000 for v in end]
    assert result["events"][0]["changes"]["updated"] == [g.uid]
    assert g.name == "中段" and g.mesh is mesh and lazy_mesh.plan_of(mesh) is plan
    assert apply(doc, [where], action="query")["error"]["code"] == "not_found"
    assert apply(doc, [], action="undo")["ok"]
    assert apply(doc, [where], action="query")["results"][0] == found
    assert apply(doc, [], action="redo")["ok"]
    path = tmp_path / "柱.fm"
    igz.save_scene(doc.scene, path)
    reopened = Document(path)
    try:
        at = dict(where, filter={"name": "中段", "origin": end})
        assert apply(reopened, [at], action="query")["results"][0]["items"] == [renamed["object"]]
    finally:
        reopened.close()


@pytest.mark.parametrize("extra", [0, 210])
def test_origin_excludes_missing_and_unsupported_placements_without_guessing(document, extra):
    doc = document
    first = Group(name="no transform")
    first.xform = None
    scaled = Group(name="scaled")
    scaled.xform = QMatrix4x4()
    scaled.xform.scale(2.)
    tilted = Group(name="tilted")
    tilted.xform = QMatrix4x4()
    tilted.xform.rotate(12., 0., 0., 1.)
    assembly = Group(name="parent")
    assembly.xform = QMatrix4x4()
    assembly.children.append(Group(name="child"))
    doc.scene.groups.extend([first, scaled, tilted, assembly])
    doc.scene.groups.extend(Group(name=str(i)) for i in range(extra))
    step = {"op": "box", "origin": [0, 0, 0], "size": [200, 300, 400], "name": "primary"}
    base = apply(doc, [step])
    uid, = base["events"][0]["changes"]["created"]
    query = {"op": "find_objects", "as": "only", "filter": {"origin": [0, 0, 0]}, "limit": 1}
    checkpoint = doc.revision, doc.history.state, doc.scene.version
    sole = apply(doc, [query], action="query", access=False)
    assert sole["ok"], sole.get("error")
    assert sole["results"][0]["items"][0]["id"] == uid
    collision = [{"op": "define_layer", "name": "never"}, step, query]
    for action in ("preview", "validate", "apply"):
        err = apply(doc, collision, action=action)
        assert err["error"]["code"] == "ambiguous" and err["error"]["step"] == 2
        assert not err["events"] and not err["results"]
        assert not doc.scene.layer("never")
        assert (doc.revision, doc.history.state, doc.scene.version) == checkpoint
    assert apply(doc, [query], action="query", access=False) == sole


def test_real_wasm_selects_named_middle_object_and_reports_ambiguous_without_origin(tmp_path):
    cli, guest = binaries()
    file = tmp_path / "array.fm"
    create = [{"op": "box", "name": "柱", "as": "root", "size": [200, 300, 2800]},
              {"op": "make_component", "target": {"ref": "root"}},
              {"op": "place_instances", "target": {"ref": "root"}, "grid": GRID}]
    applied = execute_cli([cli, "run", "--output", file], recipe("apply", create))
    key = 1321
    uid = applied["events"][0]["changes"]["created"][1+key]
    point = positions()[key]
    command = [cli, "run", "--open", file, "--plugin", guest, "--command", "formo.example.inspect_named"]
    t = {"ref": "hit"}
    read = [{"op": "find_objects", "filter": {"name": "柱", "origin": point}, "as": "hit"},
            {"op": "measure", "target": t}, {"op": "inspect", "target": t}]
    direct = execute_cli([cli, "run", "--open", file], recipe("query", read))
    got = execute_cli(command, {"action": "query", "arguments": {"name": "柱", "origin_mm": point}})
    assert not got["events"] and got["results"] == direct["results"]
    assert got["results"][1]["id"] == uid and got["results"][2]["topology"]["watertight"]
    failed = subprocess.run(command, input=json.dumps({"action": "query", "arguments": {"name": "柱"}}).encode(),
                            capture_output=True, timeout=30)
    assert failed.returncode == 1 and json.loads(failed.stdout)["error"]["code"] == "ambiguous"


def test_column_example_roundtrips_shared_definitions_and_the_edited_id(tmp_path):
    from pathlib import Path

    cli, _ = binaries()
    fixture = Path(__file__).resolve().parents[1] / "examples" / "model"
    base, updated = tmp_path / "base.fm", tmp_path / "moved.fm"

    def run(*args):
        proc = subprocess.run([cli, "run", *args], capture_output=True, timeout=30)
        assert proc.returncode == 0, proc.stderr.decode(errors="replace")
        return json.loads(proc.stdout)

    original = run(fixture / "column-grid.json", "--output", base)
    uid = original["events"][0]["changes"]["created"][1139]
    old = base.read_bytes()
    answer = run(fixture / "move-column.json", "--open", base, "--output", updated)
    assert base.read_bytes() == old
    assert answer["events"][0]["changes"]["updated"] == [uid]
    before, after, measurement, floor = answer["results"]
    assert before["items"][0]["id"] == after["object"]["id"] == measurement["id"] == uid
    assert before["items"][0]["translation"] == [56., -20., 6.]
    assert after["object"]["translation"] == [56., -19., 6.]
    assert floor["total"] == 500 and len(floor["items"]) == 3
    assert floor["items"][1] == after["object"]
    assert len(json.loads(updated.read_bytes())["scene"]["protos"]) == 1
    fetched = execute_cli([cli, "run", "--open", updated], recipe(
        "query", [{"op": "get", "target": {"id": uid}}]))
    assert fetched["results"][0] == after


def test_many_filters_preserve_mixed_fields_after_edits_and_charge_the_entire_budget(document):
    doc = document
    seed = {"ref": "seed"}
    done = apply(doc, [
        {"op": "box", "as": "seed", "name": "重复", "size": [100, 100, 100]},
        {"op": "make_component", "target": seed}, {"op": "define_layer", "name": "楼板"},
        {"op": "define_material", "name": "橙", "rgb": [211, 172, 87]},
        {"op": "place_instances", "target": seed, "grid": GRID}
    ])
    assert done["ok"], done.get("error")
    uid = done["events"][0]["changes"]["created"][1139]
    at = positions()[1138]
    where = {"op": "find_objects", "filter": {"origin": at, "name": "重复"}, "limit": 1}
    target = {"ref": "at"}
    adjusted = dict(where, filter={"name": "新", "layer": "楼板", "material": "橙", "origin": at})
    batch = [
        dict(where, **{"as": "at"}),
        {"op": "rename", "target": target, "name": "新"},
        {"op": "assign_layer", "target": target, "layer": "楼板"},
        {"op": "paint", "target": target, "material": "橙"},
        where, adjusted, dict(where, filter={"layer": "楼板"}), dict(where, filter={"origin": at}),
        dict(where, filter={"name": "重复"}), dict(where, filter={"layer": "楼板", "name": "重复"}),
        dict(where, filter={"instances_of": target, "editable": True}),
    ]
    result = apply(doc, batch)
    assert result["ok"] and result["events"][0]["changes"]["updated"] == [uid]
    rows = result["results"]
    assert [r["total"] for r in rows[4:]] == [0, 1, 1, 1, 5000, 0, 5001]
    assert rows[5]["items"] == rows[6]["items"] == rows[7]["items"] == [rows[3]["object"]]
    before = doc.revision, doc.history.state
    # Each actual or reused scan must cost 5,001 records against the same 65,536 budget.
    many = apply(doc, [adjusted] * 13, action="query", access=False)
    assert many["ok"] and many["results"] == [rows[5]] * 13
    reply = apply(doc, [{"op": "rename", "target": {"id": uid}, "name": "abort"}, *([where] * 14)])
    assert reply["error"]["code"] == "limit" and reply["error"]["step"] == 14
    assert (doc.revision, doc.history.state) == before
    assert apply(doc, [adjusted], action="query")["results"] == [rows[5]]
    assert apply(doc, [], action="undo")["ok"]
    assert apply(doc, [where], action="query")["results"] == [rows[0]]


def test_long_live_names_stream_even_when_two_searches_cannot_retain_them(document):
    doc = document
    long_name = "长" * 10000
    doc.scene.groups.extend(Group(name=long_name) for _ in range(256))
    search = {"op": "find_objects", "filter": {"name": long_name}, "limit": 1}
    reply = apply(doc, [search, dict(search, offset=255)], action="query", access=False)
    assert reply["ok"], reply.get("error")
    a, b = reply["results"]
    assert a["total"] == b["total"] == 256
    assert a["items"][0]["id"] == doc.scene.groups[0].uid
    assert b["items"][0]["id"] == doc.scene.groups[-1].uid


def test_origin_projection_respects_openings_terrain_and_unrelated_extensions(document):
    doc = document
    entries = [{"opening": {"on": True}}, {"opening": {"made": {"uid": "mine"}}},
               {"formo.terrain": {}}, {"opening": {"made": {"uid": "other"}}},
               {"external": {"on": True}}, {"opening": {"on": False}}, None]
    labels = ["wants", "mine", "terrain", "copy", "custom", "off", "none"]
    for uid, data in zip(labels, entries, strict=True):
        group = Group(uid=uid)
        group.xform = QMatrix4x4()
        group.ext = data
        doc.scene.groups.append(group)
    query = [{"op": "find_objects", "filter": {"origin": [0, 0, 0]}}]
    result = apply(doc, query, action="query", access=False)
    assert [item["id"] for item in result["results"][0]["items"]] == labels[3:]
    doc.scene.groups[-1].ext = ["corrupt"]
    bad = apply(doc, query, action="query", access=False)
    assert bad["error"]["code"] == "document" and not bad["results"]
