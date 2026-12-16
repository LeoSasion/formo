# SPDX-License-Identifier: GPL-3.0-or-later
"""Compare bound MCP hosts on one private server. No credentials or model IDs in measurements."""
from __future__ import annotations

import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import subprocess
import sys
from time import perf_counter_ns

from agent import CLI, ENV, MODEL, ROOT, encode, recipe, report, server, walls
from instances import digest
from samples import sample


def trace_server(path):
    """This dedicated diagnostic process measures the real methods, without payload logging."""
    print(os.getpid(), flush=True)
    from scripts import formo_workbench as wb
    from scripts import workbench_model_api as model

    execute = model.execute
    current = {}

    def timed(key, fn, *args, **kwargs):
        t = perf_counter_ns()
        try:
            return fn(*args, **kwargs)
        finally:
            current[key] = perf_counter_ns() - t

    class Handler(wb.WorkbenchHandler):
        def handle(self):
            current.clear()
            timed("server_ns", super().handle)
            if "execute_ns" in current:
                print(json.dumps(current), file=trace, flush=True)

        def _body(self, *args, **kwargs):
            return timed("body_ns", super()._body, *args, **kwargs)

        def _bytes(self, *args, **kwargs):
            return timed("send_ns", super()._bytes, *args, **kwargs)

    # WorkbenchServer is single-threaded. Each HTTP/1.0 request uses one connection.
    model.execute = lambda *a, **kw: timed("execute_ns", execute, *a, **kw)
    wb.WorkbenchHandler = Handler
    with path.open("x", encoding="utf8") as trace:
        wb.main()


@contextmanager
def host(legacy, env, binary=CLI):
    if legacy:
        # Record the interpreter PID even with a Windows venv launcher.
        args = [sys.executable, "-B", "-c", "import os,runpy,sys; print(os.getpid(),flush=True); "
                "sys.argv=sys.argv[1:]; runpy.run_path(sys.argv[0],run_name='__main__')",
                str(ROOT / "scripts/formo_mcp.py")]
    else:
        args = [binary, "mcp", "--workbench", "--allow-modeling", "--allow-save"]
    with subprocess.Popen(args, cwd=ROOT, env={**ENV, **env}, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as proc:
        pid = int(proc.stdout.readline()) if legacy else proc.pid

        def invoke(body, tool):
            msg = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": tool, "arguments": body}}
            proc.stdin.write(encode(msg) + b"\n")
            proc.stdin.flush()
            reply = json.loads(proc.stdout.readline())["result"]
            data = reply.get("structuredContent")
            if data is None:
                data = json.loads(reply["content"][0]["text"])
            assert reply.get("isError", False) == (tool == MODEL and not data["ok"])
            return data

        try:
            yield invoke, pid
        finally:
            proc.stdin.close()
            if proc.wait(10) != 0:
                raise RuntimeError("MCP host exited early")


def exercise(label, call, refresh, expected):
    cases = [("layers", MODEL, recipe([{"op": "layers"}])),
             ("corner", MODEL, recipe(json.loads((ROOT / "examples/model/corner-walls.json").read_text(
                 encoding="utf8"))["steps"], "preview")),
             ("walls80", MODEL, recipe(walls(80), "preview"))]
    if label != "http":
        cases.extend((name, name, {}) for name in ("document_info", "query_model", "list_scenes"))
    for case, tool, body in cases:
        refresh()

        def check(data):
            if tool == MODEL:
                assert data["ok"] and not data["events"] and len(data["results"]) == len(body["steps"])
                rows = data["results"]
                if case == "corner":
                    assert [i.get("rotation_z", 0) for i in rows[-1]["items"]] == [0, 90, 90]
                    assert abs(rows[7]["gap_m"] - 2.3) < 1e-6 and abs(rows[8]["area_m2"] - .8) < 1e-6
                if case == "walls80":
                    assert len({rows[i]["object"]["id"] for i in range(0, 240, 3)}) == 80
                payload = rows
            elif tool == "document_info":
                assert data["allow_modeling"] and not data["dirty"] and not data["allow_save"]
                payload = {k: v for k, v in data.items() if k not in ("revision", "document_id")}
            else:
                payload = data
            if case in expected:
                assert data == expected[case], case
            else:
                expected[case] = data
            return {"digest": digest(payload, []), "request_bytes": len(encode(body))}

        result = sample(label + "." + case, lambda _: call(body, tool), check)
        assert "digest" in result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--trace", type=Path, help="Fresh timing file in an isolated diagnostic run")
    parser.add_argument("--previous", type=Path, help="Pair an earlier native host with FORMO_CLI")
    parser.add_argument("--reverse", action="store_true")
    args = parser.parse_args()
    diagnostic = [str(Path(__file__).resolve()), "--serve", str(args.trace.resolve())] if args.trace else None
    expected = {}
    with server(diagnostic, heartbeat=True) as (http, backend, env, refresh):
        exercise("http", http, refresh, expected)
        baseline = ("previous", False, args.previous) if args.previous else ("python", True, None)
        arms = [baseline, ("native", False, CLI)]
        for label, legacy, binary in (reversed(arms) if args.reverse else arms):
            with host(legacy, env, binary) as (call, proc):
                exercise(label, call, refresh, expected)
                report(proc, "client", label)
        report(backend, "server", "workbench")
        refresh()  # Wait for the previous request to finish logging.
    if args.trace:
        rows = args.trace.read_text("utf8").splitlines()
        assert len(rows) == 9 * (int(os.environ.get("FORMO_AUDIT_RUNS", 9)) + 1)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--serve"]:
        path = Path(sys.argv[2])
        sys.argv[1:3] = []
        trace_server(path)
    else:
        main()
