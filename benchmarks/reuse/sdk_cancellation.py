# SPDX-License-Identifier: GPL-3.0-or-later
"""Replay one native MCP client. Report complete requests, never stage minima."""
from itertools import count
import json
import subprocess
import sys
from time import sleep

from agent import CLI, ENV, MODEL, encode, recipe, report
from samples import sample


GRID = [
    {"op": "box", "as": "post", "size": [180, 180, 3100]},
    {"op": "make_component", "target": {"ref": "post"}},
    {"op": "place_instances", "target": {"ref": "post"},
     "grid": {"origin": [300, 0, 0], "counts": [8191, 1, 1], "spacing": [300, 0, 0]}},
]


def frame(method, params, serial=None):
    item = {"jsonrpc": "2.0", "method": method, "params": params}
    if serial is not None:
        item["id"] = serial
    return encode(item) + b"\n"


def measure(delay):
    sequence = count(1)
    with subprocess.Popen([CLI, "mcp", "--allow-modeling"], env=ENV, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE) as proc:
        def send(data):
            proc.stdin.write(data)
            proc.stdin.flush()

        def model(body):
            ident = next(sequence)
            send(frame("tools/call", {"name": MODEL, "arguments": body}, ident))
            response = json.loads(proc.stdout.readline())
            assert response["id"] == ident
            result = response["result"]["structuredContent"]
            assert result["ok"], result.get("error")
            return result

        def setup():
            base = model(recipe())["revision"]
            tool, ping = next(sequence), next(sequence)
            request = frame("tools/call", {"name": MODEL, "arguments": recipe(GRID, "apply", base)}, tool)
            stop = frame("notifications/cancelled", {"requestId": tool}) if delay is not None else b""
            return base, tool, ping, request, stop + frame("ping", {}, ping)

        def run(state):
            base, tool, ping, request, last = state
            if delay:
                send(request)
                sleep(delay / 1000)
                send(last)
            else:
                send(request + last)
            first = json.loads(proc.stdout.readline())
            done = first["id"] == tool
            barrier = json.loads(proc.stdout.readline()) if done else first
            assert barrier == {"jsonrpc": "2.0", "id": ping, "result": {}}
            return base, first["result"]["structuredContent"] if done else None

        def verify(pair):
            base, result = pair
            page, listing = (model(recipe([{"op": "changes_since", "since": base}]))["results"][0],
                             model(recipe([{"op": "list", "limit": 1}]))["results"][0])
            if result is None:
                assert not page["items"] and page["next"] == base and listing["total"] == 0
                return {"cancelled": True, "created": 0, "events": 0}
            assert result["ok"] and page["items"] == result["events"] and len(page["items"]) == 1
            ids = page["items"][0]["changes"]["created"]
            assert page["next"] == result["revision"] and len(ids) == len(set(ids)) == listing["total"] == 8192
            undo = model(recipe([], "undo", result["revision"]))
            assert undo["events"][0]["changes"]["removed"] == ids
            return {"cancelled": False, "created": len(ids), "events": 1}

        try:
            name = "commit" if delay is None else f"cancel_{delay}ms"
            result = sample("mcp.grid." + name, run, verify, setup)
            assert "error" not in result
            report(proc, "native", name)
        finally:
            proc.stdin.close()
            assert proc.wait(timeout=8) == 0


if __name__ == "__main__":
    measure(None)
    if "--control" in sys.argv:
        for ms in (0, 1, 3):
            measure(ms)
