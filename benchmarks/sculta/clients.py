# SPDX-License-Identifier: GPL-3.0-or-later
"""Measure unmodified Sculta CLI and stdio MCP using generated inputs."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "reuse"))
from samples import sample, process_memory


def script(n):
    return "".join(f"wall{i} = box(4, 0.2, 3)\n" for i in range(n))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("release", type=Path)
    parser.add_argument("scratch", type=Path)
    args = parser.parse_args()
    folder = args.scratch.resolve()
    folder.mkdir(exist_ok=True, parents=True)
    suffix = ".exe" if os.name == "nt" else ""
    cli = args.release.resolve() / ("sculta" + suffix)
    mcp = args.release.resolve() / ("sculta-mcp" + suffix)
    env = {k: v for k, v in os.environ.items() if not k.startswith("SCULTA")}

    def cold(code):
        reply = subprocess.run([cli, "eval", "--json", "--no-fs", "-"], env=env,
                               cwd=folder, capture_output=True, input=code.encode(), timeout=120)
        return reply.returncode, json.loads(reply.stdout)

    def verify_cli(output):
        code, doc = output
        parts = doc.get("parts", {})
        return {"exit": code, "success": doc["ok"], "parts": len(parts),
                "exact_input": all(row["watertight"] and row["faces"] == 6 and
                                   abs(row["volume"] - 2.4) < 1e-12 for row in parts.values()),
                "approximate": doc.get("boolean_approximate")}

    bad = script(128) + "bad = box(-1, 1, 1)\n"
    for n in (1, 32, 128):
        code = script(n)
        sample(f"cli.cold.{n}", lambda _: cold(code), verify_cli)
    sample("cli.rejected", lambda _: cold(bad), verify_cli)
    with subprocess.Popen([mcp, "--root", str(folder)], env=env, cwd=folder,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as proc:
        def call(tool, args=None):
            msg = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": tool, "arguments": args or {}}}
            proc.stdin.write(json.dumps(msg, separators=(",", ":")).encode() + b"\n")
            proc.stdin.flush()
            return json.loads(proc.stdout.readline())["result"]

        def facts(result):
            text = result["content"][0]["text"]
            count = re.search(r"\bparts=(\d+)", text)
            return {"ok": not result["isError"], "parts": int(count[1]) if count else None,
                    "wall": "WT=ok NM=0 B=0 g=0 vol=2.400" in text}

        def setup():
            assert not call("tx", {"action": "reset"})["isError"]
            assert facts(call("inspect"))["parts"] == 0
            return None

        try:
            for n in (1, 32, 128):
                code = script(n)
                sample(f"mcp.eval.{n}", lambda _: call("eval", {"code": code}), facts, setup)
            sample("mcp.inspect.last", lambda _: call("inspect", {"part": "wall127"}), facts)
            sample("mcp.reject", lambda _: call("eval", {"code": bad}),
                   lambda result: [facts(result), facts(call("inspect"))], setup)

            def undo(_):
                a = call("eval", {"code": script(32)})
                b = call("tx", {"action": "undo"})
                return [a, b, call("inspect")]

            def rollback(_):
                a = call("tx", {"action": "checkpoint"})
                b = call("eval", {"code": script(32)})
                c = call("tx", {"action": "rollback"})
                return [a, b, c, call("inspect")]

            sample("mcp.eval_undo_inspect.32", undo, lambda rs: list(map(facts, rs)), setup)
            sample("mcp.checkpoint_eval_rollback_inspect.32", rollback, lambda rs: list(map(facts, rs)), setup)
            print(json.dumps({"process": "sculta-mcp", "after": process_memory(proc)}))
        finally:
            proc.stdin.close()
            assert proc.wait(15) == 0


if __name__ == "__main__":
    main()
