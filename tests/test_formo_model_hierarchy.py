# SPDX-License-Identifier: GPL-3.0-or-later
"""Saved component paths, shared meshes and directed world coordinates."""
import json
import subprocess

import pytest
from PySide6.QtGui import QMatrix4x4

from core.group import Group, iter_placements
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_linework import EXAMPLES, as_json
from tests.test_formo_model_totals import read
from tests.test_formo_wasm_plugins import modules

FILE = EXAMPLES / "assembly.fm"
PLAN = json.loads((EXAMPLES / "inspect-assembly.json").read_bytes())
TOOL = "formo.inspect.children"


def children(root, *path, **settings):
    return {"op": "list_children", "target": {"id": root.uid}, "path": list(path), **settings}


def pose(matrix):
    a = matrix.data()
    return {"frame": [[a[row + 4 * col] for col in range(3)] for row in range(3)], "origin": list(a[12:15])}


def check_branch(root, parent, page):
    assert page["kind"] == "children" and page["root_id"] == root.uid and page["parent_id"] == parent.uid
    assert page["total"] == len(parent.children)
    worlds = dict(iter_placements(root))
    start = page["offset"]
    for item, child in zip(page["items"], parent.children[start:start + len(page["items"])], strict=True):
        assert item["id"] == child.uid and item["name"] == child.name
        assert item["local"] == pose(child.xform) and item["world"] == pose(worlds[child])
        assert item["component"] == child.is_component() and item["child_count"] == len(child.children)
        assert item["material"] == (child.material or {}).get("mat") and item["layer"] == child.layer
        assert (item["hidden"], item["locked"]) == (child.hidden, child.locked)


@pytest.fixture
def tower():
    doc = Document(FILE)
    try:
        yield doc
    finally:
        doc.close()


def test_children_agree_with_workbench_world_placements_native_and_guest(tower):
    doc = tower
    root, = doc.scene.groups
    a, b = root.children
    assert a.mesh is b.mesh
    assert len({g.mesh for floor in root.children for g in floor.children}) == 1
    rows = read(doc, PLAN["steps"])
    assert [s["total"] for s in rows] == [1, 2, 3, 3]
    assert [len(s["items"]) for s in rows] == [1, 2, 3, 1]
    check_branch(root, root, rows[1])
    check_branch(root, b, rows[2])
    check_branch(root, a, rows[3])
    assert rows[2]["items"][2]["world"]["origin"] == [11, 15, 6.5]
    assert rows[3]["items"][0]["hidden"] and rows[2]["items"][0]["locked"]
    cli, _, inspector = modules()
    direct = [cli, "run", "--open", FILE]
    assert execute_cli(direct, PLAN)["results"] == rows
    plugin = [*direct, "--plugin", inspector, "--command", TOOL]
    result = execute_cli(plugin, {"action": "query", "arguments": {"id": root.uid, "path": [b.uid]}})
    assert result["ok"] and not result["events"] and result["results"] == rows[2:3]
    empty = [children(root, a.uid, a.children[2].uid), children(root, a.uid, offset=100)]
    end = read(doc, empty)
    assert end == execute_cli(direct, recipe("query", empty))["results"]
    assert [p["total"] for p in end] == [0, 3] and not any(p["items"] for p in end)


def test_saved_subtree_stays_identical_through_rename_flags_and_history(tower, tmp_path):
    doc = tower
    root, = doc.scene.groups
    old = read(doc, PLAN["steps"])
    before = doc.revision
    target = {"id": root.uid}
    rename = {"op": "rename", "target": target, "name": "乙座"}
    hide = {"op": "edit_objects", "targets": [target], "edit": {"op": "set_hidden", "hidden": True}}
    steps = [rename, hide, children(root), children(root, root.children[-1].uid)]
    assert apply(doc, steps, action="preview", access=False)["ok"] and doc.revision == before
    result = apply(doc, steps)
    assert result["ok"] and result["events"][0]["changes"]["updated"] == [root.uid]
    assert as_json(result["results"][2:]) == old[1:3]
    assert doc.history.undo() and read(doc, PLAN["steps"]) == old
    assert doc.history.redo() and root.hidden and root.name == "乙座"
    native, live = tmp_path / "native.fm", tmp_path / "workbench.fm"
    igz.save_scene(doc.scene, live)
    cli, _, _ = modules()
    answer = execute_cli([cli, "run", "--open", FILE, "--output", native], recipe("apply", steps))
    assert answer["results"] == as_json(result["results"])
    loaded = json.loads(native.read_bytes())
    assert loaded == json.loads(live.read_bytes())
    original = json.loads(FILE.read_bytes())
    assert loaded["scene"]["groups"][0]["children"] == original["scene"]["groups"][0]["children"]
    assert loaded["scene"]["protos"] == original["scene"]["protos"]
    other = Document(native)
    try:
        assert read(other, steps[2:]) == old[1:3]
        assert len({c.mesh for g in other.scene.groups[0].children for c in g.children}) == 1
    finally:
        other.close()


def test_path_permissions_fail_before_publication_and_preserve_redo(tower):
    doc = tower
    root, = doc.scene.groups
    first, second = root.children
    target = {"id": root.uid}
    rename = {"op": "rename", "target": target, "name": "Pending"}
    assert apply(doc, [rename])["ok"] and doc.history.undo()
    before = doc.revision, doc.history.state
    cli, _, _ = modules()
    for step, code in [
        (children(root, first.uid, second.children[0].uid), "not_found"),
        (children(root, first.children[0].uid), "not_found"),
        (children(root, ""), "id"), (children(root, "preview:1"), "id"),
        (children(root, *([first.uid] * 33)), "limit"),
        (children(root, limit=101), "limit"), (children(root, limit=0), "limit"),
        ({"op": "rename", "target": {"id": first.uid}, "name": "Invisible"}, "not_found"),
        ({"op": "rotate", "target": target, "axis": "x", "degrees": 2**31}, "rotation"),
        ({"op": "make_component", "target": target}, "not_primitive"),
        ({"op": "translate", "target": target, "delta": [1e11, 0, 0]}, "precision"),
        ({"op": "list_edges", "target": target}, "placement"),
    ]:
        steps = [rename, step]
        rejected = subprocess.run([cli, "run", "--open", FILE], input=json.dumps(recipe("preview", steps)).encode(),
                                  capture_output=True, timeout=20)
        assert rejected.returncode == 1
        for result in (apply(doc, steps), json.loads(rejected.stdout)):
            assert not result["ok"] and not result["events"] and not result["results"]
            assert (result["error"]["code"], result["error"]["step"]) == (code, 1)
        assert (doc.revision, doc.history.state) == before and root.name == "甲座"
    assert doc.history.redo() and root.name == "Pending"


def test_path_budget_ambiguous_ids_and_non_axis_frames(tower):
    doc = tower
    root = doc.scene.groups[0]
    first, second = root.children
    step = children(root, first.uid)
    saved = second.uid
    second.uid = first.uid
    assert apply(doc, [step], action="query")["error"]["code"] == "ambiguous"
    second.uid = saved
    assert apply(doc, [children(root, limit=100)] * 11, action="query")["error"]["code"] == "limit"
    first.children[1].xform.rotate(23, 0, 0, 1)
    assert apply(doc, [step], action="query")["error"]["code"] == "placement"
    # Unrequested siblings need no geometry or matrix conversion.
    assert len(read(doc, [children(root, first.uid, limit=1)])[0]["items"]) == 1


def test_new_leaf_alias_and_classic_group_query(document):
    batch = [{"op": "box", "as": "leaf", "size": [1, 1, 1]},
             {"op": "list_children", "target": {"ref": "leaf"}}]
    result = apply(document, batch)
    assert result["ok"] and result["results"][1]["total"] == 0
    root = Group(name="顶层")
    child = Group(name="老式组")
    root.adopt([child])
    document.scene.groups.append(root)
    row, = read(document, [children(root)])[0]["items"]
    assert not row["component"] and row["local"] == row["world"] == pose(QMatrix4x4())

MOVE = json.loads((EXAMPLES / "move-assembly.json").read_bytes())


def world_measurement(root):
    from core.group import placement_points

    groups = [node for node, _ in iter_placements(root)]
    points = placement_points(root).astype("float32")
    return {"vertices": sum(len(g.mesh.vertices) for g in groups),
            "edges": sum(len(g.mesh.edges) for g in groups),
            "faces": sum(len(g.mesh.faces) for g in groups),
            "bounds": [points.min(axis=0).tolist(), points.max(axis=0).tolist()]}


def test_whole_tower_keeps_all_children_and_composes_after_every_step(tower, tmp_path):
    root, = tower.scene.groups
    target = {"id": root.uid}
    floor = root.children[-1]
    baseline = world_measurement(root)
    matrix = root.xform
    local = [(g, g.mesh, g.xform, g.material, g.layer, g.hidden, g.locked)
             for g, _ in iter_placements(root) if g is not root]
    shift, turn, mirror = QMatrix4x4(), QMatrix4x4(), QMatrix4x4()
    shift.translate(2, -3, 1)
    turn.rotate(90, 1, 0, 0)
    mirror.translate(0, 2, 0)
    mirror.scale(1, -1, 1)
    transform = mirror * turn * shift * matrix
    steps = MOVE["steps"]
    state = tower.revision, tower.history.state
    assert apply(tower, steps, action="validate", access=False)["ok"]
    preview = apply(tower, steps, action="preview", access=False)
    assert preview["ok"] and not preview["events"]
    assert apply(tower, steps, access=False)["error"]["code"] == "permission"
    assert root.xform is matrix and (tower.revision, tower.history.state) == state
    answer = apply(tower, steps)
    assert answer["ok"] and answer["results"] == preview["results"]
    assert len(answer["events"]) == 1 and answer["events"][0]["changes"]["updated"] == [root.uid]
    rows = as_json(answer["results"])
    assert rows[0]["items"][0]["child_count"] == 2
    assert rows[1]["geometry"] == baseline
    assert rows[3]["items"][2]["world"]["origin"] == [13, 12, 7.5]
    assert root.xform == transform
    assert rows[6]["geometry"] == world_measurement(root)
    assert rows[7]["items"][2]["world"]["origin"] == [13, 9.5, 12]
    check_branch(root, floor, rows[7])
    assert rows[8]["total"] == 1 and rows[8]["items"][0] == rows[5]["object"]
    for g, mesh, pose0, paint, layer, hidden, locked in local:
        assert g.mesh is mesh and g.xform is pose0 and g.material is paint
        assert (g.layer, g.hidden, g.locked) == (layer, hidden, locked)
    cli, _, _ = modules()
    native, live = tmp_path / "native.fm", tmp_path / "live.fm"
    assert execute_cli([cli, "run", "--open", FILE, "--output", native], MOVE)["results"] == rows
    igz.save_scene(tower.scene, live)
    assert json.loads(native.read_bytes()) == json.loads(live.read_bytes())
    original = json.loads(FILE.read_bytes())
    saved = json.loads(native.read_bytes())
    assert saved["scene"]["groups"][0]["children"] == original["scene"]["groups"][0]["children"]
    assert saved["scene"]["protos"] == original["scene"]["protos"]
    verify = [{"op": "measure", "target": target}, children(root, floor.uid)]
    assert execute_cli([cli, "run", "--open", native], recipe("query", verify))["results"] == rows[6:8]
    assert tower.history.undo() and root.xform is matrix
    assert read(tower, verify)[0]["geometry"] == baseline
    assert tower.history.redo() and read(tower, verify) == rows[6:8]


@pytest.mark.parametrize("extra", [0, 240])
def test_bulk_moves_whole_tower_and_uses_staged_bounds_and_layer_state(tower, extra):
    from tests.test_formo_model_origins import bbox
    doc = tower
    root = doc.scene.groups[0]
    doc.scene.groups.extend(Group(name="Unrelated") for _ in range(extra))
    # This corner belongs to a rotated nested column.
    area = bbox([11000, 15000, 6500], name=root.name)
    hit = {"op": "find_objects", "filter": area}
    edit = {"op": "edit_objects", "targets": {"filter": area, "expected": 1},
            "edit": {"op": "translate", "delta": [50000, 0, 0]}}
    shifted = {"op": "find_objects", "filter": bbox([61000, 15000, 6500], name=root.name)}
    from_role = {"op": "find_objects", "filter": {"name": root.name, "origin": [11000, 7000, 0]}}
    original = root.xform
    assert read(doc, [from_role])[0]["total"] == 0
    result = apply(doc, [hit, edit, hit, shifted])
    assert result["ok"], result.get("error")
    assert [result["results"][i]["total"] for i in (0, 2, 3)] == [1, 0, 1]
    assert list(result["results"][3]["items"][0]["translation"]) == [61, 7, 0]
    assert doc.history.undo() and root.xform is original
    blocked = {"op": "edit_objects", "targets": [{"id": root.uid}], "edit": {"op": "set_locked", "locked": True}}
    before = doc.revision, doc.history.state
    assert apply(doc, [blocked, edit])["error"]["code"] == "locked"
    assert not root.locked and (doc.revision, doc.history.state) == before
    assert doc.history.redo() and read(doc, [shifted])[0]["total"] == 1


@pytest.mark.parametrize("issue", ["angled", "managed", "photo", "opening", "empty", "depth", "owner"])
def test_assembly_faults_abort_all_root_and_resource_changes(tower, issue):
    doc = tower
    root = doc.scene.groups[0]
    leaf = root.children[-1].children[-1]
    if issue == "angled":
        leaf.xform.rotate(12, 0, 0, 1)
    elif issue == "managed":
        leaf.ifc = {"class": "IfcWindow"}
    elif issue == "photo":
        leaf.images = [object()]
    elif issue == "opening":
        leaf.ext = {"opening": {"on": True}}
    elif issue == "empty":
        from core.mesh import Mesh
        leaf.mesh = Mesh()
    elif issue == "depth":
        for _ in range(33):
            leaf.adopt([Group()])
            leaf = leaf.children[0]
    elif issue == "owner":
        leaf.owner = root
    reference = root.xform
    before = (doc.revision, doc.history.state)
    steps = [{"op": "define_layer", "name": "Pending"},
             {"op": "translate", "target": {"id": root.uid}, "delta": [100, 100, 100]}]
    for action in ("apply", "preview", "validate"):
        answer = apply(doc, steps, action=action)
        assert not answer["ok"] and not answer["events"] and not answer["results"]
        code = {"angled": "placement", "depth": "limit"}.get(issue, "geometry")
        assert (answer["error"]["code"], answer["error"]["step"]) == (code, 1)
        assert (doc.revision, doc.history.state) == before
        assert doc.scene.layer("Pending") is None and root.xform is reference

def test_parent_with_local_geometry_and_children_is_measured_once_per_placement(tower, tmp_path):
    root = tower.scene.groups[0]
    root.mesh = root.children[-1].children[0].mesh
    root.component = True
    source = tmp_path / "paired.fm"
    igz.save_scene(tower.scene, source)
    target = {"id": root.uid}
    checks = [{"op": "measure", "target": target}, children(root, root.children[0].uid)]
    before = read(tower, checks)
    assert before[0]["geometry"] == world_measurement(root)
    assert before[0]["geometry"]["vertices"] == 7 * 8
    assert apply(tower, [{"op": "instance", "target": target, "origin": [1, 2, 3]}])["error"]["code"] == "not_component"
    for op in ("inspect", "list_edges"):
        assert apply(tower, [{"op": op, "target": target}], action="query")["error"]["code"] == "placement"
    edits = [{"op": "rotate_z", "target": target, "degrees": 180, "pivot": [1000, 2500]}, *checks]
    result = apply(tower, edits)
    assert result["ok"] and as_json(result["results"][1]["geometry"]) == world_measurement(root)
    cli, _, _ = modules()
    dest = tmp_path / "turned.fm"
    expected = execute_cli([cli, "run", "--open", source, "--output", dest], recipe("apply", edits))
    assert expected["results"] == as_json(result["results"])
    assert len(json.loads(dest.read_bytes())["scene"]["protos"]) == 2
    assert tower.history.undo() and read(tower, checks) == before


def test_assembly_measurement_budget_does_not_publish_or_touch_redo(tower):
    root = tower.scene.groups[0]
    child = root.children[0].children[0]
    root.adopt([Group(name=f"child-{i}", mesh=child.mesh) for i in range(255)])
    target = {"id": root.uid}
    measure = {"op": "measure", "target": target}
    # Exactly 65536 visited placements are legal, across a 256-step recipe.
    assert len(read(tower, [measure] * 256)) == 256
    original = root.xform
    change = {"op": "translate", "target": target, "delta": [1000, 0, 0]}
    root.children.append(Group(name="additional", mesh=child.mesh))
    assert apply(tower, [change])["ok"] and tower.history.undo()
    before = tower.revision, tower.history.state
    failed = apply(tower, [change, *([measure] * 255)])
    assert failed["error"]["code"] == "limit" and failed["error"]["step"] == 255
    assert not failed["results"] and not failed["events"]
    assert root.xform is original and (tower.revision, tower.history.state) == before
    assert tower.history.redo() and root.xform is not original
