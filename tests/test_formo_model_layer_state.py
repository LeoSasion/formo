# SPDX-License-Identifier: GPL-3.0-or-later
"""Layer state, placement authority and the host selection follow one model batch."""
import json
import os
import subprocess

import pytest

from core import layers, lazy_mesh
from formats import igz
from scripts.formo_workbench import Document
from scripts.workbench_model_api import ModelBatch
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_data import guest
from tests.test_formo_model_events import poll, query
from tests.test_formo_model_files import example
from tests.test_formo_model_menu import menu
from tests.test_formo_workbench import request_workbench  # noqa: F401


def state(name="一层", **changes):
    return {"op": "set_layer_state", "name": name, **changes}


def find(editable):
    return {"op": "find_objects", "filter": {"editable": editable}, "limit": 3}


LAYERS = {"op": "layers"}
LOCK = "formo.levels.lock_layers"


def test_effective_layers_on_5001_items_include_pending_edits_without_losing_object_locks(document):
    doc = document
    made = apply(doc, example("column-grid"))
    scene = doc.scene
    groups = scene.groups[:]
    owner, first, last = groups[0], groups[1], groups[-1]
    mesh = owner.mesh
    plan = lazy_mesh.plan_of(mesh)
    assert made["ok"] and plan is not None
    first.locked, last.hidden = True, True
    shown = groups[2]
    scene.selection.update([owner, shown])
    initial = doc.revision
    hide = state("东区", visible=False)
    reveal = state("东区", visible=True)
    q = {"op": "get", "target": {"id": shown.uid}}
    steps = [find(True), hide, find(True), find(False), q, LAYERS, {"op": "list", "limit": 3}]
    before = len(doc.history.undo_stack)
    preview = apply(doc, steps, action="preview", access=False)
    assert preview["ok"] and doc.revision == initial and scene.selection == {owner, shown}
    assert apply(doc, steps, access=False)["error"]["code"] == "permission"
    result = apply(doc, steps)
    assert result["ok"] and result["results"] == preview["results"]
    old, _, allowed, blocked, current, table, page = result["results"]
    assert old["total"] == 4999 and allowed["total"] == 1 and blocked["total"] == 5000
    assert allowed["items"][0]["id"] == owner.uid
    assert not current["object"]["editable"] and not page["items"][2]["editable"]
    assert not any(r["editable"] for r in blocked["items"])
    assert table["active"] == layers.DEFAULT_LAYER and scene.active_layer is None
    assert not table["items"][1]["visible"] and scene.selection == {owner}
    assert all(g.layer == "东区" and g.mesh is mesh for g in groups[1:])
    change = result["events"][0]["changes"]
    assert change["layers_updated"] == ["东区"] and not change["updated"]
    assert change["active_layer"] == {"before": "东区", "after": layers.DEFAULT_LAYER}
    assert len(doc.history.undo_stack) == before + 1
    for protected in (first, last):
        failed = apply(doc, [reveal, {"op": "rename", "target": {"id": protected.uid}, "name": "不允许"}])
        assert failed["error"]["code"] == "locked" and not scene.layer("东区").visible
        assert not failed["events"] and failed["revision"] == result["revision"]
    move = {"op": "assign_layer", "layer": layers.DEFAULT_LAYER, "target": {"id": shown.uid}}
    update = apply(doc, [reveal, find(True), move, hide, find(True), q])
    assert update["ok"] and update["results"][1]["total"] == 4999
    assert update["results"][4]["total"] == 2 and update["results"][5]["object"]["editable"]
    assert "layers_updated" not in update["events"][0]["changes"] and shown.layer is None
    assert apply(doc, [], action="undo")["ok"] and shown.layer == "东区"
    assert apply(doc, [], action="undo")["ok"] and scene.layer("东区").visible
    assert scene.active_layer == "东区"
    assert apply(doc, [], action="redo")["events"][0]["changes"] == change
    assert poll(doc, initial)["results"][0]["items"][0]["changes"] == change
    assert scene.groups == groups and lazy_mesh.plan_of(mesh) is plan
    assert first.locked and last.hidden


@pytest.mark.parametrize("phase", ["commit", "undo", "redo"])
def test_late_failure_restores_flags_membership_selection_and_cursor(document, monkeypatch, phase):
    doc = document
    assert apply(doc, example("layers"))["ok"]
    scene = doc.scene
    original = scene.layer("一层")
    a, b, c = scene.groups
    scene.selection.update((a, b, c))
    steps = [{"op": "define_layer", "name": "新层"}, state("新层", locked=True),
             {"op": "rename", "target": {"id": b.uid}, "name": "改名"},
             state(locked=True, visible=False), {"op": "box", "size": [800, 4000, 3000]}]
    if phase != "commit":
        assert apply(doc, steps)["ok"] and scene.selection == {a, c}
    if phase == "redo":
        assert apply(doc, [], action="undo")["ok"]
    def snapshot():
        return (scene.layers[:], layers.layer_state(scene), scene.version, doc.revision, doc.history.state,
                scene.groups[:], scene.selection.copy(), b.name,
                doc.history.undo_stack[:], doc.history.redo_stack[:])
    before = snapshot()
    def reject():
        assert original.locked == (phase != "undo")
        assert (scene.layer("新层") is not None) == (phase != "undo")
        raise RuntimeError("interrupted")
    with monkeypatch.context() as m:
        m.setattr(doc.history, "_rebind_dimensions", reject)
        failed = apply(doc, steps) if phase == "commit" else apply(doc, [], action=phase)
    assert not failed["ok"] and not failed["events"]
    assert snapshot() == before and scene.layer("一层") is original
    assert not poll(doc, doc.revision)["results"][0]["items"]
    retry = apply(doc, steps) if phase == "commit" else apply(doc, [], action=phase)
    assert retry["ok"]


def test_local_menu_keeps_styles_and_records_explicit_unblock_in_one_entry(document):
    doc = document
    start = apply(doc, example("layers"))
    scene = doc.scene
    layer = scene.layer("一层")
    color = layer.color = (0.15, 0.6, 0.9)
    b = scene.groups[1]
    scene.selection.add(b)
    menu(doc, op="layer_visible", layer=layer.name, visible=False)
    assert b not in scene.selection and not layer.visible and scene.active_layer is None
    menu(doc, op="layer_lock", layer=layer.name, locked=True)
    assert not layer.visible and layer.locked
    assert apply(doc, [{"op": "activate_layer", "name": layer.name}])["error"]["code"] == "layer"
    menu(doc, op="layer_active", layer=layer.name)
    assert layer.visible and not layer.locked and scene.active_layer == layer.name
    assert len(doc.history.undo_stack) == 4 and all(isinstance(c, ModelBatch) for c in doc.history.undo_stack)
    menu(doc, op="undo")
    assert not layer.visible and layer.locked and scene.active_layer is None
    menu(doc, op="redo")
    assert layer.visible and not layer.locked and scene.active_layer == layer.name
    items = poll(doc, start["revision"])["results"][0]["items"]
    assert [e["action"] for e in items] == ["apply", "apply", "apply", "undo", "redo"]
    assert all(e["changes"]["layers_updated"] == [layer.name] for e in items)
    assert items[2]["changes"]["active_layer"] == {"before": "Layer 0", "after": layer.name}
    assert layer.color is color and scene.layer(layer.name) is layer and b.layer == layer.name

def test_lock_reviewed_layers_native_wasm_and_live_round_trip(document, tmp_path):
    cli, _ = binaries()
    base, a, b, c = [tmp_path / (name + ".fm") for name in ("base", "direct", "guest", "live")]
    assert apply(document, example("layers") + [state("待复核", visible=False)])["ok"]
    igz.save_scene(document.scene, base)
    before = base.read_bytes()
    steps = example("lock-layers")
    args = {"names": ["一层", "待复核"]}
    flags = [cli, "run", "--open", base]
    plugin = [*flags, "--plugin", guest(), "--command", LOCK]
    body = {"action": "apply", "arguments": args}
    direct = execute_cli([*flags, "--output", a], recipe("apply", steps))
    via_wasm = execute_cli([*plugin, "--output", b], body)
    live = apply(document, steps)
    assert direct["results"] == via_wasm["results"] == live["results"]
    assert a.read_bytes() == b.read_bytes() and base.read_bytes() == before
    expected = direct["events"][0]["changes"]
    assert expected == via_wasm["events"][0]["changes"] == live["events"][0]["changes"]
    assert expected["layers_updated"] == args["names"] and not expected["updated"]
    igz.save_scene(document.scene, c)
    assert json.loads(a.read_bytes()) == json.loads(c.read_bytes())
    for file in (a, b, c):
        back = Document(file)
        try:
            read = [LAYERS, find(False), find(True)]
            local = execute_cli([cli, "run", "--open", file], recipe("query", read))
            assert json.loads(json.dumps(apply(back, read, action="query")["results"])) == local["results"]
            table, blocked, allowed = local["results"]
            assert table["active"] == layers.DEFAULT_LAYER
            assert not table["items"][2]["visible"] and table["items"][2]["locked"]
            assert blocked["total"] == 2 and allowed["total"] == 1
            assert back.scene.groups[1].mesh is back.scene.groups[2].mesh
        finally:
            back.close()
    output = tmp_path / "invalid.fm"
    for invalid in [["一层", "不存在"], [], ["一层"] * 65]:
        result = subprocess.run([*plugin, "--output", output],
                                input=json.dumps(dict(body, arguments={"names": invalid})).encode(),
                                timeout=20, capture_output=True)
        assert result.returncode and not output.exists() and base.read_bytes() == before


def test_real_desktop_menu_and_agent_lock_the_same_layers(request_workbench):
    cli, _ = binaries()
    web = request_workbench
    desktop = {"X-Formo-Client": "desktop"}
    first = web("/api/session?sync=1", {"kind": "new"}, **desktop)
    route = "/api/session/" + first["session"]
    model = route + "/model"
    control = route + "/workbench-bridge"
    initial = web(model, recipe("apply", example("layers"), first["revision"]), **desktop)
    grant = web(control, {"action": "start", "allow_modeling": True, "can_model": True}, **desktop)
    env = {**os.environ, "FORMO_WORKBENCH_MCP_URL": web.base + "/api/workbench-mcp",
           "FORMO_WORKBENCH_MCP_TOKEN": grant["token"]}
    command = [cli, "mcp", "--allow-modeling", "--workbench", "--plugin", guest()]
    try:
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=env) as proc:
            def call(name, arguments):
                data = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                        "params": {"name": name, "arguments": arguments}}
                proc.stdin.write(json.dumps(data).encode() + b"\n")
                proc.stdin.flush()
                return json.loads(proc.stdout.readline())["result"]["structuredContent"]
            try:
                base = initial["revision"]
                invalid = {"action": "apply", "base": base, "arguments": {"names": ["一层", "不存在"]}}
                error = call(LOCK, invalid)
                assert error["revision"] == base and error["error"]["code"] == "missing_layer"
                assert not error["events"] and not error["results"]
                body = dict(invalid, arguments={"names": ["一层", "待复核"]})
                preview = call(LOCK, dict(body, action="preview"))
                assert preview["ok"] and preview["revision"] == base and not preview["events"]
                done = call(LOCK, body)
                assert done["results"] == preview["results"]
                assert call(LOCK, body)["error"]["code"] == "conflict"
                read = recipe("query", [LAYERS, find(False)])
                after = web(model, read, **desktop)
                assert after == call("formo_model", read) and after["results"][1]["total"] == 2
                undo = call("formo_model", recipe("undo", base=done["revision"]))
                assert undo["ok"] and web(model, read, **desktop)["results"][1]["total"] == 0
                redo = call("formo_model", recipe("redo", base=undo["revision"]))
                assert redo["events"][0]["changes"] == done["events"][0]["changes"]
                changed = web(route + "/command?base=" + redo["revision"],
                              {"op": "layer_lock", "layer": "一层", "locked": False}, **desktop)
                page = call("formo_model", query(base))["results"][0]
                assert [e["action"] for e in page["items"]] == ["apply", "undo", "redo", "apply"]
                assert page["next"] == changed["revision"]
                assert page["items"][-1]["changes"]["layers_updated"] == ["一层"]
                web(control, {"action": "poll", "can_model": False, "allow_modeling": False}, **desktop)
                denied = call(LOCK, dict(body, base=changed["revision"]))
                assert denied["error"]["code"] == "permission"
                assert web(model, read, **desktop)["results"][1]["total"] == 1
            finally:
                proc.stdin.close()
                assert proc.wait(10) == 0
    finally:
        web(control, {"action": "stop"}, **desktop)

@pytest.mark.parametrize("lock", ["object", "owner", "hidden", "layer", "off", "none"])
def test_root_group_editability_matches_real_scene_with_a_staged_layer(document, lock):
    from core.group import Group

    doc = document
    assert apply(doc, example("layers"))["ok"]
    scene = doc.scene
    g = scene.groups[1]
    if lock == "owner":
        g.owner = Group(name="Parent")
        g.owner.locked = True
    g.hidden, g.locked = lock == "hidden", lock == "object"
    layer = scene.layer("一层")
    layer.visible, layer.locked = lock != "off", lock == "layer"
    scene.show_hidden_objects = True
    old = scene.entity_display_state(g)[1]
    get = {"op": "get", "target": {"id": g.uid}}
    check = apply(doc, [get, state(visible=True, locked=False), get, find(True)], action="preview")
    assert check["ok"]
    before, _, released, page = check["results"]
    assert before["object"]["editable"] == old
    free = lock not in ("object", "owner", "hidden")
    assert released["object"]["editable"] == free
    assert (g.uid in {r["id"] for r in page["items"]}) == free
    assert scene.entity_display_state(g)[1] == old
