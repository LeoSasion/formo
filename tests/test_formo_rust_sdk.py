# SPDX-License-Identifier: GPL-3.0-or-later
"""An unprivileged Rust algorithm reads topology before offering one atomic change."""
import os
from pathlib import Path
import subprocess

import pytest

from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_edges import CYLINDER
from tests.test_formo_model_fill import FRAME, SQUARE
from tests.test_formo_model_topology import meshes
from tests.test_formo_native_save import connect
from tests.test_formo_workbench import request_workbench  # noqa: F401

INSPECT = "formo.solid.inspect"
FILL = "formo.solid.fill"
GOOD = {"op": "linework", "points": SQUARE}
CROSS = {"op": "linework", "points": [SQUARE[i] for i in [0, 2, 1, 3, 0]]}


def guest():
    wasm = os.environ.get("FORMO_SOLIDS_WASM")
    if not wasm:
        pytest.skip("Build formo_solids for wasm32 and set FORMO_SOLIDS_WASM")
    assert Path(wasm).is_file()
    return wasm


def inspect(ids, action="query"):
    return {"action": action, "arguments": {"targets": [{"id": uid} for uid in ids]}}


def fill(ids, action, base=None):
    return {"action": action, "arguments": {"ids": ids}, **({"base": base} if base else {})}


def test_registered_output_schema_and_no_grants_from_arguments(tmp_path):
    cli, _ = binaries()
    args = ["--plugin", guest()]
    schema = execute_cli([cli, "schema", "--command", INSPECT, *args], None)
    assert schema["_meta"]["formo/execution"] == "extension"
    assert schema["_meta"]["formo/abi"] == 2 and schema["_meta"]["formo/model"] == 1
    assert "apply" not in schema["inputSchema"]["properties"]["action"]["enum"]
    output = schema["outputSchema"]
    shape = output["properties"]["plugin"]["properties"]["data"]["properties"]
    assert shape["definitions"]["items"]["$ref"] == "#/$defs/Diagnosis"
    assert "boundary" in output["$defs"]["Diagnosis"]["properties"]
    with connect(*args, "--compact") as call:
        command = call("formo_describe", {"command": INSPECT})
        assert command == schema
        item = next(t for t in call(method="tools/list")["tools"] if t["name"] == FILL)
        assert "apply" not in item["inputSchema"]["properties"]["action"]["enum"]
        assert "outputSchema" not in item
        assert call(FILL, fill(["x"], "apply"))["error"]["code"] == "permission"
        assert call(INSPECT, {"action": "query", "arguments": {"grants": ["model_write"]}})["error"]["code"] == "plugin_arguments"
        assert call(FILL, fill(["x"], "undo"))["error"]["code"] == "permission"


def test_rust_algorithm_result_matches_on_disk_and_mcp_and_survives_reopen(document, tmp_path):
    cli, _ = binaries()
    source, dest = tmp_path / "wire.fm", tmp_path / "sheet.fm"
    reply = apply(document, [FRAME, {"op": "define_layer", "name": "层"},
                             {"op": "assign_layer", "layer": "层", "target": {"ref": "slab"}}])
    uid, = reply["events"][0]["changes"]["created"]
    igz.save_scene(document.scene, source)
    before = source.read_bytes()
    args = ["--plugin", guest(), "--open", source]
    original = execute_cli([cli, "run", *args, "--command", INSPECT], inspect([uid]))
    report = original["plugin"]["data"]
    graph, = report["definitions"]
    assert graph["loose"] == list(range(9)) and graph["xy_cycles"]
    with connect(*args) as call:
        assert call(INSPECT, inspect([uid]))["plugin"]["data"] == report
        assert call(FILL, fill([uid], "preview"))["plugin"]["data"] == report
        assert call(FILL, fill([uid], "apply"))["error"]["code"] == "permission"
    saved = execute_cli([cli, "run", *args, "--command", FILL, "--output", dest], fill([uid], "apply"))
    assert saved["plugin"]["data"] == report and saved["revision"] != saved["plugin"]["source_revision"]
    assert source.read_bytes() == before
    query = recipe("query", [meshes({"id": uid})])
    direct = execute_cli([cli, "run", "--open", dest], query)
    data = direct["results"][0]
    assert len(data["definitions"][0]["faces"][0]) == 2
    assert data["instances"][0]["object"]["layer"] == "层"
    other = Document(dest)
    try:
        g, = other.scene.groups
        assert g.uid == uid and g.layer == "层" and len(g.mesh.faces[0].hole_loops) == 1
    finally:
        other.close()


def bound_flags(request, bound, *, writable=True, source=None):
    flags = ["--plugin", guest(), "--allow-modeling"]
    env = os.environ.copy()
    if bound:
        web = request.getfixturevalue("request_workbench")
        desktop = {"X-Formo-Client": "desktop"}
        info = (web("/api/session?sync=1", {"kind": "new"}, **desktop) if source is None
                else web("/api/session/open?name=source.fm&sync=1", source.read_bytes(),
                         "application/octet-stream", **desktop))
        route = "/api/session/" + info["session"]
        if not writable:
            assert web(route + "/model", recipe("apply", [GOOD], info["revision"]), **desktop)["ok"]
        grant = web(route + "/workbench-bridge", {"action": "start", "allow_modeling": writable,
                                                  "can_model": True}, **desktop)
        flags.append("--workbench")
        env.update(FORMO_WORKBENCH_MCP_URL=web.base + "/api/workbench-mcp",
                   FORMO_WORKBENCH_MCP_TOKEN=grant["token"])
    elif source is not None:
        flags.extend(["--open", source])
    return flags, env


@pytest.mark.parametrize("bound", [False, True])
def test_interactive_command_history_conflict_rollback_and_preview(request, bound):
    flags, env = bound_flags(request, bound)
    with connect(*flags, env=env) as call:
        start = call(body=recipe("query"))
        created = call(body=recipe("apply", [FRAME, GOOD, CROSS], start["revision"]))
        assert created["ok"], created.get("error")
        ids = created["events"][0]["changes"]["created"]
        base = created["revision"]
        query = inspect(ids)
        report = call(INSPECT, query)
        assert report["ok"] and report["plugin"]["source_revision"] == base
        assert not report["results"] and not report["events"]
        assert call(INSPECT, inspect(ids, "apply"))["error"]["code"] == "permission"
        assert call(FILL, fill(ids, "apply"))["error"]["code"] == "base_required"
        assert call(FILL, fill(ids, "apply", start["revision"]))["error"]["code"] == "conflict"
        # The guest's incidence test allows all three. The last wire crosses
        # itself, so core validation fails after planning two valid repairs.
        bad = call(FILL, fill(ids, "apply", base))
        assert not bad["ok"] and bad["error"]["code"] == "polygon"
        assert bad["error"]["step"] == 2 and "plugin" not in bad
        assert bad["events"] == bad["results"] == []
        assert call(INSPECT, query) == report
        good = ids[:2]
        checked = call(FILL, fill(good, "validate", base))
        assert checked["ok"] and not checked["results"] and "plugin" not in checked
        dry = call(FILL, fill(good, "preview", base))
        assert dry["ok"] and dry["revision"] == base and not dry["events"]
        assert call(INSPECT, query) == report
        result = call(FILL, fill(good, "apply", base))
        assert result["ok"], result.get("error")
        assert result["plugin"] == dry["plugin"] and result["results"] == dry["results"]
        single, = result["events"]
        assert single["source"] == ({"entry": "bridge"} if bound else
                                    {"entry": "mcp", "plugin_command": FILL})
        assert set(single["changes"]["updated"]) == set(good)
        after = call(INSPECT, query)
        a, b, c = after["plugin"]["data"]["definitions"]
        assert a["boundary"] == list(range(9)) and b["boundary"] == list(range(4))
        assert not a["loose"] and not b["loose"] and c["loose"]
        assert call(FILL, fill(good, "apply", base))["error"]["code"] == "conflict"
        assert call(FILL, fill(good, "preview"))["error"]["code"] == "wire_cycles"
        reverse = call(body=recipe("undo", base=result["revision"]))
        assert reverse["ok"] and call(INSPECT, query)["plugin"]["data"] == report["plugin"]["data"]
        again = call(body=recipe("redo", base=reverse["revision"]))
        assert again["ok"] and call(INSPECT, query)["plugin"]["data"] == after["plugin"]["data"]


def test_bound_grant_has_final_say(request):
    flags, env = bound_flags(request, True, writable=False)
    with connect(*flags, env=env) as call:
        state = call(body=recipe("query", [{"op": "list"}]))
        uid = state["results"][0]["items"][0]["id"]
        assert call(FILL, fill([uid], "preview"))["ok"]
        denied = call(FILL, fill([uid], "apply", state["revision"]))
        assert denied["error"]["code"] == "permission" and "plugin" not in denied
        assert call(body=recipe("query", [{"op": "list"}])) == state
        assert call(INSPECT, inspect([uid]))["plugin"]["data"]["definitions"][0]["xy_cycles"]


def test_desktop_extension_uses_one_real_document(request_workbench):
    from urllib.parse import urlsplit
    binary = os.environ.get("FORMO_WORKBENCH_TESTS")
    if not binary:
        pytest.skip("Compile the desktop library tests and set FORMO_WORKBENCH_TESTS")
    web = request_workbench
    headers = {"X-Formo-Client": "desktop"}
    state = web("/api/session?sync=1", {"kind": "new"}, **headers)
    env = {**os.environ, "FORMO_WASM_PLUGINS": guest(),
           "FORMO_WASM_ALLOW_MODELING": "1", "FORMO_TEST_SESSION": state["session"],
           "FORMO_TEST_LOOPBACK_PORT": str(urlsplit(web.base).port), "FORMO_TEST_REVISION": state["revision"]}
    test = "app::python_console::plugins::live_tests::live_desktop_extension"
    run = subprocess.run([binary, "--ignored", "--exact", test], env=env, capture_output=True, timeout=55)
    assert run.returncode == 0 and b"1 passed" in run.stdout, "Desktop extension round trip failed"
    route = "/api/session/" + state["session"] + "/model"
    result = web(route, recipe("query", [{"op": "list"}]), **headers)
    item, = result["results"][0]["items"]
    top = web(route, recipe("query", [meshes({"id": item["id"]})]), **headers)
    mesh, = top["results"][0]["definitions"]
    assert len(mesh["faces"]) == 1 and len(mesh["edges"]) == 4


@pytest.mark.parametrize("segments", [768, 1024, 2048])
def test_first_and_repeated_wasm_inspection_of_full_resolution_geometry(segments):
    with connect("--allow-modeling", "--plugin", guest()) as call:
        initial = call(body=recipe("query"))
        made = call(body=recipe("apply", [dict(CYLINDER, segments=segments)], initial["revision"]))
        assert made["ok"], made.get("error")
        uid, = made["events"][0]["changes"]["created"]
        state = inspect([uid])
        first = call(INSPECT, state)
        assert first["ok"] and first["revision"] == made["revision"], first.get("error")
        assert first == call(INSPECT, state)
        assert not first["events"] and not first["results"]
        d, = first["plugin"]["data"]["definitions"]
        assert d == {"faces": segments + 2, "edges": segments * 3, "loose": [], "boundary": [],
                     "same_direction": [], "non_manifold": [], "xy_cycles": False}
        # Neither the high-resolution query nor the refused repair may affect history.
        denied = call(FILL, fill([uid], "apply", made["revision"]))
        assert denied["error"]["code"] == "wire_cycles" and not denied["events"]
        assert call(body=recipe("undo", base=made["revision"]))["ok"]
        assert not call(body=recipe("query", [{"op": "list"}]))["results"][0]["items"]
