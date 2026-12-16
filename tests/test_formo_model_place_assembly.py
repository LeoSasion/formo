# SPDX-License-Identifier: GPL-3.0-or-later
"""Creation, ownership and files for assemblies of shared components."""
import json
import subprocess

import pytest

from core.group import iter_placements
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_component_height import resize
from tests.test_formo_model_data import guest
from tests.test_formo_model_height import TAG, fixture
from tests.test_formo_model_hierarchy import check_branch, children, world_measurement
from tests.test_formo_model_linework import EXAMPLES, as_json
from tests.test_formo_model_totals import read

PLAN = json.loads((EXAMPLES / "place-assembly.json").read_bytes())
STEPS = PLAN["steps"]
COLUMN = {"ref": "column"}
BUILDING = {"ref": "building"}


def single(target, alias="block"):
    return {"op": "place_assembly", "as": alias, "name": "西区", "children": [
        {"op": "instance", "target": target},
        {"op": "group", "name": "上层", "origin": [0, 0, 5000],
         "children": [{"op": "place_instances", "target": target, "origins": [[10, 0, 0], [10000, 0, 0]]}]}
    ]}


def verify(doc):
    base, root = doc.scene.groups
    assert not root.is_component() and base.is_component() and base.layer is None
    assert all(node.layer == "主体" for node, _ in iter_placements(root))
    assert all(not p.is_component() for p in root.children)
    assert all(g.mesh is base.mesh and g.is_component() for p in root.children for g in p.children)
    ids = [base.uid] + [n.uid for n, _ in iter_placements(root)]
    assert len(ids) == len(set(ids)) == 7
    steps = [children(root), *[children(root, p.uid) for p in root.children],
             {"op": "measure", "target": {"id": root.uid}}]
    pages = read(doc, steps)
    for parent, page in zip([root, *root.children], pages[:3], strict=True):
        check_branch(root, parent, page)
    assert pages[3]["geometry"] == world_measurement(root)
    assert pages[3]["geometry"]["bounds"] == [[-15, 20, 0], [-9, 21, 8]]
    assert pages[1]["items"][1]["world"]["origin"] == [-15, 20, 0]
    return ids, steps, pages


def test_one_recipe_from_blank_scene_previews_commits_saves_and_replays(document, tmp_path):
    cli, _ = binaries()
    preview = apply(document, STEPS, action="preview", access=False)
    assert preview["ok"] and not preview["events"] and not document.scene.groups
    assert not document.history.undo_stack
    assert as_json(preview["results"]) == execute_cli([cli, "run"], recipe("preview", STEPS))["results"]
    assert apply(document, STEPS, access=False)["error"]["code"] == "permission"
    answer = apply(document, STEPS)
    assert answer["ok"], answer.get("error")
    groups = document.scene.groups[:]
    ids, lookup, pages = verify(document)
    assert answer["events"][0]["changes"]["created"] == ids[:2]
    assert as_json(answer["results"][8:]) == [pages[0], pages[3]]
    assert document.history.undo() and not document.scene.groups and not document.scene.active_layer
    assert document.history.redo() and document.scene.groups == groups
    assert verify(document) == (ids, lookup, pages)
    native, live = tmp_path / "new.fm", tmp_path / "saved.fm"
    igz.save_scene(document.scene, live)
    assert len(json.loads(live.read_bytes())["scene"]["protos"]) == 4
    assert execute_cli([cli, "run", "--open", live], recipe("query", lookup))["results"] == pages
    from_cli = execute_cli([cli, "run", "--output", native], PLAN)
    assert from_cli["results"][9]["geometry"] == pages[3]["geometry"]
    reopened = Document(native)
    try:
        other, _, other_pages = verify(reopened)
        assert other != ids and from_cli["events"][0]["changes"]["created"] == other[:2]
        assert from_cli["results"][8:] == [other_pages[0], other_pages[-1]]
    finally:
        reopened.close()


@pytest.mark.parametrize("shape", ["box", "slab", "12", "768"])
@pytest.mark.parametrize("existing", [False, True])
def test_embedded_placements_follow_the_final_edited_definition(document, tmp_path, shape, existing):
    doc = document
    shape_steps = fixture(shape)
    ref = {"ref": shape_steps[0]["as"]}
    setup = [*shape_steps, {"op": "make_component", "target": ref}]
    if existing:
        first = apply(doc, setup)
        ref = {"id": first["events"][0]["changes"]["created"][0]}
        setup = []
    steps = [*setup, resize(ref, 1, 4750), single(ref), single(ref, "other"),
             {"op": "measure", "target": {"ref": "other"}}]
    outcome = apply(doc, steps)
    assert outcome["ok"], outcome.get("error")
    source, root, other = doc.scene.groups
    nested = [g for p in (root, other) for g, _ in iter_placements(p) if not g.children]
    assert all(g.mesh is source.mesh for g in nested)
    if shape.isdecimal():
        assert all(g.ext == source.ext and g.ext is not source.ext and g.ext[TAG] is not source.ext[TAG]
                   for g in nested)
    measured = as_json(outcome["results"][-1]["geometry"])
    # Use the workbench tree itself as the reference, including hole loops.
    assert measured == world_measurement(other)
    first = {"id": source.uid}
    path = tmp_path / "before.fm"
    igz.save_scene(doc.scene, path)
    cli, _ = binaries()
    query = [{"op": "measure", "target": {"id": other.uid}}]
    assert execute_cli([cli, "run", "--open", path], recipe("query", query))["results"][0]["geometry"] == measured
    fail = apply(doc, [resize(first, 1)])
    assert fail["error"]["code"] == "definition_conflict"
    original = source.mesh
    split = [{"op": "make_unique", "target": first}]
    assert apply(doc, split)["ok"] and source.mesh is not original
    assert all(g.mesh is original for g in nested)
    assert doc.history.undo() and source.mesh is original
    assert doc.history.redo() and source.mesh is not original
    assert apply(doc, [resize(first, 1)])["ok"] and all(g.mesh is original for g in nested)
    assert read(doc, query)[0]["geometry"] == measured
    after, live = tmp_path / "detached.fm", tmp_path / "live.fm"
    private = tmp_path / "private.fm"
    execute_cli([cli, "run", "--open", path, "--output", private], recipe("apply", split))
    execute_cli([cli, "run", "--open", private, "--output", after], recipe("apply", [resize(first, 1)]))
    igz.save_scene(doc.scene, live)
    assert json.loads(after.read_bytes()) == json.loads(live.read_bytes())


def test_wrong_child_definition_or_resource_discards_every_step_and_preserves_redo(document):
    cli, _ = binaries()
    assert apply(document, STEPS)["ok"] and document.history.undo()
    start = document.revision, document.history.state
    branch = STEPS[5]
    leaf = {"op": "instance", "target": COLUMN}
    broken = [
        ([dict(branch, children=[])], "children"),
        ([dict(branch, children=[leaf, {"op": "group", "name": "L", "children": []}])], "children"),
        ([dict(branch, children=[leaf, dict(leaf, name="")])], "name"),
        ([dict(branch, children=[dict(leaf, target=BUILDING)])], "unknown_ref"),
        ([dict(branch, children=[dict(leaf, target={"id": "preview:child:0"})])], "id"),
        ([dict(branch, children=[{"op": "place_instances", "target": COLUMN,
                                  "origins": [[0, 0, 0]], "names": []}])], "names"),
        ([dict(branch, children=[{"op": "place_instances", "target": COLUMN,
                                  "origins": [[0, 0, 0]], "grid": {"counts": [1, 1, 1],
                                                                  "spacing": [0, 0, 0]}}])], "placement"),
        ([{"op": "edit_objects", "targets": [COLUMN], "edit": {"op": "set_locked", "locked": True}},
          branch], "locked"),
        ([branch, resize(COLUMN, 1)], "definition_conflict"),
        ([branch, {"op": "make_unique", "target": COLUMN}], "definition_conflict"),
        ([branch, {"op": "make_component", "target": BUILDING}], "not_primitive"),
        ([branch, {"op": "list_edges", "target": BUILDING}], "placement"),
        ([branch, {"op": "inspect", "target": BUILDING}], "placement"),
        ([branch, {"op": "set_height", "height": 1000, "target": BUILDING}], "not_prism"),
    ]
    for tail, code in broken:
        steps = STEPS[:5] + tail
        fail = subprocess.run([cli, "run"], input=json.dumps(recipe("apply", steps)).encode(),
                              capture_output=True, timeout=20)
        assert fail.returncode == 1
        for result in (apply(document, steps), json.loads(fail.stdout)):
            assert not result["ok"] and not result["events"] and not result["results"]
            assert (result["error"]["code"], result["error"]["step"]) == (code, len(steps) - 1)
        assert (document.revision, document.history.state) == start
        assert not document.scene.groups and document.scene.layer("主体") is None
    assert document.history.redo()
    verify(document)


def test_guest_builds_ordered_levels_from_preexisting_component_by_id(tmp_path):
    cli, _ = binaries()
    source, built = tmp_path / "source.fm", tmp_path / "assembled.fm"
    seed = execute_cli([cli, "run", "--output", source], recipe("apply", STEPS[:2]))
    uid, = seed["events"][0]["changes"]["created"]
    args = {"source_id": uid, "name": "乙座", "origin_mm": [-1000, 0, 0],
            "levels": [{"name": "一", "elevation_mm": 0}, {"name": "二", "elevation_mm": 4000}],
            "grid": {"counts": [3, 2, 1], "spacing": [4000, 5000, 0]}}
    tools = [cli, "run", "--open", source, "--plugin", guest(), "--command", "formo.levels.assembly"]
    dry = execute_cli(tools, {"action": "preview", "arguments": args})
    result = execute_cli([*tools, "--output", built], {"action": "apply", "arguments": args})
    rows = result["results"]
    assert rows[1]["geometry"] == dry["results"][1]["geometry"]
    assert rows[1]["geometry"]["bounds"] == [[-1, 0, 0], [8, 7, 7]]
    assert rows[1]["geometry"]["faces"] == 72
    assert [g["child_count"] for g in rows[2]["items"]] == [6, 6]
    live = Document(built)
    try:
        column, root = live.scene.groups
        assert column.uid == uid and result["events"][0]["changes"]["created"] == [root.uid]
        assert all(g.mesh is column.mesh for parent in root.children for g in parent.children)
        check_branch(root, root, rows[2])
        assert world_measurement(root) == rows[1]["geometry"]
    finally:
        live.close()
    reversed_schedule = dict(args, levels=args["levels"][::-1])
    fail = subprocess.run(tools, input=json.dumps({"action": "preview", "arguments": reversed_schedule}).encode(),
                          capture_output=True, timeout=20)
    assert fail.returncode == 1 and json.loads(fail.stdout)["error"]["code"] == "levels"


@pytest.mark.parametrize("names", [None, ["A"] * 127 + ["B"]])
@pytest.mark.parametrize("existing", [False, True])
def test_large_local_grid_uses_final_mesh_and_exact_per_child_placement(document, names, existing):
    shape = fixture("768")
    ref = {"ref": shape[0]["as"]}
    seed = [*shape, {"op": "make_component", "target": ref},
            {"op": "rotate", "target": ref, "axis": "y", "degrees": 90},
            {"op": "mirror", "target": ref, "axis": "z"}]
    if existing:
        ref = {"id": apply(document, seed)["events"][0]["changes"]["created"][0]}
        seed = []
    series = {"op": "place_instances", "target": ref, "names": names,
              "grid": {"origin": [2000, 1000, 0], "counts": [8, 8, 2], "spacing": [5000, -4000, 7000]}}
    step = {"op": "place_assembly", "as": "building", "name": "L",
            "children": [{"op": "group", "name": "Grid", "children": [series]}]}
    result = apply(document, [*seed, resize(ref, 1, 4100), step, {"op": "measure", "target": BUILDING}])
    assert result["ok"], result.get("error")
    owner, root = document.scene.groups
    floor, = root.children
    assert len(floor.children) == len({g.uid for g in floor.children}) == 128
    assert [g.name for g in floor.children] == (names or [owner.name] * 128)
    assert all(node.mesh is owner.mesh and node.ext == owner.ext and node.ext is not owner.ext
               for node in floor.children)
    assert all(node.xform.data()[:12] == owner.xform.data()[:12] for node in floor.children)
    pages = read(document, [children(root, floor.uid, offset=i, limit=64) for i in (0, 64)])
    for page in pages:
        check_branch(root, floor, page)
    assert pages[1]["items"][-1]["local"]["origin"] == [37, -27, 7]
    assert apply(document, [], action="undo")["ok"]
    assert apply(document, [], action="redo")["ok"]
    assert document.scene.groups == [owner, root] and floor.children[-1].mesh is owner.mesh


def test_recursive_schema_agrees_with_guest_and_rejects_unrecognized_nested_fields(document):
    cli, _ = binaries()
    tools = execute_cli([cli, "schema", "--plugin", guest()], None)["tools"]
    schemas = {tool["name"]: tool["inputSchema"] for tool in tools}
    definitions = schemas["formo_model"]["$defs"]
    spec = schemas["formo.levels.assembly"]
    assert definitions["PlacementGrid"] == spec["$defs"]["PlacementGrid"]
    assert spec["properties"]["arguments"]["properties"]["grid"]["$ref"] == "#/$defs/PlacementGrid"
    kinds = {s["properties"]["op"]["const"]: s for s in definitions["AssemblyPart"]["oneOf"]}
    assert set(kinds) == {"group", "instance", "place_instances"}
    assert all(x["additionalProperties"] is False for x in kinds.values())
    assert kinds["group"]["properties"]["children"]["items"]["$ref"] == "#/$defs/AssemblyPart"
    branch = single(COLUMN)
    branch["children"][0]["as"] = "not_top_level"
    denied = apply(document, [*STEPS[:2], branch])
    assert denied["error"]["code"] == "invalid_request" and not document.scene.groups


@pytest.mark.parametrize("mode", ["private", "peer", "private-peer", "new"])
def test_new_assembly_tracks_final_owner_after_rekey(document, tmp_path, mode):
    doc = document
    steps = [*STEPS[:2], {"op": "instance", "target": COLUMN, "origin": [5000, 0, 0]}]
    made = apply(doc, steps)
    a, b = [{"id": uid} for uid in made["events"][0]["changes"]["created"]]
    source = tmp_path / "seed.fm"
    igz.save_scene(doc.scene, source)
    top, peer = doc.scene.groups
    old = top.mesh
    target = {"private": a, "peer": b, "private-peer": b, "new": {"ref": "extra"}}[mode]
    split = {"op": "make_unique", "target": b if mode == "private-peer" else a}
    recipe_steps = [split]
    if mode == "new":
        recipe_steps.extend([{"op": "instance", "target": a, "origin": [0, 0, 0], "as": "extra"},
                             {"op": "make_unique", "target": target}])
    recipe_steps.append(single(target))
    result = apply(doc, recipe_steps)
    assert result["ok"], result.get("error")
    chosen = {"private": top, "peer": peer, "private-peer": peer, "new": doc.scene.groups[-2]}[mode]
    root = doc.scene.groups[-1]
    assert top.mesh is not peer.mesh
    assert all(g.mesh is chosen.mesh for g, _ in iter_placements(root) if not g.children)
    assert apply(doc, [], action="undo")["ok"] and top.mesh is peer.mesh is old
    assert apply(doc, [], action="redo")["ok"] and doc.scene.groups[-1] is root
    live, native = tmp_path / "live.fm", tmp_path / "native.fm"
    igz.save_scene(doc.scene, live)
    cli, _ = binaries()
    execute_cli([cli, "run", "--open", source, "--output", native], recipe("apply", recipe_steps))

    def identities(path):
        data = json.loads(path.read_bytes())
        # These parallel commands allocate new IDs in separate documents.
        # Compare every property after renaming new IDs by document order.
        def label(node, path):
            if node["uid"] not in (top.uid, peer.uid):
                node["uid"] = path
            for i, nested in enumerate(node.get("children", [])):
                label(nested, path + "." + str(i))
        for i, group in enumerate(data["scene"]["groups"]):
            label(group, str(i))
        return data
    assert identities(live) == identities(native)
