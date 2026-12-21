# SPDX-License-Identifier: GPL-3.0-or-later
"""The native save grant belongs to the host, independently of model writes."""
from contextlib import contextmanager
from itertools import count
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
        sequence = count(1)

        def rpc(name="formo_model", body=None, *, method="tools/call", req_id=..., notify=False):
            params = {"name": name} if method == "tools/call" else {}
            if body is not None:
                params["arguments"] = body
            msg = {"jsonrpc": "2.0", "method": method, "params": params}
            if not notify:
                if req_id is ...:
                    req_id = str(next(sequence))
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


FM_LIMIT = 64 * 1024 * 1024


def padded_fm(tmp_path, headroom=None):
    cli, _ = binaries()
    # A private pre-SDK record exercises the real quota without thousands of
    # fixtures. Only known JSON strings are padded. No user document is read.
    tiny, seed, source = [tmp_path / f"{s}.fm" for s in ("tiny", "seed", "source")]
    paint = {"op": "set_material_color", "name": "砖", "rgb": [127, 113, 67]}
    create = [*WALL, {"op": "define_material", "name": "砖", "rgb": [255, 0, 0]},
              {"op": "paint", "target": {"ref": "wall"}, "material": "砖"}]
    execute_cli([cli, "run", "--output", tiny], recipe("apply", create))
    model = json.loads(tiny.read_bytes())
    model["app_version"] = "0.6.3.2"
    scene = model["scene"]
    scene["dimension_style"] = {"decimals": 2, "units": "m", "font_size": 9,
                                "color": [45, 55, 75], "norma": "iso", "base_step_mm": 8.0,
                                "ends": "tick", "show_unit": True}
    scene["plugin_data"] = {"legacy": "_PAD_"}
    seed.write_text(json.dumps(model), encoding="utf8")
    canonical = tmp_path / "proof.fm"
    execute_cli([cli, "run", "--open", seed, "--output", canonical],
                recipe("apply", [dict(paint, rgb=[255, 0, 0])]))
    head, tail = canonical.read_bytes().split(b"_PAD_")
    limit = FM_LIMIT - (headroom(canonical) if headroom else 0)
    with source.open("xb") as out:
        out.write(head)
        remaining = limit - len(head) - len(tail)
        while remaining:
            remaining -= out.write(b"x" * min(remaining, 1024 * 1024))
        out.write(tail)
    assert source.stat().st_size == limit
    return source, scene["groups"][0]["uid"], paint


def test_native_encoded_file_limit_preserves_redo_and_existing_content(tmp_path):
    from hashlib import sha256

    cli, _ = binaries()
    source, wall_id, paint = padded_fm(tmp_path)
    dst = tmp_path / "saved.fm"

    def digest(path):
        h = sha256()
        with path.open("rb") as f:
            for data in iter(lambda: f.read(1024 * 1024), b""):
                h.update(data)
        return h.digest()

    original = digest(source)
    result = subprocess.run([cli, "run", "--open", source, "--output", dst],
                            input=json.dumps(recipe("apply", [paint])).encode(),
                            capture_output=True, timeout=60)
    assert result.returncode and not dst.exists()
    assert json.loads(result.stdout)["error"]["code"] == "fm_size"
    with connect("--open", source, "--allow-modeling", "--allow-save", "--output", dst) as call:
        query = recipe("query", [{"op": "materials"}, {"op": "list"}])
        initial = call(body=query)
        shorter = {"op": "rename", "name": "A", "target": {"id": wall_id}}
        made = call(body=recipe("apply", [shorter], initial["revision"]))
        assert made["ok"]
        undo = call(body=recipe("undo", base=made["revision"]))
        before = call(body=query)
        assert undo["ok"] and before["results"] == initial["results"]
        for action in ("validate", "preview", "apply"):
            failed = call(body=recipe(action, [paint], before["revision"]))
            assert failed["error"]["code"] == "fm_size"
            assert not failed["events"] and not failed["results"] and call(body=query) == before
        redo = call(body=recipe("redo", base=before["revision"]))
        assert redo["ok"] and call(body=query)["results"][1]["items"][0]["name"] == "A"
        restored = call(body=recipe("undo", base=redo["revision"]))
        saved = call("save_document", {"base": restored["revision"]})
        assert saved["saved"] and saved["bytes"] == FM_LIMIT
    assert digest(source) == digest(dst) == original
    assert execute_cli([cli, "run", "--open", dst], query)["results"] == initial["results"]


def test_native_preflight_charges_full_ids_for_children_anchors_and_record_links(tmp_path):
    cli, _ = binaries()
    ref = {"ref": "post"}
    create = [
        {"op": "box", "as": "post", "name": "AB", "size": [300, 400, 3000]},
        {"op": "make_component", "target": ref},
        {"op": "place_assembly", "name": "frame", "children": [
            {"op": "instance", "target": ref, "name": "post instance", "origin": [2000, 0, 0]}]},
        {"op": "add_dimension", "target": ref,
         "binding": {"kind": "span", "axis": "z"}, "offset": [500, 0, 0]},
        {"op": "set_document_data", "plugin": "test.capacity", "value": "preview:0",
         "schema": {"to": {"version": 1, "objects": [ref]}}},
    ]

    def one_byte_short(seed):
        full = tmp_path / "full.fm"
        execute_cli([cli, "run", "--open", seed, "--output", full], recipe("apply", create))
        return full.stat().st_size - seed.stat().st_size - 1

    source, _, _ = padded_fm(tmp_path, one_byte_short)
    dst = tmp_path / "result.fm"
    with connect("--open", source, "--allow-modeling", "--allow-save", "--output", dst) as call:
        before = call(body=recipe("query", [{"op": "list"}]))
        for action in ("validate", "preview", "apply"):
            reply = call(body=recipe(action, create, before["revision"]))
            assert reply.get("error", {}).get("code") == "fm_size", reply
            assert not reply["events"] and reply["revision"] == before["revision"]
        # The literal preview:0 in user data must not be counted as an ID.
        create[0]["name"] = "A"
        for action in ("validate", "preview", "apply"):
            reply = call(body=recipe(action, create, before["revision"]))
            assert reply["ok"], reply
            if action == "preview":
                assert reply["results"][0]["object"]["id"] == "preview:0"
        saved = call("save_document", {"base": reply["revision"]})
        assert saved["saved"] and saved["bytes"] == FM_LIMIT
    assert execute_cli([cli, "run", "--open", dst], recipe("query"))["ok"]
