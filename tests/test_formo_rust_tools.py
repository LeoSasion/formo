# SPDX-License-Identifier: GPL-3.0-or-later
"""The workbench input layer and explicit Rust command create the same document."""
import os
from pathlib import Path
import subprocess
from urllib.parse import urlsplit

import pytest

from tests.test_formo_model_api import binaries, execute_cli, recipe
from tests.test_formo_model_topology import meshes
from tests.test_formo_native_save import connect
from tests.test_formo_workbench import request_workbench  # noqa: F401

NAME = "formo.tools.wall"
ARGS = {"name": "绘制墙体", "start_mm": [0, 0, 0], "end_mm": [3750, 0, 0],
        "height_mm": 3000, "thickness_mm": 200}


def guest():
    wasm = os.environ.get("FORMO_WALL_TOOL_WASM")
    if not wasm:
        pytest.skip("Build formo_wall_tool for WASM and set FORMO_WALL_TOOL_WASM")
    assert Path(wasm).is_file()
    return wasm


def command(action, base=None, **changes):
    return {"action": action, "arguments": {**ARGS, **changes}, **({"base": base} if base else {})}


def query(uid):
    target = {"id": uid}
    return recipe("query", [meshes(target), {"op": "measure", "target": target}])


def comparable(result, uid):
    graph, summary = result["results"]
    item, = graph["instances"]
    assert item["object"].pop("id") == uid
    # The other entries create independent documents. Normalize occurrence
    # identity only, after checking it. The ordered graph stamp must match.
    handle = item["handle"]
    assert handle.pop("path") == [uid]
    assert len(handle.pop("owner")) == len(handle["stamp"]) == 32
    assert summary.pop("id") == uid
    assert summary["geometry"]["faces"] == 6
    return graph, summary


def test_tool_metadata_read_only_start_and_invalid_arguments():
    cli, _ = binaries()
    spec = execute_cli([cli, "schema", "--plugin", guest(), "--command", NAME], None)
    assert spec["_meta"]["formo/tool"]["options"]["type"] == "object"
    assert spec["_meta"]["formo/execution"] == "tool"
    assert spec["_meta"]["formo/abi"] == 2 and spec["_meta"]["formo/model"] == 1
    with connect("--plugin", guest()) as call:
        schema = call(method="tools/list")["tools"]
        tool = next(t for t in schema if t["name"] == NAME)
        assert "apply" not in tool["inputSchema"]["properties"]["action"]["enum"]
        assert call(NAME, command("apply"))["error"]["code"] == "permission"
        assert call(NAME, command("preview", end_mm=[1, 1, 100]))["error"]["code"] == "wall"
        assert call(NAME, command("preview", start_mm=ARGS["end_mm"]))["error"]["code"] == "wall"
        assert call(NAME, command("preview", grant=True))["error"]["code"] == "plugin_arguments"
        assert call(NAME, command("preview"))["ok"]
        assert not call(body=recipe("query", [{"op": "list"}]))["results"][0]["items"]


def test_diagonal_wall_via_cli_and_mcp_is_atomic_and_survives_reopen(tmp_path):
    cli, _ = binaries()
    path = tmp_path / "斜墙.fm"
    dims = {"start_mm": [-1000, 2000, 1500], "end_mm": [3000, 5000, 1500], "thickness_mm": 250}
    flags = ["--plugin", guest()]
    saved = execute_cli([cli, "run", *flags, "--command", NAME, "--output", path], command("apply", **dims))
    assert saved["ok"], saved.get("error")
    uid, = saved["events"][0]["changes"]["created"]
    raw = execute_cli([cli, "run", "--open", path], query(uid))
    expected = comparable(raw, uid)
    with connect(*flags, "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        dry = call(NAME, command("preview", base, **dims))
        assert dry["ok"] and dry["revision"] == base and not dry["events"]
        result = call(NAME, command("apply", base, **dims))
        assert result["ok"] and len(result["events"]) == 1
        key, = result["events"][0]["changes"]["created"]
        actual = call(body=query(key))
        owner = actual["results"][0]["instances"][0]["handle"]["owner"]
        assert comparable(actual, key) == expected
        assert call(NAME, command("apply", base, **dims))["error"]["code"] == "conflict"
        back = call(body=recipe("undo", base=result["revision"]))
        assert not call(body=recipe("query", [{"op": "list"}]))["results"][0]["items"]
        assert call(body=recipe("redo", base=back["revision"]))["ok"]
        again = call(body=query(key))
        assert again["results"][0]["instances"][0]["handle"]["owner"] == owner
        assert comparable(again, key) == expected


@pytest.mark.parametrize("survey", [False, True])
def test_egui_input_and_confirmation_match_the_headless_command(request_workbench, tmp_path, survey):
    modules, options = [guest()], {}
    if survey:
        path = os.environ.get("FORMO_SURVEY_WASM")
        if not path:
            pytest.skip("Build formo_survey for WASM and set FORMO_SURVEY_WASM")
        assert Path(path).is_file()
        modules.append(path)
        options = {"end_mm": [500, 500, 0]}
    binary = os.environ.get("FORMO_WORKBENCH_TESTS")
    if not binary:
        pytest.skip("Set FORMO_WORKBENCH_TESTS to the desktop library test executable")
    web = request_workbench
    headers = {"X-Formo-Client": "desktop"}
    state = web("/api/session?sync=1", {"kind": "new"}, **headers)
    env = {**os.environ, "FORMO_WASM_PLUGINS": os.pathsep.join(modules),
           "FORMO_WASM_ALLOW_MODELING": "1", "FORMO_TEST_SESSION": state["session"],
           "FORMO_TEST_LOOPBACK_PORT": str(urlsplit(web.base).port), "FORMO_TEST_REVISION": state["revision"]}
    test = "app::python_console::tools::tests::live_desktop_" + ("grid" if survey else "tool")
    run = subprocess.run([binary, "--ignored", "--exact", test], env=env, capture_output=True, timeout=55)
    assert run.returncode == 0 and b"1 passed" in run.stdout, "Desktop tool replay failed"
    route = "/api/session/" + state["session"] + "/model"
    item, = web(route, recipe("query", [{"op": "list"}]), **headers)["results"][0]["items"]
    assert item["name"] == ARGS["name"]
    uid = item["id"]
    desktop = comparable(web(route, query(uid), **headers), uid)
    cli, _ = binaries()
    dest = tmp_path / "wall.fm"
    saved = execute_cli([cli, "run", "--plugin", guest(), "--command", NAME, "--output", dest], command("apply", **options))
    key, = saved["events"][0]["changes"]["created"]
    assert comparable(execute_cli([cli, "run", "--open", dest], query(key)), key) == desktop
    with connect("--plugin", guest(), "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        made = call(NAME, command("apply", base, **options))
        key, = made["events"][0]["changes"]["created"]
        assert comparable(call(body=query(key)), key) == desktop
