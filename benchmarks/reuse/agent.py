# SPDX-License-Identifier: GPL-3.0-or-later
"""End-to-end FORMO recipes. Never print credentials or user identifiers.
Only a private benchmark session is used. Close before switching.
"""
from __future__ import annotations

from contextlib import contextmanager
from hashlib import sha256
from itertools import count
import json
import os
from pathlib import Path
import subprocess
import sys
from urllib.request import Request, ProxyHandler, build_opener

from samples import process_memory, sample

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
CLI = os.environ["FORMO_CLI"]
WASM = os.environ["FORMO_WALL_WASM"]
GUEST = "formo.example.wall"
DIMS = {"length_mm": 4000, "thickness_mm": 200, "height_mm": 3000}
MODEL = "formo_model"
ENV = {k: v for k, v in os.environ.items() if not k.startswith("FORMO_WORKBENCH_")}


def encode(msg):
    return json.dumps(msg, ensure_ascii=False, separators=(",", ":"), allow_nan=False).encode()


def report(proc, role, label):
    print(json.dumps({"process": role, "series": label, "after": process_memory(proc)}), flush=True)


def recipe(steps=(), action="query", base=None):
    return {"version": 1, "unit": "mm", "action": action, "steps": steps,
            **({"base": base} if base is not None else {})}


def walls(n):
    steps = []
    for i in range(n):
        name = f"w{i}"
        steps.extend([
            {"op": "rectangle", "as": name, "name": "Wall", "origin": [i * 5000, 0, 0], "size": [4000, 200]},
            {"op": "extrude", "target": {"ref": name}, "height": 3000},
            {"op": "measure", "target": {"ref": name}},
        ])
    return steps


def normalize(result):
    assert result["ok"], result.get("error", {}).get("code")
    ids = result["events"][0]["changes"]["created"]
    assert len(ids) == len(set(ids))
    data = []
    for item in json.loads(encode(result["results"])):
        value = item.get("object", item)
        if "id" in value:
            index = ids.index(value["id"])
            value["id"] = f"#{index}"
        if "png_base64" in value:
            value.pop("png_base64")  # Native MCP emits a dedicated image block.
        data.append(item)
    return {"objects": len(ids), "results": len(data),
            "digest": sha256(encode_sorted(data)).hexdigest()}


def encode_sorted(data):
    return json.dumps(data, ensure_ascii=False, separators=(",", ":"),
                      sort_keys=True, allow_nan=False).encode()


def cold(guest):
    args = [CLI, "run"]
    if guest:
        args.extend(["--plugin", WASM, "--command", GUEST])
    req = {"action": "apply", "arguments": DIMS} if guest else recipe(walls(1), "apply")
    return json.loads(subprocess.run(args, env=ENV, input=encode(req), capture_output=True,
                                     timeout=60, check=True).stdout)


@contextmanager
def pipe(rpc, remote_env=None, *, extra_plugins=(), output=None, document=None, removal_ids=()):
    args = ([CLI, "mcp", "--allow-modeling", "--plugin", WASM] if rpc else [CLI, "stdio"])
    for plugin in extra_plugins:
        assert rpc
        args.extend(["--plugin", plugin])
    if output is not None:
        assert rpc and not remote_env
        args.extend(["--allow-save", "--output", output])
    if document is not None:
        assert not remote_env
        args.extend(["--open", document])
    for uid in removal_ids:
        assert document is not None and not remote_env
        args.extend(["--allow-remove", uid])
    if remote_env:
        args.append("--workbench")
    env = {**ENV, **(remote_env or {})}
    with subprocess.Popen(args, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        sequence = count(1)

        def call(body, tool=MODEL):
            msg = {"jsonrpc": "2.0", "method": "tools/call", "id": next(sequence),
                   "params": {"name": tool, "arguments": body}} if rpc else body
            proc.stdin.write(encode(msg) + b"\n")
            proc.stdin.flush()
            output = json.loads(proc.stdout.readline())
            if not rpc:
                assert tool == MODEL
                return output
            assert output["id"] == msg["id"]
            record = output["result"]
            reply = record["structuredContent"]
            if reply.get("ok"):
                images = iter(item for item in record["content"] if item["type"] == "image")
                for item in reply["results"]:
                    if item["kind"] in ("render", "render_selection"):
                        item["png_base64"] = next(images)["data"]
            return reply
        try:
            yield call, proc
        finally:
            proc.stdin.close()
            if proc.wait(15) != 0:
                raise RuntimeError("Native pipe exited early")


@contextmanager
def server(launcher=None, *, heartbeat=False, document=None):
    program = launcher or ["-c", "import os; print(os.getpid(), flush=True); "
                           "from scripts.formo_workbench import main; main()"]
    args = [sys.executable, "-B", *program, "--port", "0"]
    with subprocess.Popen(args, cwd=ROOT, env=ENV, stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL) as proc:
        try:
            server_pid = int(proc.stdout.readline())
            base = proc.stdout.readline().decode("ascii").strip()
            assert base.startswith("http://127.0.0.1:")
            desktop = {"X-Formo-Client": "desktop", "Content-Type": "application/json"}
            opener = build_opener(ProxyHandler({}))

            def send(tail, data, headers=desktop):
                req = Request(base + tail, headers=headers, data=None if data is None else encode(data))
                with opener.open(req, timeout=60) as response:
                    return json.load(response)

            if document is None:
                doc = send("/api/session?sync=1", {"kind": "new"})
            else:
                req = Request(base + "/api/session/open?name=sample.fm&sync=3",
                              headers={**desktop, "Content-Type": "application/octet-stream"},
                              data=document.read_bytes())
                with opener.open(req, timeout=60) as response:
                    doc = json.load(response)
            uri = "/api/session/" + doc["session"]
            bridge = send(uri + "/workbench-bridge",
                          {"action": "start", "can_model": True, "allow_modeling": True})
            env = {"FORMO_WORKBENCH_MCP_URL": base + "/api/workbench-mcp",
                   "FORMO_WORKBENCH_MCP_TOKEN": bridge["token"]}

            def call(body, tool=MODEL):
                if tool == "model-info" and body is None:
                    return send(uri + "/model-info", None)
                assert tool == MODEL
                return send(uri + "/model", body)
            try:
                def refresh():
                    status = send(uri + "/workbench-bridge",
                                  {"action": "poll", "can_model": True, "allow_modeling": True})
                    assert status["active"] and status["token"] == env["FORMO_WORKBENCH_MCP_TOKEN"]

                yield (call, server_pid, env, refresh) if heartbeat else (call, server_pid, env)
            finally:
                send(uri + "/workbench-bridge", {"action": "stop"})
        finally:
            proc.terminate()
            proc.wait(15)


def exercise(name, call, guest=False, report_child=None):
    start = call(recipe())
    assert start["ok"]
    revision = start["revision"]

    def prepare():
        return revision

    def verify(result):
        nonlocal revision
        record = normalize(result)
        ids = result["events"][0]["changes"]["created"]
        assert result["revision"] != revision
        if result["results"][-1]["kind"] == "render":
            import base64
            png = base64.b64decode(result["results"][-1]["png_base64"], validate=True)
            assert png.startswith(b"\x89PNG\r\n\x1a\n")
            record.update(png_bytes=len(png), png_digest=sha256(png).hexdigest())
        assert call(recipe(walls(1), "apply", revision))["error"]["code"] == "conflict"
        read = call(recipe([{"op": "get", "target": {"id": ids[0]}}]))
        assert read["results"][0]["object"]["id"] == ids[0]
        undo = call(recipe(action="undo", base=result["revision"]))
        assert undo["ok"] and set(undo["events"][0]["changes"]["removed"]) == set(ids)
        redo = call(recipe(action="redo", base=undo["revision"]))
        assert redo["ok"] and ids == redo["events"][0]["changes"]["created"]
        undo = call(recipe(action="undo", base=redo["revision"]))
        assert undo["ok"]
        revision = undo["revision"]
        return record

    for n in (1, 8, 32):
        steps = walls(n)
        sample(f"{name}.walls.{n}", lambda rev: call(recipe(steps, "apply", rev)), verify, prepare)
    if guest:
        sample(f"{name}.wasm.wall", lambda rev: call(
            {"action": "apply", "arguments": DIMS, "base": rev}, GUEST), verify, prepare)

    bad = walls(32) + [{"op": "rename", "target": {"ref": "missing"}, "name": "x"}]

    def rejected(answer):
        assert not answer["ok"] and not answer["events"]
        assert answer["revision"] == revision and answer["error"]["code"] == "unknown_ref"
        assert call(recipe([{"op": "list"}]))["results"][0]["total"] == 0
        return {"error_expected": "unknown_ref", "step": answer["error"]["step"], "intact": True}

    sample(f"{name}.rollback.32", lambda rev: call(recipe(bad, "apply", rev)), rejected, prepare)
    preview = walls(32)
    sample(f"{name}.preview.32", lambda _: call(recipe(preview, "preview")),
           lambda r: {"ok": r["ok"], "intact": r["revision"] == revision and not r["events"],
                      "steps": len(r["results"])})
    body = {"ref": "a"}
    cylinder = {"op": "cylinder", "radius": 1000, "height": 2000, "segments": 768, "as": "a"}
    for tag, steps in (
        ("inspection", [cylinder, {"op": "inspect", "target": body},
                        {"op": "features", "target": body}, {"op": "section", "target": body, "z": 1000},
                        {"op": "select_faces", "target": body, "by": "top"}]),
        ("step", [cylinder, {"op": "export_step", "target": body, "representation": "analytic_cylinder"}]),
        ("render", walls(1) + [{"op": "render", "target": {"ref": "w0"}, "size": 256}]),
    ):
        sample(f"{name}.{tag}", lambda rev: call(recipe(steps, "apply", rev)), verify, prepare)
    # Query a previously committed group. The guest receives a name only.
    # Compare identical outputs, including all references in the object page.
    created = call(recipe(walls(1), "apply", revision))
    uid, = created["events"][0]["changes"]["created"]
    current = created["revision"]
    target = {"ref": "item"}
    lookup = recipe([
        {"op": "find_objects", "filter": {"name": "Wall"}, "as": "item", "limit": 1},
        {"op": "measure", "target": target}, {"op": "inspect", "target": target}], base=current)

    def named(answer):
        assert answer["ok"] and not answer["events"] and answer["revision"] == current
        items, measurement, topology = answer["results"]
        assert items["total"] == 1 and items["items"][0]["id"] == uid
        assert measurement["id"] == topology["id"] == uid and topology["topology"]["watertight"]
        content = encode_sorted(answer["results"]).replace(uid.encode(), b"<group>")
        return {"digest": sha256(content).hexdigest(), "objects": 1}

    first = sample(f"{name}.named", lambda _: call(lookup), named)
    if guest:
        read = {"action": "query", "base": current, "arguments": {"name": "Wall"}}
        value = sample(f"{name}.wasm.named", lambda _: call(read, "formo.example.inspect_named"), named)
        assert value == first
    assert call(recipe(action="undo", base=current))["ok"]
    assert call(recipe([{"op": "list"}]))["results"][0]["total"] == 0
    if report_child:
        report(report_child, "native", name)


def routes(exercise, *, extra_plugins=(), heartbeat=False, document=None):
    from scripts import workbench_model_api
    from scripts.formo_workbench import Document

    for rpc in (False, True):
        with pipe(rpc, extra_plugins=extra_plugins if rpc else (), document=document) as (call, proc):
            exercise("mcp" if rpc else "stdio", call, rpc, proc)
    doc = Document(document) if document is not None else Document()
    try:
        exercise("live", lambda body: workbench_model_api.execute(doc, body, allow_edit=True))
    finally:
        doc.close()
    with server(heartbeat=heartbeat, document=document) as (http, backend, env, *ping):
        options = {"refresh": ping[0]} if ping else {}
        exercise("http", http, **options)
        report(backend, "server", "http")
        with pipe(True, env, extra_plugins=extra_plugins) as (remote, proc):
            exercise("bound", remote, True, proc, **options)
        report(backend, "server", "bound")


def main():
    sample("cli.cold", lambda _: cold(False), normalize)
    sample("cli.wasm.cold", lambda _: cold(True), normalize)
    routes(exercise)


if __name__ == "__main__":
    main()
