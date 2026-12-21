# SPDX-License-Identifier: GPL-3.0-or-later
"""Only committed changes reach a read-only public Rust observer."""
import os
from pathlib import Path
import subprocess
from urllib.parse import urlsplit

import pytest

from tests.test_formo_model_api import GUEST, binaries, execute_cli, recipe
from tests.test_formo_model_bundles import MAT, PROFILE, item as resource, store
from tests.test_formo_model_data import PLUGIN, put
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import bound_flags
from tests.test_formo_workbench import request_workbench  # noqa: F401

NAME = "formo.info.activity"


def info():
    wasm = os.environ.get("FORMO_INFO_WASM")
    if not wasm:
        pytest.skip("Build formo_model_info and set FORMO_INFO_WASM")
    assert Path(wasm).is_file()
    return wasm


def read(since, **options):
    return {"action": "query", "arguments": {"since": since, **options}}


@pytest.mark.parametrize("bound", [False, True])
def test_observer_schema_complete_transactions_and_cursor_replay(request, bound):
    flags, env = bound_flags(request, bound)
    cli, _ = binaries()
    command = ["--plugin", info(), "--command", NAME]
    schema = execute_cli([cli, "schema", *command], None)
    assert schema["_meta"]["formo/execution"] == "observer"
    assert schema["_meta"]["formo/permissions"] == ["model_read"]
    assert schema["inputSchema"]["properties"]["action"] == {"enum": ["query"]}
    with connect(*flags, "--plugin", info(), "--compact", env=env) as call:
        assert schema == call("formo_describe", {"command": NAME})
        base = call(body=recipe("query"))["revision"]
        def observe(since, **options):
            cmd = read(since, **options)
            reply = call(NAME, cmd)
            raw = call(body=recipe("query", [{"op": "changes_since", **cmd["arguments"]}]))
            assert {k: v for k, v in reply.items() if k != "plugin"} == raw
            assert reply["ok"] and not reply["events"]
            return reply

        box = {"op": "box", "size": [10, 20, 30]}
        assert call(body=recipe("preview", [box], base))["ok"]
        assert not call(body=recipe("apply", [box, {"op": "get", "target": {"id": "missing"}}], base))["ok"]
        assert "plugin" not in observe(base)
        made = call(body=recipe("apply", [box, dict(box, origin=[50, 0, 0])], base))
        assert made["ok"] and len(made["events"]) == 1
        undo = call(body=recipe("undo", base=made["revision"]))
        redo = call(body=recipe("redo", base=undo["revision"]))
        head = redo["revision"]
        skipped = observe(base, limit=1, filter={"actions": ["redo"]})
        assert "plugin" not in skipped
        assert skipped["results"] == [{"kind": "changes", "items": [], "next": made["revision"], "more": True}]
        affected = observe(skipped["results"][0]["next"], limit=1)
        assert affected["plugin"]["data"]["net_objects"] == -2
        assert affected["plugin"]["data"]["undos"] == 1
        assert affected["plugin"]["source_revision"] == head
        accepted = observe(base)
        assert accepted["plugin"] == {"command": NAME, "source_revision": head, "data": {
            "transactions": 3, "objects": 2, "net_objects": 2, "undos": 1, "redos": 1,
            "topics": made["events"][0]["changes"]["topics"]}}
        assert observe(base) == accepted
        assert "plugin" not in observe(head)
        assert call(NAME, dict(read(base), base=base))["error"]["code"] == "conflict"
        assert call(NAME, read("old_session"))["error"]["code"] == "resync_required"
        for action in ("apply", "undo", "redo", "validate", "preview"):
            denied = call(NAME, dict(read(base), action=action))
            assert denied["error"]["code"] == "permission" and "plugin" not in denied
        for args in ({"limit": 0}, {"limit": 65}, {"steps": [box]}, {"filter": {"topics": ["invalid"]}}):
            assert call(NAME, read(base, **args))["error"]["code"] == "plugin_arguments"
        assert observe(base) == accepted
    if bound:
        assert execute_cli([cli, "run", "--workbench", *command], read(base), env=env) == accepted


@pytest.mark.parametrize("bound", [False, True])
def test_plugin_and_drawing_context_keys_filter_without_exposing_data(request, bound):
    flags, env = bound_flags(request, bound)
    command = ["--plugin", info(), "--command", NAME]
    with connect(*flags, "--plugin", info(), "--compact", env=env) as call:
        schema = call("formo_describe", {"command": NAME})["inputSchema"]
        props = schema["$defs"]["EventDependencies"]["properties"]
        assert props["active_layer"]["type"] == "boolean"
        for field in ("document_data", "resource_libraries"):
            assert props[field]["maxItems"] == 256
        start = call(body=recipe("query"))["revision"]
        history = []

        def head():
            return history[-1]["revision"] if history else start

        def change(*steps, action="apply"):
            reply = call(body=recipe(action, list(steps), head()))
            assert reply["ok"], reply.get("error")
            event, = reply["events"]
            history.append(event)

        def watch(keys, indices, *, since=start, limit=64, **filters):
            args = read(since, limit=limit, filter={"affected": keys, **filters})
            reply = call(NAME, args)
            assert reply["ok"] and not reply["events"] and reply["revision"] == head(), reply.get("error")
            raw = call(body=recipe("query", [{"op": "changes_since", **args["arguments"]}], head()))
            assert {k: v for k, v in reply.items() if k != "plugin"} == raw
            page, = reply["results"]
            assert page["items"] == [history[i] for i in indices]
            if indices:
                assert reply["plugin"]["data"]["transactions"] == len(indices)
                assert reply["plugin"]["source_revision"] == head()
            else:
                assert "plugin" not in reply
            return page

        doc = {"document_data": [PLUGIN]}
        lib = {"resource_libraries": [PLUGIN]}
        drawing = {"active_layer": True}
        combined = {**doc, **lib, **drawing}
        record = put({"record_field": "only in document"})
        assets = store(resource(MAT, b"only in resource"))
        layer = {"op": "activate_layer", "name": "Joinery"}
        change({"op": "define_layer", "name": "Joinery"}, put({"x": 1}, PLUGIN + ".other"))
        for action, steps in (("preview", [record, assets, layer]),
                              ("apply", [record, assets, layer, {"op": "get", "target": {"id": "lost"}}])):
            answer = call(body=recipe(action, steps, head()))
            assert answer["ok"] == (action == "preview") and not answer["events"]
            assert watch(combined, [])["next"] == head()
        change(record)
        change(assets)
        change(put({"record_field": "second"}), store(resource(PROFILE, b"payload")), layer,
               {"op": "box", "size": [10, 20, 30]})
        change(action="undo")
        change(action="redo")
        empty = watch(combined, [], limit=1)
        assert empty["more"] and empty["next"] == history[0]["revision"]
        page = watch(combined, [1, 2, 3, 4, 5], since=empty["next"])
        assert not page["more"] and page["next"] == head()
        assert "record_field" not in str(page) and "data_base64" not in str(page)
        assert watch(doc, [1, 3, 4, 5])["items"][1]["changes"]["created"]
        watch(lib, [2, 3, 4, 5])
        watch(drawing, [3, 4, 5])
        watch({"layers": ["Joinery"]}, [0])
        watch({"document_data": [PLUGIN.upper()]}, [])
        watch(combined, [4], actions=["undo"])
        watch(combined, [3, 4, 5], topics=["objects"])
        watch({**doc, "layers": ["Joinery"]}, [0, 1, 3, 4, 5])
        watch(combined, [], since=head())
        for invalid in ({"active_layer": False}, {"document_data": [PLUGIN, PLUGIN]},
                        {"resource_libraries": ["formo.*"]}):
            result = call(NAME, read(start, filter={"affected": invalid}))
            assert result["error"]["code"] == "invalid_filter" and "plugin" not in result
        assert call(body=recipe("query"))["revision"] == head()
    if bound:
        cli, _ = binaries()
        checked = execute_cli([cli, "run", "--workbench", *command],
                              read(start, limit=64, filter={"affected": combined}), env=env)
        assert checked["ok"] and checked["results"][0] == page


@pytest.mark.parametrize("bound", [False, True])
def test_observer_distinguishes_native_guest_and_bound_history(request, bound):
    flags, env = bound_flags(request, bound)
    _, wall = binaries()
    guest = "formo.example.wall"
    entry = "bridge" if bound else "mcp"
    source = {"entry": entry} if bound else {"entry": entry, "plugin_command": guest}
    with connect(*flags, "--plugin", info(), "--plugin", wall, env=env) as call:
        base = call(body=recipe("query"))["revision"]
        write = {"action": "apply", "base": base, "arguments": GUEST}
        made = call(guest, write)
        event, = made["events"]
        assert event["source"] == source and "replay_of" not in event
        assert call(guest, write)["error"]["code"] == "conflict"
        undo = call(body=recipe("undo", base=made["revision"]))
        redo = call(body=recipe("redo", base=undo["revision"]))
        history = undo["events"] + redo["events"]
        assert len(history) == 2
        for item in history:
            assert item["source"] == {"entry": entry}
            assert item["replay_of"] == made["revision"]
        for scope, items in [
                ({"entries": [entry]}, [event, *history]),
                ({"entries": ["mcp" if bound else "bridge"]}, []),
                ({"plugin_commands": [guest]}, [] if bound else [event]),
                ({"plugin_commands": [guest], "actions": ["redo"]}, [])]:
            observed = call(NAME, read(base, filter=scope))
            assert observed["results"] == [{"kind": "changes", "items": items,
                                             "next": redo["revision"], "more": False}]
            assert bool(items) == ("plugin" in observed)
        for key, value in (("source", source), ("replay_of", base), ("plugin_command", guest)):
            forged = dict(recipe("undo", base=redo["revision"]), **{key: value})
            assert call(body=forged)["error"]["code"] == "invalid_request"
        assert call(body=recipe("query"))["revision"] == redo["revision"]


def test_cli_only_records_the_registered_command_on_plugin_edits():
    cli, wall = binaries()
    tool = "formo.example.wall"
    made = execute_cli([cli, "run", "--plugin", wall, "--command", tool],
                       {"action": "apply", "arguments": GUEST})
    assert made["events"][0]["source"] == {"entry": "cli", "plugin_command": tool}
    direct = execute_cli([cli, "run"], recipe("apply", [{"op": "box", "size": [10, 20, 30]}]))
    assert direct["events"][0]["source"] == {"entry": "cli"}


def test_desktop_model_info_observer(request_workbench):
    binary = os.environ.get("FORMO_WORKBENCH_TESTS")
    if not binary:
        pytest.skip("Set FORMO_WORKBENCH_TESTS to the desktop test executable")
    web = request_workbench
    headers = {"X-Formo-Client": "desktop"}
    state = web("/api/session?sync=1", {"kind": "new"}, **headers)
    env = {**os.environ, "FORMO_WASM_PLUGINS": info(), "FORMO_WASM_ALLOW_MODELING": "1",
           "FORMO_TEST_SESSION": state["session"], "FORMO_TEST_LOOPBACK_PORT": str(urlsplit(web.base).port),
           "FORMO_TEST_REVISION": state["revision"]}
    lifecycle = "app::python_console::events::lifecycle::tests::live_document_observer"
    run = subprocess.run([binary, "--ignored", "--exact", lifecycle], env=env, capture_output=True, timeout=60)
    assert run.returncode == 0 and b"1 passed" in run.stdout, "Desktop document lifetime replay failed"
    view = "app::python_console::events::views::tests::live_view_observer"
    run = subprocess.run([binary, "--ignored", "--exact", view], env=env, capture_output=True, timeout=60)
    assert run.returncode == 0 and b"1 passed" in run.stdout, "Desktop transient view replay failed"
    route = "/api/session/" + state["session"] + "/model"
    check = web(route, recipe("query", [{"op": "changes_since", "since": state["revision"]}]), **headers)
    assert check["revision"] == state["revision"] and not check["results"][0]["items"]
    test = "app::python_console::events::tests::live_desktop_observer"
    run = subprocess.run([binary, "--ignored", "--exact", test], env=env, capture_output=True, timeout=60)
    assert run.returncode == 0 and b"1 passed" in run.stdout, "Desktop observer replay failed"
    events = web(route, recipe("query", [{"op": "changes_since", "since": state["revision"]}]), **headers)
    page = events["results"][0]["items"]
    assert [e["action"] for e in page] == ["apply", "undo", "redo"]
    assert all(e["source"] == {"entry": "workbench"} for e in page)
    assert [e.get("replay_of") for e in page] == [None, page[0]["revision"], page[0]["revision"]]
