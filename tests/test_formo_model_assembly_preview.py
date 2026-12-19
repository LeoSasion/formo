# SPDX-License-Identifier: GPL-3.0-or-later
"""One image of the current placement tree, with the same camera as the leaf list."""
import json
import subprocess

import pytest
from PySide6.QtGui import QVector3D

from formats import igz
from tests.test_formo_model_api import apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_assembly_totals import collect
from tests.test_formo_model_height import fixture
from tests.test_formo_model_hierarchy import FILE, tower  # noqa: F401
from tests.test_formo_model_linework import EXAMPLES, as_json
from tests.test_formo_model_members import ROOT, SECOND, TIP
from tests.test_formo_model_place_assembly import single
from tests.test_formo_model_preview import decoded
from tests.test_formo_model_totals import read
from tests.test_formo_wasm_plugins import modules


PLAN = json.loads((EXAMPLES / "preview-assembly.json").read_bytes())
TOOL = "formo.inspect.preview"


def render(target, view="iso", size=128):
    return {"op": "render_assembly", "target": target, "view": view, "size": size}


def compare(doc, target, keys, view):
    image, = read(doc, [render(target, view)])
    expected, = read(doc, [{"op": "render_selection", "targets": keys, "view": view, "size": 128}])
    assert image["ids"] == [target["path"][-1] if "path" in target else target["id"]]
    assert decoded(image, view, 128) == decoded(expected, view, 128)
    return image


@pytest.mark.parametrize("view", ["quad", "front", "back", "left", "right", "iso", "top"])
def test_nested_mirrors_hidden_parts_and_each_floor_have_the_same_camera(tower, view):
    root, = tower.scene.groups
    keys = [{"root_id": root.uid, "path": [level.uid, child.uid]}
            for level in root.children for child in level.children]
    compare(tower, ROOT, keys, view)
    compare(tower, SECOND, keys[3:], view)
    compare(tower, TIP, [TIP], view)
    moved = [{"op": "rotate", "target": ROOT, "axis": "y", "degrees": 90},
             {"op": "mirror", "target": ROOT, "axis": "z", "at": 300}]
    dry = apply(tower, [*moved, render(SECOND, view)], action="preview", access=False)
    assert dry["ok"] and not dry["events"]
    assert apply(tower, moved)["ok"]
    assert compare(tower, SECOND, keys[3:], view) == as_json(dry["results"][-1])


def test_cli_png_and_read_only_inspector_match_the_complete_workbench_tree(tower, tmp_path):
    assert PLAN["steps"][-1] == render(ROOT, size=512)
    cli, _, inspector = modules()
    before = FILE.read_bytes()
    expected = read(tower, PLAN["steps"])
    assert expected[0]["placements"] == 6
    raw = decoded(expected[-1], "iso", 512)
    dest = tmp_path / "整栋.png"
    base = [cli, "run", "--open", FILE]
    direct = execute_cli([*base, "--output", dest], PLAN)
    assert direct["results"] == expected and dest.read_bytes() == raw
    tool = [*base, "--plugin", inspector, "--command", TOOL]
    payload = {"action": "query", "arguments": {"assembly": ROOT, "view": "iso", "size": 512}}
    photo = tmp_path / "楼层.png"
    assert execute_cli([*tool, "--output", photo], payload)["results"] == expected[-1:]
    assert photo.read_bytes() == raw
    args = {"assembly": SECOND}
    floor = execute_cli(tool, {"action": "query", "arguments": args})
    assert floor["results"] == read(tower, [render(SECOND, "quad", 256)])
    for invalid in [{}, dict(args, targets=[TIP]), dict(args, extra=True)]:
        failed = subprocess.run(tool, input=json.dumps({"action": "query", "arguments": invalid}).encode(),
                                capture_output=True, timeout=20)
        assert failed.returncode and json.loads(failed.stdout)["error"]["code"] == "plugin_arguments"
    assert FILE.read_bytes() == before


@pytest.mark.parametrize("shape", ["box", "slab", "12", "768"])
def test_projection_can_follow_a_staged_turn_then_a_source_split_and_exact_undo(document, tmp_path, shape):
    initial = fixture(shape)
    source = {"ref": initial[0]["as"]}
    target = {"ref": "block"}
    prefix = [*initial, {"op": "make_component", "target": source}, single(source)]
    steps = [*prefix, {"op": "rotate", "target": target, "axis": "x", "degrees": 90},
             collect(target), render(target)]
    dry = apply(document, steps, action="preview", access=False)
    assert dry["ok"] and not document.scene.groups
    created = apply(document, steps)
    assert created["ok"] and len(created["events"]) == 1
    base, root = document.scene.groups
    frame = as_json(created["results"][-1])
    assert frame["png_base64"] == dry["results"][-1]["png_base64"]
    assert base.mesh is root.children[0].mesh
    target = {"id": root.uid}
    assert read(document, [render(target)]) == [frame]
    split = apply(document, [{"op": "make_unique", "target": {"id": base.uid}}, render(target)])
    assert split["ok"] and as_json(split["results"][-1]) == frame
    assert base.mesh is not root.children[0].mesh
    assert document.history.undo() and base.mesh is root.children[0].mesh
    assert document.history.undo() and not document.scene.groups
    assert document.history.redo() and read(document, [render(target)]) == [frame]
    assert document.history.redo() and base.mesh is not root.children[0].mesh
    assert read(document, [render(target)]) == [frame]
    path = tmp_path / "new.fm"
    igz.save_scene(document.scene, path)
    cli, _, _ = modules()
    assert execute_cli([cli, "run", "--open", path], recipe("query", [render(target)]))["results"] == [frame]
    compare(document, {"id": base.uid}, [{"id": base.uid}], "top")


def test_container_own_mesh_precedes_its_children_in_the_preview(document):
    assert apply(document, [*fixture("box"), {"op": "box", "size": [500, 800, 1200],
                                               "origin": [4000, 5000, 0]}])["ok"]
    root, side = document.scene.groups
    keys = [{"id": root.uid}, {"id": side.uid}]
    explicit = {"op": "render_selection", "targets": keys, "size": 128, "view": "iso"}
    before = read(document, [explicit])[0]
    root.adopt([side])
    document.scene.groups[:] = [root]
    summary, image = read(document, [collect(keys[0]), render(keys[0])])
    assert summary["placements"] == 2 and image["ids"] == [root.uid]
    assert image["png_base64"] == before["png_base64"]


@pytest.mark.parametrize("kind", ["small", "second", "missing", "loose", "tilted"])
def test_invalid_assembly_never_publishes_a_partial_image_or_edit(tower, kind):
    root, = tower.scene.groups
    leaf = root.children[-1].children[-1]
    target = ROOT
    if kind == "loose":
        leaf.mesh.add_edge(QVector3D(10, 10, 10), QVector3D(10, 11, 10))
    if kind == "tilted":
        leaf.xform.rotate(27, 1, 0, 0)
    if kind == "missing":
        target = {"root_id": root.uid, "path": [leaf.uid]}
    steps = [{"op": "rename", "target": ROOT, "name": "pending"}]
    if kind == "second":
        steps.append(render(TIP))
    steps.append(render(target, size=127 if kind == "small" else 128))
    state = root.name, tower.revision, tower.history.state
    failed = apply(tower, steps)
    assert not failed["ok"] and not failed["results"] and not failed["events"]
    assert failed["error"]["step"] == len(steps) - 1
    if kind in ("small", "second"):
        assert failed["error"]["code"] == "limit"
    if kind == "loose":
        assert failed["error"]["code"] == "faces_required" and failed["error"]["item"] == 0
    assert (root.name, tower.revision, tower.history.state) == state


def test_summary_then_preview_must_use_the_requested_address_and_latest_pose(tower):
    original, = read(tower, [render(ROOT)])
    floor, = read(tower, [render(SECOND)])
    matched = read(tower, [collect(ROOT), render(ROOT)])
    assert matched[-1] == original
    assert read(tower, [collect(ROOT), render(SECOND)])[-1] == floor
    assert read(tower, [collect(SECOND), render(SECOND)])[-1] == floor
    turn = {"op": "rotate", "target": ROOT, "axis": "x", "degrees": 90}
    changed = apply(tower, [collect(ROOT), turn, render(ROOT)], action="preview", access=False)
    after = apply(tower, [turn, render(ROOT)], action="preview", access=False)
    assert changed["ok"] and after["ok"] and not changed["events"]
    assert changed["results"][-1] == after["results"][-1]
    assert changed["results"][-1]["png_base64"] != original["png_base64"]
    assert read(tower, [render(ROOT)])[0] == original


def test_identical_adjacent_queries_still_pay_both_geometry_budgets(tower):
    # A single leaf consumes one analysis. The preview must still account
    # for its own projection even if a summary has just read the same leaf.
    steps = [{"op": "inspect", "target": TIP}] * 63 + [collect(TIP), render(TIP)]
    failed = apply(tower, steps, action="query", access=False)
    assert not failed["ok"] and not failed["results"]
    assert (failed["error"]["code"], failed["error"]["step"]) == ("limit", 64)
    assert read(tower, steps[1:])[-1] == read(tower, [render(TIP)])[0]
