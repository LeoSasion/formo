# SPDX-License-Identifier: GPL-3.0-or-later
"""Resource notices are wakeups. The transaction journal owns replay."""
from contextlib import contextmanager
import json
import os
from queue import Empty, Queue
import subprocess
from threading import Thread

import pytest

from tests.test_formo_model_api import binaries, recipe
from tests.test_formo_workbench import request_workbench  # noqa: F401

URI = {"uri": "formo://model/revision"}
NOTICE = {"jsonrpc": "2.0", "method": "notifications/resources/updated", "params": URI}
BOX = {"op": "box", "size": [200, 100, 300]}


@contextmanager
def client(*flags, env=None):
    cli, _ = binaries()
    with subprocess.Popen([cli, "mcp", *flags], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, env=env) as proc:
        queue, replies = Queue(), Queue()

        def receive():
            for line in proc.stdout:
                frame = json.loads(line)
                # A bound observer can wake while another request is in flight.
                (replies if "id" in frame else queue).put(frame)

        reader = Thread(target=receive, daemon=True)
        reader.start()
        serial = 0

        def rpc(method, params=None, error=None, notification=False):
            nonlocal serial
            serial += 1
            request = {"jsonrpc": "2.0", "method": method, "params": params or {}}
            if not notification:
                request["id"] = serial
            proc.stdin.write(json.dumps(request).encode() + b"\n")
            proc.stdin.flush()
            if notification:
                return None
            output = replies.get(timeout=8)
            assert output.get("id") == serial, output
            if error is not None:
                assert output["error"]["code"] == error
            else:
                return output["result"]

        def read():
            item, = rpc("resources/read", URI)["contents"]
            assert item["uri"] == URI["uri"] and item["mimeType"] == "application/json"
            data = json.loads(item["text"])
            assert sorted(data) == ["document_id", "revision"]
            return data

        def model(body):
            return rpc("tools/call", {"name": "formo_model", "arguments": body})["structuredContent"]

        try:
            response = rpc("initialize", {"protocolVersion": "2025-06-18"})
            assert response["capabilities"]["resources"] == {"subscribe": True}
            rpc("notifications/initialized", notification=True)
            yield rpc, model, read, queue
        finally:
            proc.stdin.close()
            assert proc.wait(10) == 0
            reader.join(timeout=2)
            assert not reader.is_alive()


def test_native_resource_subscription_preserves_transaction_and_cursor():
    with client("--allow-modeling", "--compact") as (rpc, model, read, queue):
        resource, = rpc("resources/list")["resources"]
        assert resource["uri"] == URI["uri"]
        assert rpc("resources/templates/list") == {"resourceTemplates": []}
        for method in ("resources/list", "resources/templates/list"):
            rpc(method, {"cursor": "invalid"}, error=-32602)
        for method in ("read", "subscribe", "unsubscribe"):
            rpc("resources/" + method, {"uri": "file:///other.fm"}, error=-32002)
            rpc("resources/" + method, error=-32602)
        before = read()
        first = before["revision"]
        rpc("resources/subscribe", URI, notification=True)
        wrong = dict(BOX, size=[100, 0, 300])
        assert not model(recipe("apply", [BOX, wrong], first))["ok"]
        assert rpc("resources/subscribe", URI) == rpc("resources/subscribe", URI) == {}
        assert model(recipe("preview", [BOX], first))["ok"]
        assert not model(recipe("apply", [BOX, wrong], first))["ok"]
        assert read() == before and queue.empty()
        latest = first
        events = []
        for action, steps in [("apply", [BOX, dict(BOX, origin=[1000, 0, 0])]), ("undo", []), ("redo", [])]:
            reply = model(recipe(action, steps, latest))
            assert reply["ok"] and len(reply["events"]) == 1
            events += reply["events"]
            assert queue.get(timeout=3) == NOTICE
            latest = reply["revision"]
            assert read() == dict(before, revision=latest)
        page = model(recipe("query", [{"op": "changes_since", "since": first}]))
        assert page["results"][0] == {"kind": "changes", "items": events, "next": latest, "more": False}
        assert rpc("resources/unsubscribe", URI) == rpc("resources/unsubscribe", URI) == {}
        assert model(recipe("undo", base=latest))["ok"]
        assert rpc("ping") == {} and queue.empty()


def test_read_only_subscription_cannot_grant_model_access():
    with client() as (rpc, model, read, queue):
        assert rpc("resources/subscribe", URI) == {}
        old = read()
        denied = model(recipe("apply", [BOX], old["revision"]))
        assert denied["error"]["code"] == "permission" and read() == old
        assert rpc("ping") == {} and queue.empty()


def test_bound_session_receives_external_changes_without_a_pending_request(request_workbench):
    web = request_workbench
    desktop = {"X-Formo-Client": "desktop"}
    state = web("/api/session?sync=1", {"kind": "new"}, **desktop)
    path = "/api/session/" + state["session"]
    control = path + "/workbench-bridge"
    grant = web(control, {"action": "start"}, **desktop)
    env = dict(os.environ, FORMO_WORKBENCH_MCP_URL=web.base + "/api/workbench-mcp",
               FORMO_WORKBENCH_MCP_TOKEN=grant["token"])
    with client("--workbench", env=env) as (rpc, model, read, queue):
        assert rpc("resources/subscribe", URI) == {}
        old = read()
        base = old["revision"]
        assert base == state["revision"]
        assert web(path + "/model", recipe("preview", [BOX], base), **desktop)["ok"]
        assert not web(path + "/model", recipe("apply", [BOX, {"op": "get", "target": {"id": "absent"}}], base),
                       **desktop)["ok"]
        with pytest.raises(Empty):
            queue.get(timeout=.55)
        made = web(path + "/model", recipe("apply", [BOX, BOX], base), **desktop)
        assert made["ok"] and len(made["events"]) == 1
        assert queue.get(timeout=4) == NOTICE
        assert read() == dict(old, revision=made["revision"])
        step = {"op": "changes_since", "since": base, "filter": {"topics": ["geometry"]}}
        assert model(recipe("query", [step]))["results"][0]["items"] == made["events"]
        assert model(recipe("undo", base=made["revision"]))["error"]["code"] == "permission"
        assert rpc("resources/unsubscribe", URI) == {}
        undo = web(path + "/model", recipe("undo", base=made["revision"]), **desktop)
        assert undo["ok"]
        with pytest.raises(Empty):
            queue.get(timeout=.55)
        assert rpc("resources/subscribe", URI) == {}
        assert read()["revision"] == undo["revision"]
        web(control, {"action": "stop"}, **desktop)
        assert web(path + "/model", recipe("redo", base=undo["revision"]), **desktop)["ok"]
        with pytest.raises(Empty):
            queue.get(timeout=.55)
        rpc("resources/read", URI, error=-32002)
        rpc("resources/subscribe", URI, error=-32002)
        assert rpc("ping") == {}


def test_read_only_rust_observer_recovers_after_cursor_gap_and_reinitialize():
    from tests.test_formo_model_observers import NAME, info, read as observe

    with client("--allow-modeling", "--plugin", info()) as (rpc, model, read, queue):
        def activity(cursor, **options):
            return rpc("tools/call", {"name": NAME, "arguments": observe(cursor, **options)})[
                "structuredContent"]

        assert rpc("resources/subscribe", URI) == {}
        first = cursor = read()["revision"]
        history = []
        for n in range(65):
            steps = [] if n else [BOX]
            action = "apply" if not n else "undo" if n % 2 else "redo"
            changed = model(recipe(action, steps, cursor))
            assert changed["ok"] and len(changed["events"]) == 1
            assert queue.get(timeout=3) == NOTICE
            cursor = changed["revision"]
            history.append(cursor)
        assert activity(first)["error"]["code"] == "resync_required"
        page = activity(history[0], filter={"actions": ["redo"]}, limit=64)
        assert page["plugin"]["data"]["redos"] == 32
        assert [e["revision"] for e in page["results"][0]["items"]] == history[2::2]
        assert activity(history[0], filter={"actions": ["redo"]}, limit=64) == page
        latest = read()["revision"]
        assert latest == cursor and "plugin" not in activity(latest)
        assert rpc("initialize")["capabilities"]["resources"]["subscribe"]
        rpc("notifications/initialized", notification=True)
        replay = model(recipe("undo", base=latest))
        assert replay["ok"] and rpc("ping") == {} and queue.empty()
        assert rpc("resources/subscribe", URI) == {}
        assert activity(latest)["results"][0]["items"] == replay["events"]
        assert rpc("ping") == {} and queue.empty()


def test_replacing_the_document_ends_subscription_without_exposing_its_successor(request_workbench):
    web = request_workbench
    desktop = {"X-Formo-Client": "desktop"}
    state = web("/api/session?sync=1", {"kind": "new"}, **desktop)
    path = "/api/session/" + state["session"]
    control = path + "/workbench-bridge"
    grant = web(control, {"action": "start"}, **desktop)
    env = dict(os.environ, FORMO_WORKBENCH_MCP_URL=web.base + "/api/workbench-mcp",
               FORMO_WORKBENCH_MCP_TOKEN=grant["token"])
    try:
        with client("--workbench", "--compact", env=env) as (rpc, model, read, queue):
            assert rpc("resources/subscribe", URI) == {}
            old = read()
            replacement = web(path + "/command?base=" + old["revision"], {"op": "new"}, **desktop)
            web(control, {"action": "start"}, **desktop)
            assert web(path + "/model", recipe("apply", [BOX], replacement["revision"]), **desktop)["ok"]
            with pytest.raises(Empty):
                queue.get(timeout=.55)
            rpc("resources/read", URI, error=-32002)
            rpc("resources/subscribe", URI, error=-32002)
            assert not model(recipe("query"))["ok"]
            assert rpc("resources/unsubscribe", URI) == {}
    finally:
        web(control, {"action": "stop"}, **desktop)


def test_bound_writer_replays_the_whole_burst_and_rechecks_grants(request_workbench):
    web = request_workbench
    desktop = {"X-Formo-Client": "desktop"}
    state = web("/api/session?sync=1", {"kind": "new"}, **desktop)
    path = "/api/session/" + state["session"]
    control = path + "/workbench-bridge"
    grant = web(control, {"action": "start", "can_model": True, "allow_modeling": True}, **desktop)
    env = dict(os.environ, FORMO_WORKBENCH_MCP_URL=web.base + "/api/workbench-mcp",
               FORMO_WORKBENCH_MCP_TOKEN=grant["token"])
    try:
        with client("--workbench", "--allow-modeling", env=env) as (rpc, model, read, queue):
            rpc("resources/subscribe", URI)
            cursor = first = read()["revision"]
            history = []
            for action in ["apply", "undo", "redo", "undo", "redo"]:
                result = model(recipe(action, [BOX] if action == "apply" else [], cursor))
                assert result["ok"] and len(result["events"]) == 1
                cursor = result["revision"]
                history.extend(result["events"])
            assert queue.get(timeout=4) == NOTICE
            replay = model(recipe("query", [{"op": "changes_since", "since": first}]))
            assert replay["results"] == [{"kind": "changes", "items": history,
                                          "next": cursor, "more": False}]
            rpc("resources/unsubscribe", URI)
            count = 1
            while not queue.empty():
                assert queue.get_nowait() == NOTICE
                count += 1
            assert count <= len(history)
            web(control, {"action": "poll", "allow_modeling": False}, **desktop)
            rpc("resources/subscribe", URI)
            assert model(recipe("undo", base=cursor))["error"]["code"] == "permission"
            assert read()["revision"] == cursor
            with pytest.raises(Empty):
                queue.get(timeout=.55)
    finally:
        web(control, {"action": "stop"}, **desktop)
