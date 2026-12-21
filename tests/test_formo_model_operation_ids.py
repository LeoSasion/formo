# SPDX-License-Identifier: GPL-3.0-or-later
"""Retries must not reapply an edit or expose saved replies to a new caller."""

import json
import pytest

from formats import igz
from scripts.formo_workbench import Document
from scripts.workbench_model_api import execute
from tests.test_formo_model_api import WALL, GUEST, binaries, document, recipe  # noqa: F401
from tests.test_formo_model_bundles import item, MAT, store
from tests.test_formo_model_events import poll, query
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import bound_flags, FILL, GOOD, INSPECT, fill, inspect
from tests.test_formo_workbench import request_workbench  # noqa: F401


def keyed(body, i=1):
    return {**body, "operation_id": f"{i:032x}"}


def duplicate(result, committed, now):
    assert not result["ok"] and result["error"]["code"] == "operation_used", result.get("error")
    assert result["operation_revision"] == committed and result["revision"] == now
    assert result["results"] == result["events"] == []
    assert "plugin" not in result and "operation_id" not in result


@pytest.mark.parametrize("bound", [False, True])
def test_apply_undo_redo_and_a_changed_request_cannot_repeat_an_id(request, bound):
    flags, env = bound_flags(request, bound)
    with connect(*flags, env=env) as call:
        start = call(body=recipe("query"))["revision"]
        body = keyed(recipe("apply", WALL, start))
        for action in ("query", "preview", "validate"):
            check = call(body=keyed(recipe(action, [] if action == "query" else WALL, start)))
            assert check["ok"] and check["revision"] == start and not check["events"]
        made = call(body=body)
        assert made["ok"] and len(made["events"]) == 1
        rev = made["revision"]
        duplicate(call(body=body), rev, rev)
        duplicate(call(body=keyed(recipe("apply", [GOOD], rev))), rev, rev)
        assert call(body=recipe("apply", WALL, start))["error"]["code"] == "conflict"
        undo = keyed(recipe("undo", base=rev), 2)
        back = call(body=undo)
        assert back["ok"] and back["events"][0]["replay_of"] == rev
        duplicate(call(body=undo), back["revision"], back["revision"])
        duplicate(call(body=keyed(recipe("apply", WALL, back["revision"]))), rev, back["revision"])
        redo = keyed(recipe("redo", base=back["revision"]), 3)
        after = call(body=redo)
        assert after["ok"] and after["events"][0]["replay_of"] == rev
        duplicate(call(body=redo), after["revision"], after["revision"])
        duplicate(call(body=keyed(recipe("query"))), rev, after["revision"])
        page = call(body=query(start))
        assert page["results"][0]["items"] == made["events"] + back["events"] + after["events"]
        assert body["operation_id"] not in json.dumps(page)
        groups = call(body=recipe("query", [{"op": "list"}]))
        assert len(groups["results"][0]["items"]) == 1


@pytest.mark.parametrize("bound", [False, True])
def test_extension_retries_stop_before_the_guest_can_recalculate_on_a_changed_document(request, bound):
    flags, env = bound_flags(request, bound)
    with connect(*flags, env=env) as call:
        initial = call(body=recipe("query"))["revision"]
        made = call(body=recipe("apply", [GOOD], initial))
        ids = made["events"][0]["changes"]["created"]
        args = keyed(fill(ids, "apply", made["revision"]))
        answer = call(FILL, args)
        assert answer["ok"] and "plugin" in answer
        rev = answer["revision"]
        # The wire is already filled. Re-running the analysis would now fail.
        duplicate(call(FILL, args), rev, rev)
        duplicate(call(FILL, dict(args, base=rev)), rev, rev)
        duplicate(call(body=keyed(recipe("undo", base=rev))), rev, rev)
        assert call(INSPECT, inspect(ids))["ok"]
        logged = call(body=query(initial))
        assert logged["results"][0]["items"] == made["events"] + answer["events"]


def test_a_reconnected_mcp_client_can_recover_a_lost_workbench_receipt(request):
    flags, env = bound_flags(request, True)
    with connect(*flags, env=env) as call:
        start = call(body=recipe("query"))["revision"]
        original = keyed(recipe("apply", WALL, start))
        # Discard all publication data. The next connection knows only the original request.
        call(body=original, req_id="original")
    with connect(*[flag for flag in flags if flag != "--allow-modeling"], env=env) as readonly:
        assert readonly(body=recipe("query"))["ok"]
        for body in [keyed(recipe("query")), original]:
            denied = readonly(body=body)
            assert denied["error"]["code"] == "permission" and "operation_revision" not in denied
    with connect(*flags, env=env) as retry:
        result = retry(body=original, req_id="retry")
        rev = result["operation_revision"]
        duplicate(result, rev, rev)
        (event,) = retry(body=query(start))["results"][0]["items"]
        assert event["revision"] == rev and len(event["changes"]["created"]) == 1
        undone = retry(body=recipe("undo", base=rev))
        assert undone["ok"] and undone["events"][0]["replay_of"] == rev
        assert not retry(body=recipe("query", [{"op": "list"}]))["results"][0]["items"]
        duplicate(retry(body=original), rev, undone["revision"])


@pytest.mark.parametrize("compact", [False, True])
def test_simple_wasm_plan_and_model_share_document_receipts_and_discovery(compact):
    _, guest = binaries()
    flags = ["--allow-modeling", "--plugin", guest]
    if compact:
        flags.append("--compact")
    with connect(*flags) as call:
        tools = {tool["name"]: tool for tool in call(method="tools/list")["tools"]}
        for name in ["formo_model", "formo.example.wall"]:
            schema = tools[name]["inputSchema"]
            assert "operation_id" not in schema["required"]
            field = schema["properties"]["operation_id"]
            assert field["type"] == "string" and field["pattern"] == "^[0-9a-f]{32}$"
            if not compact:
                assert "operation_revision" in tools[name]["outputSchema"]["properties"]
        start = call(body=recipe("query"))["revision"]
        args = keyed({"action": "apply", "base": start, "arguments": GUEST})
        for invalid in (None, 17, "G" * 32):
            for method, body in [
                ("formo_model", recipe("apply", WALL, start)),
                ("formo.example.wall", args),
            ]:
                failed = call(method, dict(body, operation_id=invalid))
                assert not failed["ok"] and failed["revision"] == start
        assert not call("formo.example.wall", dict(args, action="preview"))["ok"]
        assert not call("formo.example.wall", dict(args, arguments=keyed(GUEST)))["ok"]
        answer = call("formo.example.wall", args)
        assert answer["ok"]
        rev = answer["revision"]
        duplicate(call("formo.example.wall", args), rev, rev)
        duplicate(call(body=keyed(recipe("apply", WALL, rev))), rev, rev)
        assert call(body=query(start))["results"][0]["items"] == answer["events"]


def test_only_published_transactions_reserve_ids_even_after_a_late_failure(
    document, monkeypatch, tmp_path
):
    def send(body, allow=True):
        return execute(document, body, allow_edit=allow)

    start = document.revision
    request = keyed(recipe("apply", WALL, start))
    for malformed in [None, "", "f" * 31, "A" * 32, "~" * 32, "1" * 33, "２" * 32, "0" * 31 + "\n", 42]:
        error = send(dict(request, operation_id=malformed))
        assert not error["ok"] and error["revision"] == start
        assert not error["events"] and "operation_revision" not in error
    assert send(request, False)["error"]["code"] == "permission"
    assert not send(keyed(recipe("apply", [*WALL, {"op": "get", "target": {"id": "missing"}}], start)))[
        "ok"
    ]
    assert not send(keyed(recipe("undo", base=start)))["ok"]

    def reject():
        raise ValueError("fail just before handing back the published patch")

    with monkeypatch.context() as m:
        m.setattr(document.history, "_rebind_dimensions", reject)
        failed = send(request)
    assert failed["error"]["code"] == "commit" and failed["revision"] == start and not failed["events"]
    assert poll(document, start)["results"][0]["items"] == []
    made = send(request)
    assert made["ok"] and len(document.scene.groups) == 1
    rev = made["revision"]
    duplicate(execute(document, request, allow_edit=True, owner="other-entry"), rev, rev)
    for body in (request, keyed(recipe("query"))):
        denied = send(body, False)
        assert denied["error"]["code"] == "permission" and "operation_revision" not in denied
    path = tmp_path / "operation.fm"
    igz.save_scene(document.scene, path)
    assert request["operation_id"].encode() not in path.read_bytes()
    opened = Document(path)
    try:
        stale = execute(opened, request, allow_edit=True)
        assert stale["error"]["code"] == "conflict" and "operation_revision" not in stale
        assert execute(opened, keyed(recipe("query")), allow_edit=True)["ok"]
    finally:
        opened.close()


def test_fully_skipped_import_does_not_consume_the_key(document):
    def send(steps, i):
        return execute(document, keyed(recipe("apply", steps, document.revision), i), allow_edit=True)

    row = store(item(MAT, b"sample"))
    first = send([row], 1)
    assert first["ok"] and first["events"]
    skipped = send([row], 2)
    assert skipped["ok"] and not skipped["events"] and skipped["revision"] == first["revision"]
    created = send(WALL, 2)
    assert created["ok"] and len(document.scene.groups) == 1
    duplicate(send(WALL, 2), created["revision"], created["revision"])


def test_receipts_are_bounded_independently_of_the_replay_pages(document):
    def send(body):
        return execute(document, body, allow_edit=True)

    start = document.revision
    original = keyed(recipe("apply", [GOOD], start))
    rev = send(original)["revision"]
    for _ in range(65):
        assert send(recipe("apply", [GOOD], document.revision))["ok"]
    assert poll(document, start)["error"]["code"] == "resync_required"
    duplicate(send(original), rev, document.revision)
    for i in range(2, 65):
        assert send(keyed(recipe("apply", [GOOD], document.revision), i))["ok"]
    duplicate(send(original), rev, document.revision)
    assert send(keyed(recipe("apply", [GOOD], document.revision), 65))["ok"]
    # Missing evidence never makes an outdated base writable.
    stale = send(original)
    assert stale["error"]["code"] == "conflict" and "operation_revision" not in stale
