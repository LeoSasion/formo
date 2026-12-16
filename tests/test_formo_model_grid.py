# SPDX-License-Identifier: GPL-3.0-or-later
"""One ordered set of placements across native FM, live workbench and a real Rust guest."""
import json
from pathlib import Path
import subprocess

import pytest

from core import lazy_mesh
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import (
    _cylinder, _turn, apply, binaries, document, execute_cli, recipe,  # noqa: F401
)


GRID = {"origin": [4000, 0, 0], "counts": [25, 20, 10], "spacing": [4000, -4000, 3000]}


def positions():
    return [[4000*(i % 25+1), -4000*(i//25 % 20), 3000*(i//500)] for i in range(5000)]


def test_ordered_grid_keeps_the_definition_and_every_editable_id(document, tmp_path):
    doc = document
    source = {"ref": "round"}
    assert apply(doc, [_cylinder(768), {"op": "make_component", "target": source},
                       _turn(source, 90)])["ok"]
    root, = doc.scene.groups
    mesh = root.mesh
    plan = lazy_mesh.plan_of(mesh)
    assert plan is not None
    t = {"id": root.uid}
    step = {"op": "place_instances", "target": t, "grid": GRID, "first_as": "start", "last_as": "end"}
    steps = [{"op": "define_layer", "name": "柱"}, {"op": "activate_layer", "name": "柱"}, step,
             {"op": "define_material", "name": "Clay", "rgb": [112, 57, 43]},
             {"op": "paint", "target": {"ref": "end"}, "material": "Clay"},
             {"op": "measure", "target": {"ref": "start"}},
             {"op": "measure", "target": {"ref": "end"}},
             {"op": "find_objects", "filter": {"instances_of": {"ref": "start"}}, "limit": 1, "offset": 5000}]
    preview = apply(doc, steps, action="preview", access=False)
    assert preview["ok"], preview.get("error")
    assert preview["results"][2]["last_id"] == "preview:4999"
    assert apply(doc, steps, action="validate", access=False)["ok"]
    assert apply(doc, steps, access=False)["error"]["code"] == "permission"
    assert doc.scene.groups == [root] and doc.scene.layer("柱") is None
    before = doc.history.state
    r = apply(doc, steps)
    assert r["ok"], r.get("error")
    created = r["events"][0]["changes"]["created"]
    result = r["results"]
    assert result[2] == {"kind": "placements", "count": 5000, "start": 0, "first_id": created[0],
                         "last_id": created[-1], "prototype_id": root.uid}
    assert result[5]["id"] == created[0] and result[6]["id"] == created[-1]
    assert result[7]["total"] == 5001 and result[7]["items"][0]["id"] == created[-1]
    groups = doc.scene.groups[1:]
    assert len(set(created)) == len(groups) == 5000
    for i, (g, origin) in enumerate(zip(groups, positions(), strict=True)):
        assert g.uid == created[i] and g.mesh is mesh and g.is_component() and g.layer == "柱"
        assert tuple(g.xform.data()[12:15]) == tuple(v / 1000 for v in origin)
        assert g.ext == root.ext and g.ext["formo.cylinder.v1"] is not root.ext["formo.cylinder.v1"]
    assert not root.layer and groups[-1].material["mat"] == "Clay" and not groups[0].material
    assert lazy_mesh.plan_of(mesh) is plan
    assert apply(doc, [], action="undo")["events"][0]["changes"]["removed"] == created
    assert doc.history.state == before and doc.scene.groups == [root] and doc.scene.layer("柱") is None
    assert apply(doc, [], action="redo")["events"][0]["changes"]["created"] == created
    assert doc.scene.groups[1:] == groups and lazy_mesh.plan_of(mesh) is plan
    f = tmp_path / "columns.fm"
    igz.save_scene(doc.scene, f)
    other = Document(f)
    try:
        saved = other.scene.groups
        assert [g.uid for g in saved] == [root.uid, *created]
        assert len({g.mesh for g in saved}) == 1
        assert saved[-1].material["mat"] == "Clay" and saved[-1].layer == "柱"
        measure = apply(other, [{"op": "measure", "target": {"id": created[-1]}}], action="query")
        assert measure["results"][0] == result[6]
    finally:
        other.close()


def test_live_explicit_positions_and_grid_agree_and_bad_last_row_is_atomic(document, monkeypatch):
    doc = document
    ready = apply(doc, [{"op": "box", "name": "Source", "size": [1000, 200, 3000]}])
    uid, = ready["events"][0]["changes"]["created"]
    a, = doc.scene.groups
    original = (a.mesh, a.component, a.xform, doc.history.state, doc.revision)
    t = {"id": uid}
    step = {"op": "place_instances", "target": t}
    prefix = [{"op": "make_component", "target": t}, {"op": "define_layer", "name": "new"}]
    origins = positions()
    bad = [*origins[:-1], [0, 0, 1e16]]
    for action in ("preview", "validate", "apply"):
        result = apply(doc, [*prefix, dict(step, origins=bad)], action=action)
        assert not result["ok"] and not result["events"] and not result["results"]
        err = result["error"]
        assert (err["step"], err["item"], err["code"]) == (2, 4999, "range")
    a.locked = True
    assert apply(doc, [*prefix, dict(step, origins=origins)])["error"]["code"] == "locked"
    a.locked = False
    assert original == (a.mesh, a.component, a.xform, doc.history.state, doc.revision)
    assert doc.scene.layer("new") is None and doc.scene.groups == [a]

    def crash():
        assert len(doc.scene.groups) == 5001
        raise RuntimeError("test history failure")

    with monkeypatch.context() as m:
        m.setattr(doc.history, "_rebind_dimensions", crash)
        assert apply(doc, [*prefix, dict(step, grid=GRID)])["error"]["code"] == "commit"
    assert original == (a.mesh, a.component, a.xform, doc.history.state, doc.revision)
    assert doc.scene.layer("new") is None and doc.scene.groups == [a]
    after = [{"op": "list", "offset": 4960}, {"op": "measure", "target": {"ref": "last"}}]
    for pattern in ({"origins": origins}, {"grid": GRID}):
        out = apply(doc, [*prefix, dict(step, **pattern, last_as="last"), *after], action="preview")
        assert out["ok"], out.get("error")
        if "origins" in pattern:
            reference = out["results"]
        else:
            assert out["results"] == reference


def test_wasm_compact_lists_and_large_grid_boundaries(tmp_path):
    cli, guest = binaries()
    original, saved = tmp_path / "base.fm", tmp_path / "grid.fm"
    data = execute_cli([cli, "run", "--output", original], recipe("apply", [_cylinder(768)]))
    before = original.read_bytes()
    uid, = data["events"][0]["changes"]["created"]
    cmd = [cli, "run", "--open", original, "--plugin", guest, "--command", "formo.example.place_instances"]
    body = {"source_id": uid, "promote": True, "grid_mm": GRID}
    result = execute_cli([*cmd, "--output", saved], {"action": "apply", "arguments": body})
    ids = result["events"][0]["changes"]["created"]
    assert result["events"][0]["changes"]["updated"] == [uid]
    assert len(ids) == 5000 and result["results"][1]["last_id"] == ids[-1]
    scene = json.loads(saved.read_bytes())["scene"]
    assert [g["uid"] for g in scene["groups"]] == [uid, *ids] and len(scene["protos"]) == 1
    assert len(scene["protos"][0]["faces"]) == 770
    assert scene["groups"][-1]["xform"][12:15] == [100, -76, 27]
    many = positions()
    explicit = {"source_id": uid, "promote": True, "compact": True, "origins_mm": many[:512]}
    compact = execute_cli(cmd, {"action": "apply", "arguments": explicit})
    assert compact["results"][1]["count"] == 512
    for args, code in [
            (dict(body, independent=True), "placement"),
            (dict(body, origins_mm=many[:1]), "placement"),
            (dict(body, grid_mm=dict(GRID, counts=[8193, 1, 1])), "limit"),
            (dict(explicit, origins_mm=many[:513]), "limit"),
            # ABI v2 rejects the declared array bound before spending guest fuel.
            (dict(explicit, origins_mm=many), "limit")]:
        rejected = subprocess.run(cmd, input=json.dumps({"action": "apply", "arguments": args}).encode(),
                                  capture_output=True, timeout=15)
        reply = json.loads(rejected.stdout)
        assert rejected.returncode == 1 and reply["error"]["code"] == code
        assert not reply.get("events") and not reply.get("results")
    assert original.read_bytes() == before


def test_grid_example_and_plugin_advertise_the_same_input_shape(tmp_path):
    cli, guest = binaries()
    tools = execute_cli([cli, "schema", "--plugin", guest], None)["tools"]
    schemas = {tool["name"]: tool["inputSchema"] for tool in tools}
    plugin = schemas["formo.example.place_instances"]
    args = plugin["properties"]["arguments"]["properties"]
    assert {"$ref": "#/$defs/PlacementGrid"} in args["grid_mm"]["anyOf"]
    assert plugin["$defs"]["PlacementGrid"] == schemas["formo_model"]["$defs"]["PlacementGrid"]
    assert args["origins_mm"]["maxItems"] == 512

    sample = Path(__file__).parents[1] / "examples/model/column-grid.json"
    out = tmp_path / "东区.fm"
    reply = execute_cli([cli, "run", "--output", out], json.loads(sample.read_bytes()))
    ids = reply["events"][0]["changes"]["created"]
    assert len(ids) == 5001 and reply["results"][4]["start"] == 1
    assert [r["id"] for r in reply["results"][5:7]] == [ids[1], ids[-1]]
    page = reply["results"][7]
    assert page["total"] == 5001 and page["items"][0]["translation"] == [100, -76, 27]
    assert page["items"][0]["layer"] == "东区"
    read = recipe("query", [{"op": "find_objects", "filter": {"instances_of": {"id": ids[0]}},
                             "offset": 5000, "limit": 1}])
    reopened = execute_cli([cli, "run", "--open", out], read)
    assert reopened["results"] == [page]
    assert len(json.loads(out.read_bytes())["scene"]["protos"]) == 1


@pytest.mark.parametrize("count", [127, 128, 5000])
def test_ordered_placements_keep_private_metadata_and_undo_records(document, count):
    doc = document
    assert apply(doc, [_cylinder(), _turn({"ref": "round"}, -90)])["ok"]
    root, = doc.scene.groups
    definition = root.mesh
    plan = lazy_mesh.plan_of(definition)
    before = doc.history.state
    target = {"id": root.uid}
    origins = positions()[:count]
    result = apply(doc, [
        {"op": "make_component", "target": target},
        {"op": "define_layer", "name": "新柱"}, {"op": "activate_layer", "name": "新柱"},
        {"op": "place_instances", "target": target, "origins": origins, "last_as": "last"},
        {"op": "rename", "target": target, "name": "原件"},
        {"op": "get", "target": {"ref": "last"}},
    ])
    assert result["ok"], result.get("error")
    changes = result["events"][0]["changes"]
    ids = list(changes["created"])
    assert len(ids) == count and changes["updated"] == [root.uid]
    assert result["results"][-1]["object"]["rotation_z"] == 270
    assert root.is_component() and root.name == "原件" and root.layer is None
    assert lazy_mesh.plan_of(definition) is plan and plan is not None
    copies = doc.scene.groups[1:]
    for uid, group, point in zip(ids, copies, origins, strict=True):
        assert group.uid == uid and group.is_component() and group.mesh is definition
        assert (group.name, group.layer, group.material) == ("圆柱", "新柱", None)
        assert group.xform.data()[:12] == root.xform.data()[:12]
        assert list(group.xform.data()[12:15]) == [v / 1000 for v in point]
        assert group.ext == root.ext and group.ext is not root.ext
    assert len({id(g.ext["formo.cylinder.v1"]) for g in doc.scene.groups}) == count + 1
    # A caller may retain and mutate the public result. The history owns its own records.
    changes["created"].clear()
    assert apply(doc, [], action="undo")["events"][0]["changes"]["removed"] == ids
    assert doc.history.state == before and doc.scene.groups == [root]
    assert not root.is_component() and root.name == "圆柱" and doc.scene.layer("新柱") is None
    assert apply(doc, [], action="redo")["events"][0]["changes"]["created"] == ids
    assert doc.scene.groups[1:] == copies and lazy_mesh.plan_of(definition) is plan
