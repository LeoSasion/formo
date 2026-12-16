# SPDX-License-Identifier: GPL-3.0-or-later
"""Agents discover precise, entry-scoped schemas without a model transaction."""
import json
import os
import subprocess

import pytest

from tests.test_formo_model_api import GUEST, binaries, execute_cli, recipe
from tests.test_formo_model_data import guest
from tests.test_formo_model_place_assembly import STEPS
from tests.test_formo_native_save import connect
from tests.test_formo_wasm_plugins import modules
from tests.test_formo_workbench import request_workbench  # noqa: F401


def plugins():
    _, wall, inspector = modules()
    return ["--plugin", wall, "--plugin", inspector, "--plugin", guest()]


def describe(*args):
    cli, _ = binaries()
    return execute_cli([cli, "schema", *args], None)


def index(tools):
    by_name = {t["name"]: t for t in tools["tools"]}
    assert len(by_name) == len(tools["tools"])
    return by_name


def check_refs(value, defs, seen):
    if isinstance(value, list):
        for item in value:
            check_refs(item, defs, seen)
    elif isinstance(value, dict):
        if "$ref" in value:
            prefix = "#/$defs/"
            assert value["$ref"].startswith(prefix)
            key = value["$ref"][len(prefix):]
            if key not in seen:
                seen.add(key)
                check_refs(defs[key], defs, seen)
        for item in value.values():
            check_refs(item, defs, seen)


def check_step(spec, op, step, full):
    root = spec["inputSchema"].copy()
    assert spec["op"] == op and spec["version"] == 1
    assert root.pop("$schema") == full["$schema"]
    defs = root.pop("$defs", {})
    assert root == step
    seen = set()
    check_refs(root, defs, seen)
    assert set(defs) == seen
    assert all(defs[k] == full["$defs"][k] for k in seen)


def test_all_model_steps_and_registered_tools_are_exactly_discoverable():
    flags = plugins()
    full = index(describe(*flags))
    compact = index(describe("--compact", *flags))
    assert len(compact) == len(full) + 1
    assert set(compact) - full.keys() == {"formo_describe"}
    original = full["formo_model"]["inputSchema"]
    short = compact["formo_model"]["inputSchema"]
    assert short["properties"] == original["properties"]
    assert "outputSchema" not in compact["formo_model"]
    assert "outputSchema" in full["formo_model"]
    steps = {step["properties"]["op"]["const"]: step for step in original["$defs"]["Step"]["oneOf"]}
    codes = short["$defs"]["Step"]["properties"]["op"]["enum"]
    assert len(codes) == len(set(codes)) == len(steps) and codes == list(steps)
    subset = {op: describe("--op", op) for op in ("place_assembly", "summarize_assembly", "list")}
    for command in ["formo_model", "formo.inspect.totals", "formo.levels.assembly"]:
        assert describe(*flags, "--command", command) == full[command]
    with connect("--compact", "--allow-modeling", *flags) as rpc:
        assert index(rpc(method="tools/list")) == compact
        start = rpc(body=recipe("query"))
        for op, step in steps.items():
            spec = rpc("formo_describe", {"op": op})
            check_step(spec, op, step, original)
            if op in subset:
                assert spec == subset[op]
        for name, tool in full.items():
            assert rpc("formo_describe", {"command": name}) == tool
            if name != "formo_model":
                assert compact[name]["_meta"] == tool["_meta"]
                assert compact[name]["description"] == tool["description"]
                params = compact[name]["inputSchema"]["properties"]
                assert params["arguments"]["type"] == "object"
                assert params["action"] == tool["inputSchema"]["properties"]["action"]
        assert rpc("formo_describe", {"command": "formo_describe"}) == compact["formo_describe"]
        assert rpc(body=recipe("query")) == start


def test_selector_and_entry_errors_are_local_and_leave_no_saved_file(tmp_path):
    cli, _ = binaries()
    out = tmp_path / "private.fm"
    for args in [
        ["schema", "--op"], ["schema", "--command"], ["schema", "--op", "invalid"],
        ["schema", "--op", "measure", "--command", "formo_model"],
        ["schema", "--compact", "--op", "box"], ["schema", "--compact", "--compact"],
        ["schema", "--command", "formo.example.wall"], ["schema", "--op", "box", "--op", "box"],
        ["run", "--compact"], ["stdio", "--compact"], ["mcp", "--op", "box"],
        ["mcp", "--command", "formo_model"],
    ]:
        proc = subprocess.run([cli, *args], input=b"", capture_output=True, timeout=15)
        assert proc.returncode == 2 and not proc.stdout
    with connect() as rpc:
        assert "formo_describe" not in index(rpc(method="tools/list"))
        assert rpc("formo_describe", {"op": "measure"})["error"]["code"] == "plugin_command"
    with connect("--compact", "--allow-save", "--output", out) as rpc:
        tools = index(rpc(method="tools/list"))
        assert rpc("formo_describe", {"command": "save_document"}) == tools["save_document"]
        assert out.name not in json.dumps(tools)
        start = rpc(body=recipe("query"))
        for bad in [None, {}, [], "box", {"op": []}, {"op": "box", "command": "formo_model"},
                    {"command": ""}, {"extra": "box"}, {"op": "measure", "arguments": {}}]:
            assert rpc("formo_describe", bad)["error"]["code"] == "invalid_request"
        assert rpc("formo_describe", {"op": "no_such_op"})["error"]["code"] == "operation"
        for name in ["formo.inspect.totals", "document_info", "run_python", "box"]:
            assert rpc("formo_describe", {"command": name})["error"]["code"] == "plugin_command"
        assert rpc(body=recipe("query")) == start
    assert not out.exists()


def test_read_only_grants_do_not_change_with_discovery():
    flags = plugins()
    with connect(*flags) as rpc:
        full = index(rpc(method="tools/list"))
    with connect("--compact", *flags) as rpc:
        tools = index(rpc(method="tools/list"))
        assert not tools["formo_model"]["_meta"]["formo/modelWrite"]
        for name, tool in full.items():
            assert rpc("formo_describe", {"command": name}) == tool
            if name != "formo_model":
                actions = tool["inputSchema"]["properties"]["action"]
                assert actions == tools[name]["inputSchema"]["properties"]["action"]
                assert "apply" not in actions["enum"]
        start = rpc(body=recipe("query"))
        create = {"action": "apply", "base": start["revision"], "arguments": GUEST}
        assert rpc("formo.example.wall", create)["error"]["code"] == "permission"
        assert rpc(body=recipe("apply", STEPS, start["revision"]))["error"]["code"] == "permission"
        assert rpc(body=recipe("query")) == start
    with connect("--compact", "--workbench", *flags, env={k: v for k, v in os.environ.items()
                                                       if not k.startswith("FORMO_WORKBENCH_")}) as rpc:
        tools = index(rpc(method="tools/list"))
        assert tools["formo_model"]["_meta"]["formo/bound"]
        for command in ["document_info", "query_model", "list_scenes", "save_document"]:
            assert rpc("formo_describe", {"command": command}) == tools[command]


@pytest.mark.parametrize("bound", [False, True])
def test_compact_directory_uses_one_model_for_commands_plugins_and_history(bound, request):
    flags = plugins()
    assembly = describe("--op", "place_assembly")
    env = os.environ.copy()
    if bound:
        web = request.getfixturevalue("request_workbench")
        desktop = {"X-Formo-Client": "desktop"}
        state = web("/api/session?sync=1", {"kind": "new"}, **desktop)
        route = "/api/session/" + state["session"]
        grant = web(route + "/workbench-bridge", {"action": "start", "allow_modeling": True,
                                                 "can_model": True}, **desktop)
        env.update(FORMO_WORKBENCH_MCP_URL=web.base + "/api/workbench-mcp",
                   FORMO_WORKBENCH_MCP_TOKEN=grant["token"])
        flags.append("--workbench")
    with connect("--compact", "--allow-modeling", *flags, env=env) as rpc:
        def model(action="query", steps=(), base=None):
            return rpc(body=recipe(action, steps, base))

        start = model()
        short = index(rpc(method="tools/list"))
        assert short["formo_model"]["_meta"]["formo/modelWrite"]
        assert rpc("formo_describe", {"op": "place_assembly"}) == assembly
        assert model() == start
        invalid = model("apply", [*STEPS, {"op": "box", "not_a_field": True}], start["revision"])
        assert not invalid["ok"] and not invalid["events"] and model() == start
        refused = model("apply", [*STEPS, {"op": "measure", "target": {"ref": "unknown"}}], start["revision"])
        assert not refused["ok"] and refused["error"]["code"] == "unknown_ref" and model() == start
        assert model("preview", STEPS, start["revision"])["ok"] and model() == start
        made = model("apply", STEPS, start["revision"])
        assert made["ok"] and len(made["events"]) == 1
        column, root = made["events"][0]["changes"]["created"]
        target = {"id": root}
        check = [{"op": "summarize_assembly", "target": target}]
        expected = model(steps=check)
        assert expected["results"][0]["geometry"] == made["results"][-1]["geometry"]
        query = {"action": "query", "arguments": {"assembly": target}}
        tool = "formo.inspect.totals"
        spec = rpc("formo_describe", {"command": tool})
        assert spec["name"] == tool and "apply" not in spec["inputSchema"]["properties"]["action"]["enum"]
        assert rpc(tool, query) == expected
        assert model("apply", STEPS, start["revision"])["error"]["code"] == "conflict"
        gone = model("undo", base=made["revision"])
        assert gone["ok"] and not model(steps=check)["ok"]
        assert not model(steps=[{"op": "get", "target": {"id": column}}])["ok"]
        assert rpc("formo_describe", {"op": "measure"})["op"] == "measure"
        back = model("redo", base=gone["revision"])
        assert back["ok"] and rpc(tool, query)["results"] == expected["results"]
        assert model()["revision"] == back["revision"]
        if bound:
            assert web(route + "/model", recipe("query", check), **desktop) == model(steps=check)
