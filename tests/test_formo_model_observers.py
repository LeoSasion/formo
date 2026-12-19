# SPDX-License-Identifier: GPL-3.0-or-later
"""Only committed changes reach a read-only public Rust observer."""
import os
from pathlib import Path
import subprocess
from urllib.parse import urlsplit

import pytest

from tests.test_formo_model_api import binaries, execute_cli, recipe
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
    assert [e["action"] for e in events["results"][0]["items"]] == ["apply", "undo", "redo"]
