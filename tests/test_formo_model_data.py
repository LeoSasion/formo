# SPDX-License-Identifier: GPL-3.0-or-later
"""Shared, versioned public plugin records travel with real FORMO scenes and history."""
import json
import os
from pathlib import Path
import subprocess
from urllib.parse import urlsplit

import pytest

from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import WALL, apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_events import poll
from tests.test_formo_workbench import request_workbench  # noqa: F401

PLUGIN = "formo.levels"
KEY = "formo.plugin.v1/" + PLUGIN
GET = {"op": "get_document_data", "plugin": PLUGIN}
READ = {"action": "query", "arguments": {}}
SEED = [{"op": "box", "size": [6000, 4000, 250], "as": "slab"},
        {"op": "make_component", "target": {"ref": "slab"}}]


def put(value, plugin=PLUGIN):
    return {"op": "set_document_data", "plugin": plugin, "value": value}


def schedule(uid):
    return {"source_id": uid, "anchor_mm": [1000, 2000],
            "levels": [{"name": "二层", "elevation_mm": 3000}, {"name": "三层", "elevation_mm": 6100}]}


def guest():
    path = os.environ.get("FORMO_LEVELS_WASM")
    if not path:
        pytest.skip("Set FORMO_LEVELS_WASM to the compiled levels example")
    assert Path(path).is_file()
    return path


def test_public_records_never_shadow_legacy_fields_and_histories_own_their_values(document, tmp_path):
    doc = document
    scene = doc.scene
    existing = {"levels": [{"name": "Existing", "z": -0.995}]}
    scene.plugin_data[PLUGIN] = existing
    payload = {"楼板": ["A", None, False, -21.125, 9007199254740991], "_njb": 2,
               "edges": [[1, 2]], "protos": [{"a": False}]}
    original = json.loads(json.dumps(payload))
    start = doc.revision
    steps = [GET, put("draft"), GET, put(payload), GET, *WALL, put(3, "sample.two")]
    for action in ["preview", "validate"]:
        view = apply(doc, steps, action=action, access=False)
        assert view["ok"] and not view["events"]
        assert doc.revision == start and scene.plugin_data == {PLUGIN: existing}
    assert apply(doc, steps, access=False)["error"]["code"] == "permission"
    version = scene.version
    made = apply(doc, steps)
    assert made["ok"] and scene.version == version + 1 and len(doc.history.undo_stack) == 1
    assert [made["results"][i]["value"] for i in (0, 2, 4)] == [None, "draft", original]
    change = made["events"][0]["changes"]
    assert change["document_data"] == [PLUGIN, "sample.two"] and len(change["created"]) == 1
    payload["楼板"].clear()
    made["results"][4]["value"]["楼板"].append(1)
    assert scene.plugin_data[KEY] == original and scene.plugin_data[PLUGIN] is existing
    scene.plugin_data[KEY]["楼板"].clear()
    assert apply(doc, [], action="undo")["ok"] and not scene.groups
    assert scene.plugin_data == {PLUGIN: existing}
    assert apply(doc, [], action="redo")["events"][0]["changes"] == change
    assert scene.plugin_data[KEY] == original
    items = poll(doc, start)["results"][0]["items"]
    assert len(items) == 3 and all(e["changes"]["document_data"] == [PLUGIN, "sample.two"] for e in items)
    assert "楼板" not in json.dumps(items, ensure_ascii=False)
    path = tmp_path / "设计.fm"
    igz.save_scene(scene, path)
    reopened = Document(path)
    try:
        assert reopened.scene.plugin_data == scene.plugin_data
        assert apply(reopened, [GET], action="query", access=False)["results"][0]["value"] == original
        assert poll(reopened, doc.revision)["error"]["code"] == "resync_required"
    finally:
        reopened.close()


def test_desktop_wasm_levels_edit_the_existing_live_document(request_workbench):
    binary = os.environ.get("FORMO_WORKBENCH_TESTS")
    if not binary:
        pytest.skip("Set FORMO_WORKBENCH_TESTS to the compiled desktop test executable")
    web = request_workbench
    desktop = {"X-Formo-Client": "desktop"}
    state = web("/api/session?sync=1", {"kind": "new"}, **desktop)
    route = "/api/session/" + state["session"] + "/model"
    env = {**os.environ, "FORMO_WASM_PLUGINS": guest(), "FORMO_WASM_ALLOW_MODELING": "1",
           "FORMO_TEST_SESSION": state["session"], "FORMO_TEST_REVISION": state["revision"],
           "FORMO_TEST_LOOPBACK_PORT": str(urlsplit(web.base).port)}
    result = subprocess.run([binary, "--ignored", "--exact",
                             "app::python_console::plugins::live_tests::live_desktop_levels"],
                            env=env, capture_output=True, timeout=55)
    assert result.returncode == 0 and b"1 passed" in result.stdout, "Desktop level round trip failed"
    stored, groups = web(route, recipe("query", [GET, {"op": "list"}]), **desktop)["results"]
    first, second, third = groups["items"]
    assert stored["value"] == schedule(first["id"])
    assert [second["name"], third["name"]] == ["二层", "三层"]
    assert [g["prototype_id"] for g in groups["items"]] == [first["id"]] * 3
    assert third["translation"] == pytest.approx([1, 2, 6.1])


@pytest.mark.parametrize("phase", ["commit", "undo", "redo"])
def test_failed_publication_restores_real_record_identities_and_history(document, monkeypatch, phase):
    doc = document
    scene = doc.scene
    assert apply(doc, [put({"value": "before"})])["ok"]
    changes = [put({"value": "after"}), put([2], "extra"), *WALL]
    if phase != "commit":
        assert apply(doc, changes)["ok"]
    if phase == "redo":
        assert apply(doc, [], action="undo")["ok"]
    data = scene.plugin_data.copy()
    stacks = doc.history.undo_stack[:], doc.history.redo_stack[:]
    checkpoint = doc.revision, doc.history.state, scene.version, scene.groups[:]
    observed = []

    def reject():
        observed.append(scene.plugin_data[KEY]["value"])
        raise RuntimeError("abort after record publication")

    with monkeypatch.context() as m:
        m.setattr(doc.history, "_rebind_dimensions", reject)
        failure = apply(doc, changes) if phase == "commit" else apply(doc, [], action=phase)
        assert failure["error"]["code"] == ("commit" if phase == "commit" else "document")
        assert not failure["events"] and not failure["results"]
    assert observed == ["before" if phase == "undo" else "after"]
    assert (doc.revision, doc.history.state, scene.version, scene.groups) == checkpoint
    assert scene.plugin_data == data and all(scene.plugin_data[k] is v for k, v in data.items())
    assert (doc.history.undo_stack, doc.history.redo_stack) == stacks
    assert not poll(doc, doc.revision)["results"][0]["items"]
    result = apply(doc, changes) if phase == "commit" else apply(doc, [], action=phase)
    assert result["ok"] and scene.plugin_data[KEY]["value"] == observed[0]


def test_unsupported_payload_never_overwrites_damaged_or_unrelated_records(document):
    doc = document
    old = doc.scene.plugin_data
    old["legacy"] = {"k": "unchanged"}
    old[KEY] = float("nan")
    start = doc.revision
    assert apply(doc, [GET], action="query")["error"]["code"] == "document"
    assert apply(doc, WALL + [put("repaired")])["error"]["code"] == "document"
    assert doc.revision == start and not doc.scene.groups and not doc.history.undo_stack
    old[KEY] = "x" * 65536
    assert apply(doc, [put(123)])["error"]["code"] == "limit"
    assert old[KEY] == "x" * 65536 and old["legacy"] == {"k": "unchanged"}
    assert apply(doc, [put(True, "other")])["ok"]
    assert old["formo.plugin.v1/other"] is True


def test_large_mesh_uses_the_same_document_data_key_and_json_types(document, tmp_path):
    doc = document
    value = {"numbers": [0.125, 0, -1, False, True, None],
             "groups": [{"_njb": 5, "faces": ["not geometry"]}]}
    # Deliberately cross the large JSON reader's threshold using unrelated legacy metadata.
    doc.scene.plugin_data["legacy"] = "T" * (2 << 20)
    built = apply(doc, SEED + [put(value), {"op": "place_instances", "target": {"ref": "slab"},
                             "grid": {"origin": [7000, 0, 0], "counts": [256, 1, 1],
                                      "spacing": [7000, 0, 0]}}])
    assert built["ok"]
    assert len(doc.scene.groups) == 257
    saved = tmp_path / "large.fm"
    igz.save_scene(doc.scene, saved)
    reopened = Document(saved)
    try:
        result = apply(reopened, [GET], action="query", access=False)
        got = result["results"][0]["value"]
        assert got == value and list(map(type, got["numbers"])) == list(map(type, value["numbers"]))
        assert reopened.scene.plugin_data["legacy"] == doc.scene.plugin_data["legacy"]
        assert len(reopened.scene.groups) == 257
    finally:
        reopened.close()


def test_command_line_guest_preserves_file_history_boundary_and_matches_direct_preview(tmp_path):
    cli, _ = binaries()
    wasm = guest()
    base, saved = tmp_path / "base.fm", tmp_path / "schedule.fm"
    made = execute_cli([cli, "run", "--output", base], recipe("apply", SEED))
    uid, = made["events"][0]["changes"]["created"]
    source = base.read_bytes()
    data = schedule(uid)
    flags = ["--open", base, "--plugin", wasm, "--command", "formo.levels.place"]
    preview = execute_cli([cli, "run", *flags], {"action": "preview", "arguments": data})
    direct = execute_cli([cli, "run", "--open", base], recipe("preview", [
        put(data), {"op": "place_instances", "target": {"id": uid}, "names": ["二层", "三层"],
                    "origins": [[1000, 2000, 3000], [1000, 2000, 6100]]}]))
    assert preview["results"][1] == direct["results"][1]
    result = execute_cli([cli, "run", *flags, "--output", saved], {"action": "apply", "arguments": data})
    assert result["ok"] and base.read_bytes() == source
    event, = result["events"]
    assert event["changes"]["document_data"] == [PLUGIN] and len(event["changes"]["created"]) == 2
    read = execute_cli([cli, "run", "--open", saved, "--plugin", wasm,
                        "--command", "formo.levels.read"], READ)
    assert read["results"] == [{"kind": "document_data", "plugin": PLUGIN, "value": data,
                                "schema": {"version": 1, "objects": [{"id": uid}]}}]
    assert read["revision"] != result["revision"]
    reopened = Document(saved)
    try:
        assert apply(reopened, [GET], action="query", access=False)["results"] == read["results"]
        groups = reopened.scene.groups
        assert [g.uid for g in groups] == [uid, *event["changes"]["created"]]
        assert groups[0].mesh is groups[1].mesh is groups[2].mesh
    finally:
        reopened.close()


@pytest.mark.parametrize("bound", [False, True])
def test_agent_can_place_query_and_recover_a_schedule_without_a_second_document(bound, request):
    cli, _ = binaries()
    command = [cli, "mcp", "--allow-modeling", "--plugin", guest()]
    env = os.environ.copy()
    if bound:
        web = request.getfixturevalue("request_workbench")
        desktop = {"X-Formo-Client": "desktop"}
        state = web("/api/session?sync=1", {"kind": "new"}, **desktop)
        path = "/api/session/" + state["session"]
        grant = web(path + "/workbench-bridge", {"action": "start", "allow_modeling": True,
                                                    "can_model": True}, **desktop)
        command.append("--workbench")
        env.update(FORMO_WORKBENCH_MCP_URL=web.base + "/api/workbench-mcp",
                   FORMO_WORKBENCH_MCP_TOKEN=grant["token"])
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=env) as proc:
        def rpc(method, params):
            payload = {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}
            proc.stdin.write(json.dumps(payload).encode() + b"\n")
            proc.stdin.flush()
            return json.loads(proc.stdout.readline())["result"]

        def call(tool, body):
            return rpc("tools/call", {"name": tool, "arguments": body})["structuredContent"]

        def direct(action="query", steps=(), rev=None):
            return call("formo_model", recipe(action, steps, rev))

        def read():
            return call("formo.levels.read", READ)

        try:
            tools = {t["name"]: t for t in rpc("tools/list", {})["tools"]}
            for key in ("formo.levels.read", "formo.levels.place"):
                assert "document_data" in tools[key]["_meta"]["formo/permissions"]
            assert "apply" not in tools["formo.levels.read"]["inputSchema"]["properties"]["action"]["enum"]
            assert read()["results"][0]["value"] is None
            seed = direct("apply", SEED, direct()["revision"])
            uid, = seed["events"][0]["changes"]["created"]
            data = schedule(uid)
            body = {"action": "apply", "base": seed["revision"], "arguments": data}

            def place(**patch):
                return call("formo.levels.place", dict(body, arguments=dict(data, **patch)))

            for patch, code in [({"source_id": "missing"}, "not_found"),
                                ({"levels": data["levels"][::-1]}, "levels"),
                                ({"plugin": "other"}, "plugin_arguments")]:
                rejected = place(**patch)
                assert rejected["error"]["code"] == code, rejected.get("error")
                assert not rejected["events"] and not rejected["results"]
                assert read()["revision"] == seed["revision"] and read()["results"][0]["value"] is None
            preview = call("formo.levels.place", dict(body, action="preview"))
            assert preview["results"][1]["count"] == 2 and not preview["events"]
            assert read()["results"][0]["value"] is None
            made = place()
            assert read() == direct(steps=[GET])
            assert read()["results"][0]["value"] == data
            assert place()["error"]["code"] == "conflict"
            assert made["events"][0]["changes"]["document_data"] == [PLUGIN]
            ids = made["events"][0]["changes"]["created"]
            assert len(ids) == len(set(ids)) == 2
            if bound:
                assert web(path + "/model", recipe("query", [GET]), **desktop) == read()
                web(path + "/workbench-bridge", {"action": "poll", "can_model": False,
                                                     "allow_modeling": False}, **desktop)
                denied = call("formo.levels.place", dict(body, base=made["revision"]))
                assert denied["error"]["code"] == "permission"
                assert read()["results"][0]["value"] == data
                web(path + "/workbench-bridge", {"action": "poll", "can_model": True,
                                                     "allow_modeling": True}, **desktop)
            undo = direct("undo", rev=made["revision"])
            assert undo["events"][0]["changes"]["removed"] == ids
            assert read()["results"][0]["value"] is None
            redo = direct("redo", rev=undo["revision"])
            assert redo["events"][0]["changes"] == made["events"][0]["changes"]
            assert read()["results"][0]["value"] == data
        finally:
            proc.stdin.close()
            assert proc.wait(10) == 0
            if bound:
                web(path + "/workbench-bridge", {"action": "stop"}, **desktop)
