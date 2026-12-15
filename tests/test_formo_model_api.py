# SPDX-License-Identifier: GPL-3.0-or-later
"""The same Rust transaction through live groups, HTTP, MCP, CLI and a WASM guest."""
import json
import os
from pathlib import Path
import subprocess

import pytest

from core import _native, layers
from core.orient import is_closed, signed_volume
from formats import igz
from scripts.formo_workbench import Document
from scripts import workbench_model_api as model
from tests.test_formo_workbench import request_workbench  # noqa: F401


WALL = [
    {"op": "rectangle", "as": "wall", "name": "Wall", "size": [4000, 200]},
    {"op": "extrude", "target": {"ref": "wall"}, "height": 3000},
    {"op": "measure", "target": {"ref": "wall"}},
]
GUEST = {"length_mm": 4000, "thickness_mm": 200, "height_mm": 3000}
COLOR = [{"op": "define_material", "name": "砖红", "rgb": [188, 73, 52]},
         {"op": "paint", "target": {"ref": "wall"}, "material": "砖红"}]


def recipe(action, steps=(), base=None):
    body = {"version": 1, "action": action, "unit": "mm", "steps": list(steps)}
    if base is not None:
        body["base"] = base
    return body


def apply(doc, steps, *, action="apply", access=True, owner=None):
    reply = model.execute(doc, recipe(action, steps, doc.revision), allow_edit=access, owner=owner)
    assert reply["revision"] == doc.revision
    return reply


@pytest.fixture
def document():
    doc = Document()
    try:
        yield doc
    finally:
        doc.close()


def test_live_model_history_survives_reload_and_preserves_face_paint(document, tmp_path):
    doc = document
    scene = doc.scene
    scene.layers.append(layers.Layer("南侧"))
    scene.active_layer = "南侧"
    assert apply(doc, WALL + COLOR, action="validate", access=False)["results"] == []
    dry = apply(doc, WALL + COLOR, action="preview", access=False)
    assert dry["ok"] and not dry["events"] and not scene.groups
    assert not doc.history.undo_stack and not scene.materials and doc.api_generation == 0
    assert apply(doc, WALL + COLOR, access=False)["error"]["code"] == "permission"
    result = apply(doc, WALL + COLOR)
    assert result["ok"] and len(result["events"]) == 1
    group, = scene.groups
    uid = result["events"][0]["changes"]["created"][0]
    assert group.uid == uid and group.layer == "南侧" and group.material["mat"] == "砖红"
    assert is_closed(group.mesh) and signed_volume(group.mesh) == pytest.approx(2.4)
    assert len(doc.history.undo_stack) == 1
    original = group.mesh
    assert apply(doc, [], action="undo")["ok"]
    assert not scene.groups and not scene.materials and len(doc.history.redo_stack) == 1
    assert apply(doc, [], action="redo")["ok"]
    assert scene.groups[0] is group and group.mesh is original
    group.mesh.faces[0].attrs["color"] = [0.2, 0.3, 0.4]
    target = {"id": uid}
    edit = [{"op": "translate", "target": target, "delta": [500, 0, -250]},
            {"op": "rename", "target": target, "name": "南墙"},
            {"op": "paint", "target": target, "material": "砖红"},
            {"op": "measure", "target": target}]
    changed = apply(doc, edit)
    assert changed["events"][0]["changes"]["updated"] == [uid]
    assert list(changed["results"][-1]["geometry"]["bounds"][0]) == [0.5, 0, -0.25]
    assert group.name == "南墙" and group.mesh is original
    assert group.mesh.faces[0].attrs["color"] == [0.2, 0.3, 0.4]
    assert doc.history.undo()
    assert group.name == "Wall" and group.xform.isIdentity()
    assert doc.history.redo()
    dest = tmp_path / "model.fm"
    igz.save_scene(scene, dest)
    other = Document(dest)
    try:
        assert other.scene.document_id != scene.document_id
        assert other.scene.groups[0].layer == "南侧"
        result = apply(other, [{"op": "get", "target": target}, edit[-1]], action="query")
        assert result["results"][0]["object"]["name"] == "南墙"
        assert result["results"][0]["object"]["material"] == "砖红"
        assert result["results"][1] == changed["results"][-1]
        assert model.execute(other, recipe("apply", edit, doc.revision),
                             allow_edit=True)["error"]["code"] == "conflict"
    finally:
        other.close()


def test_live_model_rolls_back_errors_including_after_projection(document, monkeypatch):
    doc = document
    group_id = apply(doc, WALL)["events"][0]["changes"]["created"][0]
    first, = doc.scene.groups
    doc.scene.select([first])
    assert apply(doc, WALL)["ok"]
    assert apply(doc, [], action="undo")["ok"]
    state = doc.revision, doc.history.state, doc.scene.version
    stacks = doc.history.undo_stack[:], doc.history.redo_stack[:]
    edit = [{"op": "rename", "target": {"id": group_id}, "name": "临时"}] + WALL + COLOR
    bad = edit + [{"op": "get", "target": {"ref": "absent"}}]
    failure = apply(doc, bad)
    assert failure["error"]["step"] == len(bad) - 1
    assert not failure["results"] and not failure["events"]
    assert state == (doc.revision, doc.history.state, doc.scene.version)

    # An actual late failure in the host handoff after all writes and
    # history bookkeeping. This tests rollback, not API override support.
    with monkeypatch.context() as patch:
        original = doc.history._rebind_dimensions

        def fail_after_apply():
            original()
            assert len(doc.scene.groups) == 2 and "砖红" in doc.scene.materials
            raise ValueError("late history failure")

        patch.setattr(doc.history, "_rebind_dimensions", fail_after_apply)
        assert apply(doc, edit)["error"]["code"] == "commit"
    assert state == (doc.revision, doc.history.state, doc.scene.version)
    assert stacks == (doc.history.undo_stack, doc.history.redo_stack)
    assert doc.scene.groups == [first] and first.name == "Wall" and not doc.scene.materials
    assert doc.scene.selection == {first}
    assert apply(doc, [], action="redo")["ok"]


def test_live_permissions_and_interleaved_history(document):
    doc = document
    uid = apply(doc, WALL, owner="a")["events"][0]["changes"]["created"][0]
    group, = doc.scene.groups
    group.locked = True
    assert apply(doc, [{"op": "rename", "name": "bad", "target": {"id": uid}}])["error"]["code"] == "locked"
    group.locked = False
    assert apply(doc, [], action="undo", owner="b")["error"]["code"] == "history"
    doc.command({"op": "layer_add", "name": "Inside"})
    assert apply(doc, [], action="undo", owner="a")["error"]["code"] == "history"
    assert doc.scene.layer("Inside") is not None
    assert doc.history.undo()
    doc.scene.begin_group_edit(group)
    try:
        assert apply(doc, WALL)["error"]["code"] == "edit_context"
    finally:
        doc.scene.end_group_edit()


def test_http_and_mcp_share_revision_and_scoped_transactions(request_workbench):
    request = request_workbench
    desktop = {"X-Formo-Client": "desktop"}
    doc = request("/api/session?sync=1", {"kind": "new"}, **desktop)
    route = "/api/session/" + doc["session"]
    endpoint = route + "/model"
    control = route + "/workbench-bridge"
    bridge = request(control, {"action": "start"}, **desktop)
    assert request(route + "/model-schema", **desktop) == _native.require().model_schema()

    def agent(body):
        return request("/api/workbench-mcp", {"tool": "formo_model", "arguments": body},
                       Authorization="Bearer " + bridge["token"])

    revision = doc["revision"]
    assert request(endpoint, recipe("query"), **desktop)["revision"] == revision
    assert agent(recipe("apply", WALL, revision))["error"]["code"] == "permission"
    assert agent(recipe("preview", WALL))["results"] == request(endpoint, recipe("preview", WALL), **desktop)["results"]
    settings = {"action": "poll", "allow_modeling": True, "can_model": True}
    request(control, settings, **desktop)
    result = agent(recipe("apply", WALL, revision))
    assert result["ok"]
    current = result["revision"]
    assert agent(recipe("apply", WALL, revision))["error"]["code"] == "conflict"
    changed = request(control, {**settings, "revision": revision}, **desktop)
    assert changed["refresh"] == current
    state = request(route + "?sync=1", **desktop)
    assert state["revision"] == current and state["can_undo"]
    uid = result["events"][0]["changes"]["created"][0]
    assert any(obj["id"] == uid for obj in state["objects"])
    observed = request(endpoint, recipe("query", [{"op": "measure", "target": {"id": uid}}]), **desktop)
    assert observed["results"][0] == result["results"][2]
    assert not request(control, {**settings, "revision": current}, **desktop)["refresh"]
    undo = agent(recipe("undo", base=current))
    assert undo["events"][0]["changes"]["removed"] == [uid]
    redo = agent(recipe("redo", base=undo["revision"]))
    assert redo["events"][0]["changes"]["created"] == [uid]
    from_workbench = request(endpoint, recipe("apply", WALL, redo["revision"]), **desktop)
    assert agent(recipe("undo", base=from_workbench["revision"]))["error"]["code"] == "history"
    request(control, {**settings, "allow_modeling": False}, **desktop)
    assert agent(recipe("apply", WALL, from_workbench["revision"]))["error"]["code"] == "permission"


def binaries():
    cli, guest = os.environ.get("FORMO_CLI"), os.environ.get("FORMO_WALL_WASM")
    if not cli or not guest:
        pytest.skip("Build the native CLI and WASM example and set FORMO_CLI and FORMO_WALL_WASM")
    assert Path(cli).is_file() and Path(guest).is_file()
    return cli, guest


def execute_cli(cmd, body, **options):
    reply = subprocess.run(cmd, input=json.dumps(body).encode(), capture_output=True, timeout=30, **options)
    assert reply.returncode == 0, reply.stderr.decode(errors="replace")
    return json.loads(reply.stdout)


def comparable(reply):
    # IDs are deliberately fresh across independent documents. All occurrences
    # within one response must resolve to one real object.
    assert reply["ok"] and len(reply["events"]) == 1
    uid, = reply["events"][0]["changes"]["created"]
    assert [r["object"]["id"] if "object" in r else r["id"] for r in reply["results"]] == [uid] * 3
    return json.loads(json.dumps(reply["results"]).replace(uid, "<stable>"))


def test_cli_guest_mcp_and_live_geometry_match(document, tmp_path):
    cli, wall = binaries()
    direct = execute_cli([cli, "run"], recipe("apply", WALL))
    dest = tmp_path / "native.fm"
    args = [cli, "run", "--plugin", wall, "--command", "formo.example.wall", "--output", str(dest)]
    guest = execute_cli(args, {"action": "apply", "arguments": GUEST})
    blocked = subprocess.run(args, input=b'{"action":"apply","arguments":{}}',
                             capture_output=True, timeout=20)
    assert blocked.returncode == 1
    assert json.loads(blocked.stdout)["error"]["code"] == "plugin_arguments"
    original = dest.read_bytes()
    blocked = subprocess.run(args, input=json.dumps({"action": "apply", "arguments": GUEST}).encode(),
                             capture_output=True, timeout=20)
    assert blocked.returncode != 0 and dest.read_bytes() == original
    live = apply(document, WALL)
    assert comparable(direct) == comparable(guest) == comparable(live)
    reopened = Document(dest)
    try:
        uid = guest["events"][0]["changes"]["created"][0]
        observed = apply(reopened, [{"op": "measure", "target": {"id": uid}}], action="query")
        assert json.loads(json.dumps(observed["results"])) == [guest["results"][2]]
        assert signed_volume(reopened.scene.groups[0].mesh) == signed_volume(document.scene.groups[0].mesh)
    finally:
        reopened.close()

    for grants in ([], ["--allow-modeling"]):
        with subprocess.Popen([cli, "mcp", "--plugin", wall, *grants],
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
            def call(name, arguments):
                msg = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                       "params": {"name": name, "arguments": arguments}}
                proc.stdin.write((json.dumps(msg) + "\n").encode())
                proc.stdin.flush()
                return json.loads(proc.stdout.readline())["result"]["structuredContent"]

            try:
                info = call("formo_model", recipe("query"))
                req = {"action": "apply", "base": info["revision"], "arguments": GUEST}
                result = call("formo.example.wall", req)
                if not grants:
                    assert result["error"]["code"] == "permission"
                    assert call("formo_model", recipe("query")) == info
                    continue
                assert comparable(result) == comparable(direct)
                assert call("formo.example.wall", req)["error"]["code"] == "conflict"
                undo = call("formo_model", recipe("undo", base=result["revision"]))
                failed = call("formo_model", recipe("apply", WALL + [
                    {"op": "rename", "name": "bad", "target": {"ref": "x"}}], undo["revision"]))
                assert failed["error"]["code"] == "unknown_ref"
                redo = call("formo_model", recipe("redo", base=undo["revision"]))
                assert redo["events"][0]["changes"] == result["events"][0]["changes"]
            finally:
                proc.stdin.close()
                assert proc.wait(10) == 0


def test_live_cli_plugin_and_legacy_stdio_transport_share_one_model(request_workbench):
    cli, wall = binaries()
    request = request_workbench
    desktop = {"X-Formo-Client": "desktop"}
    state = request("/api/session?sync=1", {"kind": "new"}, **desktop)
    route = "/api/session/" + state["session"]
    control = route + "/workbench-bridge"
    bridge = request(control, {"action": "start", "allow_modeling": True, "can_model": True}, **desktop)
    env = {**os.environ, "FORMO_WORKBENCH_MCP_URL": request.base + "/api/workbench-mcp",
           "FORMO_WORKBENCH_MCP_TOKEN": bridge["token"]}
    result = execute_cli([cli, "run", "--workbench", "--plugin", wall, "--command", "formo.example.wall"],
                         {"action": "apply", "base": state["revision"], "arguments": GUEST}, env=env)
    uid = result["events"][0]["changes"]["created"][0]
    assert result["revision"] == request(route + "?sync=1", **desktop)["revision"]
    query = recipe("query", [{"op": "measure", "target": {"id": uid}}])
    messages = [{"jsonrpc": "2.0", "id": i, "method": "tools/call",
                 "params": {"name": "formo_model", "arguments": body}}
                for i, body in enumerate((query, recipe("undo", base=result["revision"])))]
    output = subprocess.run(bridge["command"], env=env,
                            input="".join(json.dumps(m) + "\n" for m in messages).encode(),
                            timeout=30, capture_output=True, check=True)
    measure, undo = [json.loads(line)["result"]["structuredContent"] for line in output.stdout.splitlines()]
    assert measure["results"] == [result["results"][2]]
    assert undo["events"][0]["changes"]["removed"] == [uid]
    assert not request(route + "?sync=1", **desktop)["objects"]
    request(control, {"action": "stop"}, **desktop)
