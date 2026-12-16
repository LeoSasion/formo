# SPDX-License-Identifier: GPL-3.0-or-later
"""Real MCP query, from encoding the call to decoding the result. One client at a time."""
import json
from hashlib import sha256
from pathlib import Path

from agent import CLI, ENV, encode_sorted, pipe, recipe
from samples import process_memory, sample


def run(n, warm):
    plugin = ENV["FORMO_SOLIDS_WASM"]
    series = "warm" if warm else "first"
    role = "formo.solid.inspect"
    clients = []
    seen = []

    def open_new():
        ctx = pipe(True, extra_plugins=[plugin])
        call, proc = ctx.__enter__()
        clients.append(ctx)
        base = call(recipe())["revision"]
        shape = {"op": "cylinder", "radius": 800, "height": 2500, "segments": n}
        result = call(recipe([shape], "apply", base))
        assert result["ok"]
        uid, = result["events"][0]["changes"]["created"]
        args = {"action": "query", "arguments": {"targets": [{"id": uid}]}}
        return call, proc, args, uid, result["revision"]

    def setup():
        if not warm or not seen:
            state = open_new()
            seen.append(state)
        return seen[-1]

    def execute(state):
        call, _, args, _, _ = state
        try:
            return call(args, role)
        except BaseException:
            clients.pop().__exit__(None, None, None)
            raise

    def check(reply):
        _, proc, _, uid, revision = seen[-1]
        try:
            print(json.dumps({"series": series, "segments": n, "process": process_memory(proc)}), flush=True)
            if not reply["ok"]:
                return {"error": reply["error"]["code"]}
            assert reply["revision"] == reply["plugin"]["source_revision"] == revision
            assert not reply["results"] and not reply["events"]
            data = reply["plugin"]["data"]
            assert data["instances"] == [{"id": uid, "definition": 0, "editable": True}]
            data["instances"][0]["id"] = "#0"
            assert data["definitions"] == [{"edges": 3*n, "faces": n+2, "boundary": [], "loose": [],
                                           "same_direction": [], "non_manifold": [], "xy_cycles": False}]
            return {"digest": sha256(encode_sorted(data)).hexdigest()}
        finally:
            if not warm:
                clients.pop().__exit__(None, None, None)

    try:
        return sample(f"mcp.{series}.{n}", execute, check, setup, version=ENV["FORMO_AUDIT_LABEL"])
    finally:
        if clients:
            clients.pop().__exit__(None, None, None)


if __name__ == "__main__":
    print(json.dumps({Path(k).name: sha256(Path(k).read_bytes()).hexdigest()
                      for k in [CLI, ENV["FORMO_SOLIDS_WASM"], ENV["FORMO_WALL_WASM"]]}))
    for size in [16, 256, 768, 1024, 2048]:
        assert run(size, False) == run(size, True)
