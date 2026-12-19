# SPDX-License-Identifier: GPL-3.0-or-later
"""The native save grant belongs to the host, independently of model writes."""
from contextlib import contextmanager
import json
import subprocess

import pytest

from tests.test_formo_model_api import GUEST, WALL, binaries, execute_cli, recipe
from tests.test_formo_wasm_plugins import modules


@contextmanager
def connect(*flags, **options):
    cli, _ = binaries()
    with subprocess.Popen([cli, "mcp", *flags], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          **options) as proc:
        def rpc(name="formo_model", body=None, *, method="tools/call", req_id="1", notify=False):
            params = {"name": name} if method == "tools/call" else {}
            if body is not None:
                params["arguments"] = body
            msg = {"jsonrpc": "2.0", "method": method, "params": params}
            if not notify:
                msg["id"] = req_id
            proc.stdin.write(json.dumps(msg).encode() + b"\n")
            proc.stdin.flush()
            if notify:
                return
            reply = json.loads(proc.stdout.readline())
            if "error" in reply:
                assert reply["id"] is None
                return reply
            assert reply["id"] == req_id
            if method != "tools/call":
                return reply["result"]
            result = reply["result"]
            value = result["structuredContent"]
            assert json.loads(result["content"][0]["text"]) == value
            assert result["isError"] == ("error" in value)
            return value
        try:
            yield rpc
        finally:
            proc.stdin.close()
            assert proc.wait(15) == 0


def test_startup_grants_and_tool_visibility(tmp_path):
    cli, _ = binaries()
    dest = tmp_path / "private.fm"
    flags = ["--allow-save", "--output", dest]
    for options in [
        ["--allow-save"], ["--output", dest], [*flags, "--allow-save"],
        [*flags, "--workbench"], [*flags, "--output", dest],
        ["--allow-save", "--output", dest.with_suffix(".png")],
        ["--allow-save", "--output", dest.with_suffix(".igz")],
    ]:
        out = subprocess.run([cli, "mcp", *options], input=b"", capture_output=True, timeout=10)
        assert out.returncode == 2 and not out.stdout and dest.name.encode() not in out.stderr
    for args in [[], ["--allow-modeling"]]:
        with connect(*args) as call:
            assert [x["name"] for x in call(method="tools/list")["tools"]] == ["formo_model"]
            rev = call(body=recipe("query"))["revision"]
            assert call("save_document", {"base": rev})["error"]["code"] == "permission"
    with connect(*flags) as call:
        tools = call(method="tools/list")["tools"]
        assert [x["name"] for x in tools] == ["formo_model", "save_document"]
        assert dest.name not in json.dumps(tools)
        schema = tools[1]["inputSchema"]
        assert schema["required"] == list(schema["properties"]) == ["base"]
        assert schema["additionalProperties"] is False
    assert not list(tmp_path.iterdir())


def test_save_plugin_content_with_revision_barrier_and_no_history_slot(tmp_path):
    cli, wall, inspector = modules()
    dest = tmp_path / "墙体.FM"
    with connect("--allow-modeling", "--plugin", wall, "--plugin", inspector,
                 "--allow-save", "--output", dest.name, cwd=tmp_path) as call:
        start = call(body=recipe("query"))["revision"]
        create = {"base": start, "action": "apply", "arguments": GUEST}
        made = call("formo.example.wall", create)
        uid, = made["events"][0]["changes"]["created"]
        rev = made["revision"]
        check = {"action": "query", "arguments": {"ids": [uid]}}
        result = call("formo.inspect.solids", check)
        assert result["results"][0]["topology"]["volume_m3"] == pytest.approx(2.4)
        args = {"base": rev}
        save = "save_document"
        for bad in [None, {}]:
            assert call(save, bad)["error"]["code"] == "base_required"
        for bad in [False, [], {"base": 1}, {"base": ""}, {"base": None},
                    dict(args, path="unwanted.fm"), dict(args, force=True)]:
            assert call(save, bad)["error"]["code"] == "invalid_request"
        for invalid in [None, True, 1.25, [], {}]:
            assert call(save, args, req_id=invalid)["error"]["code"] == -32600
        call(save, args, notify=True)
        assert call(save, {"base": start})["error"]["code"] == "conflict"
        assert call("formo.inspect.solids", check) == result
        assert not list(tmp_path.iterdir())
        saved = call(save, args)
        original = dest.read_bytes()
        assert saved == {"version": 1, "document_id": made["document_id"], "revision": rev,
                         "format": "fm", "bytes": len(original), "saved": True}
        assert call("formo.inspect.solids", check) == result
        undone = call(body=recipe("undo", base=rev))
        assert undone["events"][0]["changes"]["removed"] == [uid]
        assert call(save, {"base": undone["revision"]})["error"]["code"] == "already_saved"
        redo = call(body=recipe("redo", base=undone["revision"]))
        assert redo["events"][0]["changes"]["created"] == [uid]
        assert dest.read_bytes() == original and list(tmp_path.iterdir()) == [dest]
    reopened = execute_cli([cli, "run", "--open", dest, "--plugin", inspector,
                            "--command", "formo.inspect.solids"], check)
    assert reopened["document_id"] != made["document_id"]
    assert reopened["results"] == result["results"]


def test_read_only_model_save_and_protected_input(tmp_path):
    cli, _ = binaries()
    src, dst = tmp_path / "初稿.fm", tmp_path / "新稿.fm"
    execute_cli([cli, "run", "--output", src], recipe("apply", WALL))
    before = src.read_bytes()
    for output in [src, dst]:
        with connect("--open", src, "--allow-save", "--output", output) as call:
            state = call(body=recipe("query"))
            base = state["revision"]
            assert call(body=recipe("apply", WALL, base))["error"]["code"] == "permission"
            answer = call("save_document", {"base": base})
            if output == src:
                assert answer["error"]["code"] == "save_failed"
                assert src.name not in json.dumps(answer, ensure_ascii=False)
            else:
                assert answer["saved"] and dst.read_bytes() == before
            assert call(body=recipe("query")) == state and src.read_bytes() == before
    assert set(tmp_path.iterdir()) == {src, dst}


def test_failed_save_does_not_consume_grant_or_replace_a_late_file(tmp_path):
    dest = tmp_path / "later" / "part.fm"
    with connect("--allow-modeling", "--allow-save", "--output", dest) as call:
        start = call(body=recipe("query"))["revision"]
        state = call(body=recipe("apply", WALL, start))
        args = {"base": state["revision"]}
        assert call("save_document", args)["error"]["code"] == "save_failed"
        assert not dest.parent.exists()
        dest.parent.mkdir()
        assert call("save_document", args)["saved"]
        assert dest.stat().st_size > 0
    late = tmp_path / "late.fm"
    with connect("--allow-modeling", "--allow-save", "--output", late) as call:
        base = call(body=recipe("query"))["revision"]
        state = call(body=recipe("apply", WALL, base))
        late.write_bytes(b"another writer")
        assert call("save_document", {"base": state["revision"]})["error"]["code"] == "save_failed"
        assert late.read_bytes() == b"another writer"
        undo = call(body=recipe("undo", base=state["revision"]))
        assert undo["events"][0]["changes"]["removed"] == state["events"][0]["changes"]["created"]
    assert set(tmp_path.iterdir()) == {dest.parent, late}


def test_read_barrier_never_saves_a_failed_or_previewed_edit(tmp_path):
    cli, _ = binaries()
    dest = tmp_path / "preview.fm"
    with connect("--allow-modeling", "--allow-save", "--output", dest) as call:
        base = call(body=recipe("query"))["revision"]
        projected = call(body=recipe("preview", WALL, base))
        assert projected["ok"] and not projected["events"]
        failed = call(body=recipe("apply", WALL + [{"op": "get", "target": {"ref": "absent"}}], base))
        assert not failed["ok"] and not failed["events"]
        assert call("save_document", {"base": base})["saved"]
    opened = execute_cli([cli, "run", "--open", dest], recipe("query", [{"op": "list"}]))
    assert opened["results"][0]["items"] == []
