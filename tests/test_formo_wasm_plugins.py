# SPDX-License-Identifier: GPL-3.0-or-later
"""Multiple Rust plugins share the same document and revision, with separate grants."""
import json
import os
from pathlib import Path
import subprocess

import pytest

from tests.test_formo_model_api import GUEST, WALL, binaries, execute_cli, recipe
from tests.test_formo_workbench import request_workbench  # noqa: F401


def modules():
    cli, wall = binaries()
    checker = os.environ.get("FORMO_INSPECTOR_WASM")
    if not checker:
        pytest.skip("Set FORMO_INSPECTOR_WASM to the compiled inspector guest")
    assert Path(checker).is_file()
    return cli, wall, checker


def test_both_modules_registered_once_and_only_when_explicit(tmp_path):
    cli, wall, checker = modules()
    flags = ["--plugin", wall, "--plugin", checker]
    ambient = {**os.environ, "FORMO_WASM_PLUGINS": os.pathsep.join([wall, checker]),
               "FORMO_WASM_ALLOW_MODELING": "1"}
    native = execute_cli([cli, "schema"], None, env=ambient)
    assert [item["name"] for item in native["tools"]] == ["formo_model"]
    tools = execute_cli([cli, "schema", *flags], None)["tools"]
    reversed_tools = execute_cli([cli, "schema", "--plugin", checker, "--plugin", wall], None)["tools"]
    assert tools == reversed_tools
    assert len(tools) == 34
    assert "formo.example.scale" in {t["name"] for t in tools}
    assert "formo.example.gable_wall" in {tool["name"] for tool in tools}
    assert "formo.example.perimeter_walls" in {tool["name"] for tool in tools}
    assert "formo.inspect.children" in {tool["name"] for tool in tools}
    assert "formo.example.object_state" in {tool["name"] for tool in tools}
    assert "formo.example.set_component_height" in {tool["name"] for tool in tools}
    assert "formo.inspect.totals" in {tool["name"] for tool in tools}
    assert "formo.inspect.snap" in {tool["name"] for tool in tools}
    assert 'formo.example.set_heights' in {t['name'] for t in tools}
    assert "formo.example.rotate_instances" in {t["name"] for t in tools}
    assert {"formo.inspect.rays", "formo.inspect.trace", "formo.inspect.nearest",
            "formo.inspect.sections", "formo.inspect.adjacency", "formo.inspect.classify",
            "formo.inspect.intersections", "formo.inspect.features"} <= {tool["name"] for tool in tools}
    assert "formo.inspect.bundle" in {tool["name"] for tool in tools}
    assert "formo.inspect.edges" in {tool["name"] for tool in tools}
    assert "formo.example.mirror_instances" in {tool["name"] for tool in tools}
    for tool in tools[1:]:
        assert tool["_meta"]["formo/abi"] == 3
        assert tool["_meta"]["formo/model"] == 1
        assert tool["_meta"]["formo/execution"] == "recipe"
        assert "results" in tool["outputSchema"]["required"]
        assert "cli" in tool["_meta"]["formo/entries"]
        if tool["name"].startswith("formo.inspect."):
            assert tool["_meta"]["formo/permissions"] == ["model_read"]
            assert "apply" not in tool["inputSchema"]["properties"]["action"]["enum"]
    invalid = tmp_path / "invalid.wasm"
    invalid.write_bytes(b"invalid")
    cases = [
        (flags + ["--plugin", wall], b"Duplicate plugin"),
        (flags + ["--plugin", invalid], b"Cannot load"),
        (["--plugin", checker] * 17, b"limit"),
    ]
    for args, hint in cases:
        result = subprocess.run([cli, "mcp", *args], input=b"", capture_output=True, timeout=12)
        assert result.returncode == 2 and not result.stdout and hint in result.stderr


def test_old_exports_reject_the_whole_registry_before_discovery(tmp_path):
    cli, wall, checker = modules()
    # Keep the new manifest to test the export gate independently of registration.
    legacy = tmp_path / "old-exports.wasm"
    module = Path(wall).read_bytes()
    for symbol in (b"formo_input_v3", b"formo_call_v3"):
        assert symbol in module
        module = module.replace(symbol, symbol[:-1] + b"2")
    legacy.write_bytes(module)
    result = subprocess.run(
        [cli, "schema", "--plugin", checker, "--plugin", legacy],
        capture_output=True, timeout=12,
    )
    assert result.returncode == 2 and not result.stdout
    assert b"ABI v3 and model protocol v1" in result.stderr


def test_both_modules_read_the_same_file_and_preserve_command_order(tmp_path):
    cli, wall, checker = modules()
    plugins = ["--plugin", wall, "--plugin", checker]
    out = tmp_path / "墙.fm"
    original = execute_cli([cli, "run", *plugins, "--command", "formo.example.wall", "--output", out],
                           {"action": "apply", "arguments": GUEST})
    uid, = original["events"][0]["changes"]["created"]
    path = [*plugins, "--open", out]
    before = out.read_bytes()
    args = {"action": "query", "arguments": {"ids": [uid], "include_bounds": True}}
    command = [*path, "--command", "formo.inspect.solids"]
    reply = execute_cli([cli, "run", *command], args)
    expected = execute_cli([cli, "run", *path], recipe("query", [
        {"op": op, "target": {"id": uid}} for op in ("measure", "inspect")]))
    assert reply["results"] == expected["results"]
    assert reply["results"][1]["topology"]["volume_m3"] == pytest.approx(2.4)
    sequence = [args, dict(args, action="apply"),
                dict(args, arguments={"ids": [uid, uid]}),
                dict(args, arguments={"ids": [uid], "path": str(out)}), args]
    proc = subprocess.run([cli, "stdio", *command], input=b"".join(
        json.dumps(x).encode() + b"\n" for x in sequence), capture_output=True, check=True, timeout=12)
    first, denied, duplicate, extra, last = map(json.loads, proc.stdout.splitlines())
    assert first == last and first["results"] == reply["results"]
    assert denied["error"]["code"] == "permission"
    assert duplicate["error"]["code"] == extra["error"]["code"] == "plugin_arguments"
    assert out.read_bytes() == before


@pytest.mark.parametrize("bound", [False, True])
def test_plugins_see_one_transaction_and_undo_without_capturing_a_document(bound, request):
    cli, wall, checker = modules()
    cmd = [cli, "mcp", "--allow-modeling", "--plugin", checker, "--plugin", wall]
    env = os.environ.copy()
    if bound:
        web = request.getfixturevalue("request_workbench")
        desktop = {"X-Formo-Client": "desktop"}
        state = web("/api/session?sync=1", {"kind": "new"}, **desktop)
        route = "/api/session/" + state["session"]
        grant = web(route + "/workbench-bridge", {"action": "start", "allow_modeling": True,
                                                "can_model": True}, **desktop)
        cmd.append("--workbench")
        env.update(FORMO_WORKBENCH_MCP_URL=web.base + "/api/workbench-mcp",
                   FORMO_WORKBENCH_MCP_TOKEN=grant["token"])

    with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=env) as proc:
        def rpc(method, params):
            msg = {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}
            proc.stdin.write(json.dumps(msg).encode() + b"\n")
            proc.stdin.flush()
            return json.loads(proc.stdout.readline())["result"]

        def call(name, body):
            return rpc("tools/call", {"name": name, "arguments": body})["structuredContent"]

        def direct(action="query", steps=(), revision=None):
            return call("formo_model", recipe(action, steps, revision))

        def inspect(ids, **opts):
            return call("formo.inspect.solids", {"action": "query", "arguments": {"ids": ids}, **opts})

        try:
            tools = rpc("tools/list", {})["tools"]
            assert len(tools) == (38 if bound else 34)
            assert "formo.example.scale" in {t["name"] for t in tools}
            assert "formo.inspect.dependencies" in {t["name"] for t in tools}
            assert "formo.inspect.features" in {t["name"] for t in tools}
            assert "formo.example.rotate_instances" in {t["name"] for t in tools}
            palette = "formo.example.recolor"
            spec = next(t for t in tools if t["name"] == palette)
            assert "resource_write" in spec["_meta"]["formo/permissions"]
            assert "formo.example.mirror_instances" in {t["name"] for t in tools}
            start = direct()
            write = {"action": "apply", "base": start["revision"], "arguments": GUEST}
            created = call("formo.example.wall", write)
            uid, = created["events"][0]["changes"]["created"]
            original = inspect([uid])
            assert original["results"][0]["topology"]["watertight"]
            assert original["revision"] == created["revision"]
            selection = {"targets": [{"id": uid}]}
            totals = call("formo.inspect.totals", {"action": "query", "arguments": selection})
            assert totals == direct(steps=[{"op": "summarize_objects", **selection}])
            assert totals["results"][0]["volume_m3"] == pytest.approx(2.4)
            children = call("formo.inspect.children", {"action": "query", "arguments": {"id": uid}})
            assert children == direct(steps=[{"op": "list_children", "target": {"id": uid}}])
            assert children["results"][0]["total"] == 0
            edge_args = {"id": uid, "offset": 3, "limit": 4}
            edge_read = {"action": "query", "arguments": edge_args, "base": original["revision"]}
            rows = call("formo.inspect.edges", edge_read)
            assert rows == direct("query", [{"op": "list_edges", "target": {"id": uid},
                                              "offset": 3, "limit": 4}], original["revision"])
            assert [e["index"] for e in rows["results"][0]["items"]] == [3, 4, 5, 6]
            assert call("formo.inspect.edges", dict(edge_read, action="apply"))["error"]["code"] == "permission"
            assert call("formo.example.wall", write)["error"]["code"] == "conflict"
            assert inspect([uid], action="apply", base=created["revision"])["error"]["code"] == "permission"
            assert inspect([uid], action="undo")["error"]["code"] == "permission"
            assert inspect([uid, "missing"])["results"] == []
            assert inspect([uid]) == original
            second = direct("apply", [dict(WALL[0], origin=[6000, 0, 0]), WALL[1]], original["revision"])
            other, = second["events"][0]["changes"]["created"]
            pair = call("formo.inspect.gaps", {"action": "query",
                                                "arguments": {"reference": uid, "others": [other]}})
            reference = direct("query", [{"op": "clearance", "a": {"id": uid}, "b": {"id": other}}])
            assert pair == reference and pair["results"][0]["gap_m"] == pytest.approx(2.0)
            check = {"targets": {"filter": {"layer": "Layer 0"}, "expected": 2}, "max_gap": 2000}
            batch = call("formo.inspect.clearances", {"action": "query", "arguments": check})
            assert batch == direct("query", [{"op": "check_clearances", **check}])
            group, = batch["results"]
            assert group["ids"] == [uid, other] and group["pairs"] == group["total"] == 1
            assert group["items"] == [{k: v for k, v in reference["results"][0].items() if k != "kind"}]
            denied = call("formo.inspect.clearances", {"action": "apply", "arguments": check,
                                                         "base": second["revision"]})
            assert denied["error"]["code"] == "permission"
            assert [r["id"] for r in inspect([other, uid])["results"]] == [other, uid]
            views = {"targets": [{"id": other}, {"id": uid}], "view": "top", "size": 128}
            preview = rpc("tools/call", {"name": "formo.inspect.preview",
                                         "arguments": {"action": "query", "arguments": views}})
            assert preview == rpc("tools/call", {"name": "formo_model", "arguments": recipe(
                "query", [{"op": "render_selection", **views}])})
            text, png = preview["content"]
            assert png["mimeType"] == "image/png" and png["data"].startswith("iVBOR")
            assert png["data"] not in text["text"]
            shown = preview["structuredContent"]
            assert shown["revision"] == pair["revision"] and not shown["events"]
            assert shown["results"] == [{"kind": "render_selection", "ids": [other, uid],
                                         "view": "top", "size": 128, "png_base64": ""}]
            undo = direct("undo", revision=pair["revision"])
            assert inspect([other])["ok"] is False and inspect([uid])["results"] == original["results"]
            redo = direct("redo", revision=undo["revision"])
            assert redo["events"][0]["changes"] == second["events"][0]["changes"]
            assert inspect([other])["revision"] == redo["revision"]
            page = {"action": "query", "arguments": {"since": start["revision"], "limit": 2}}
            seen = call("formo.inspect.changes", page)
            assert seen == direct("query", [{"op": "changes_since", **page["arguments"]}])
            assert seen["revision"] == redo["revision"] and not seen["events"]
            first, = seen["results"]
            assert first["items"] == created["events"] + second["events"] and first["more"]
            rest = call("formo.inspect.changes", {"action": "query", "arguments": {"since": first["next"]}})
            assert rest["results"] == [{"kind": "changes", "items": undo["events"] + redo["events"],
                                         "more": False, "next": redo["revision"]}]
            denied = call("formo.inspect.changes", dict(page, action="apply", base=redo["revision"]))
            assert denied["error"]["code"] == "permission"
            if bound:
                assert web(route + "?sync=1", **desktop)["revision"] == redo["revision"]
                assert web(route + "/model", recipe("query", [{"op": "changes_since", **page["arguments"]}]),
                           **desktop) == seen
            old = {"name": "Paint", "rgb": [0, 1, 2]}
            new = {"name": "Paint", "rgb": [24, 159, 50]}
            defined = direct("apply", [{"op": "define_material", **old},
                                       {"op": "paint", "target": {"id": uid}, "material": "Paint"}],
                             redo["revision"])
            recolor = {"action": "apply", "base": defined["revision"], "arguments": {"colors": [new]}}
            bad = call(palette, dict(recolor, arguments={"colors": [new, dict(old, name="absent")]}))
            assert bad["error"]["code"] == "missing_material" and bad["revision"] == defined["revision"]
            assert direct(steps=[{"op": "materials"}])["results"][0]["items"] == [old]
            dry = call(palette, dict(recolor, action="preview"))
            changed = call(palette, recolor)
            assert changed["results"] == dry["results"] and not dry["events"]
            assert call(palette, recolor)["error"]["code"] == "conflict"
            assert changed["events"][0]["changes"]["materials_updated"] == ["Paint"]
            back = direct("undo", revision=changed["revision"])
            assert direct(steps=[{"op": "materials"}])["results"][0]["items"] == [old]
            redone = direct("redo", revision=back["revision"])
            assert direct(steps=[{"op": "materials"}])["results"][0]["items"] == [new]
            if bound:
                after = web(route + "/command?base=" + redone["revision"],
                            {"op": "material_edit", "material": "Paint", "color": old["rgb"]}, **desktop)
                update = direct(steps=[{"op": "changes_since", "since": redone["revision"]}])
                assert update["revision"] == after["revision"]
                assert update["results"][0]["items"][0]["changes"]["materials_updated"] == ["Paint"]
                web(route + "/workbench-bridge", {"action": "poll", "allow_modeling": False,
                                                   "can_model": False}, **desktop)
                refused = call(palette, dict(recolor, base=after["revision"]))
                assert refused["error"]["code"] == "permission"
                assert direct(steps=[{"op": "materials"}])["results"][0]["items"] == [old]
        finally:
            proc.stdin.close()
            assert proc.wait(10) == 0


def test_desktop_dispatches_to_the_active_session_and_replays_once(request_workbench):
    from urllib.parse import urlsplit
    binary = os.environ.get("FORMO_WORKBENCH_TESTS")
    if not binary:
        pytest.skip("Set FORMO_WORKBENCH_TESTS to the compiled desktop library test executable")
    _, wall, checker = modules()
    web = request_workbench
    desktop = {"X-Formo-Client": "desktop"}
    state = web("/api/session?sync=1", {"kind": "new"}, **desktop)
    route = "/api/session/" + state["session"] + "/model"
    env = {**os.environ, "FORMO_WASM_PLUGINS": os.pathsep.join([wall, checker]),
           "FORMO_WASM_ALLOW_MODELING": "1", "FORMO_TEST_SESSION": state["session"],
           "FORMO_TEST_LOOPBACK_PORT": str(urlsplit(web.base).port), "FORMO_TEST_REVISION": state["revision"]}
    result = subprocess.run([binary, "--ignored", "--exact",
                             "app::python_console::plugins::live_tests::live_desktop_wasm_round_trip"],
                            env=env, capture_output=True, timeout=55)
    assert result.returncode == 0 and b"1 passed" in result.stdout, "Desktop guest round trip failed"

    def objects():
        return web(route, recipe("query", [{"op": "list"}]), **desktop)

    actual = objects()
    item, = actual["results"][0]["items"]
    assert item["name"] == "Wall"
    undo = web(route, recipe("undo", base=actual["revision"]), **desktop)
    assert undo["ok"] and not objects()["results"][0]["items"]
    redo = web(route, recipe("redo", base=undo["revision"]), **desktop)
    assert redo["ok"] and objects()["results"][0]["items"] == [item]


def test_profile_batch_round_trip_with_native_plugin_and_workbench(tmp_path):
    from tests.test_formo_model_api import _courtyard, _openings, apply, Document
    from core import lazy_mesh
    from formats import igz

    cli, wall, _ = modules()
    path = tmp_path / "profiles.fm"
    shapes = [_courtyard()[0], dict(_openings(8, 4)[0], **{"as": "second"}, origin=[30000, 0, 0])]
    flat = execute_cli([cli, "run", "--output", path], recipe("apply", shapes))
    ids = flat["events"][0]["changes"]["created"]
    saved = path.read_bytes()
    arguments = {"ids": ids, "height_mm": 250}
    steps = [{"op": op, "target": {"id": uid}, **({"height": 250} if op == "extrude" else {})}
             for uid in ids for op in ("extrude", "measure", "inspect")]
    expected = execute_cli([cli, "run", "--open", path], recipe("preview", steps))
    assert expected["ok"]
    options = [cli, "run", "--open", path, "--plugin", wall, "--command", "formo.example.extrude_profiles"]
    for bad, cause in ((["missing"], "not_found"), ([ids[0], "missing"], "not_found"),
                       ([ids[1]] * 2, "plugin_arguments"), ([], "limit"), (ids*33, "limit")):
        body = {"action": "apply", "arguments": dict(arguments, ids=bad)}
        proc = subprocess.run(options, input=json.dumps(body).encode(), capture_output=True, timeout=15)
        assert proc.returncode == 1
        r = json.loads(proc.stdout)
        assert not r["ok"] and not r["events"] and not r["results"] and r["error"]["code"] == cause
    out = tmp_path / "raised.fm"
    made = execute_cli([*options, "--output", out], {"action": "apply", "arguments": arguments})
    assert made["ok"] and expected["results"] == made["results"]
    assert made["events"][0]["changes"]["updated"] == ids
    for i, volume in enumerate([9.25, 37]):
        assert made["results"][i*3+2]["topology"]["volume_m3"] == pytest.approx(volume)
    host_file = tmp_path / "live.fm"
    live = Document(path)
    try:
        before = [g.mesh for g in live.scene.groups]
        result = apply(live, steps)
        assert result["ok"] and json.loads(json.dumps(result["results"])) == made["results"]
        assert lazy_mesh.plan_of(live.scene.groups[1].mesh) is not None
        igz.save_scene(live.scene, host_file)
        assert apply(live, [], action="undo")["ok"]
        assert [g.mesh for g in live.scene.groups] == before
        assert apply(live, [], action="redo")["ok"]
    finally:
        live.close()
    read = [step for step in steps if step["op"] != "extrude"]
    again = execute_cli([cli, "run", "--open", out], recipe("query", read))
    for dest in (out, host_file):
        loaded = Document(dest)
        try:
            check = apply(loaded, read, action="query")
            assert json.loads(json.dumps(check["results"])) == again["results"]
            assert [g.uid for g in loaded.scene.groups] == ids
        finally:
            loaded.close()
    assert path.read_bytes() == saved
