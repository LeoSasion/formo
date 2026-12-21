# SPDX-License-Identifier: GPL-3.0-or-later
"""Whole MCP skin-inspection sessions with a fresh, uninspected shape per observation."""

import json
from hashlib import sha256
from pathlib import Path

from agent import CLI, ENV, encode_sorted, pipe, recipe
from samples import process_memory, sample


def run(n, use_guest, history):
    active = []
    mode = "guest" if use_guest else "direct"
    series = "history" if history else "four"
    role = "formo.solid.inspect"

    def setup():
        ctx = pipe(True, extra_plugins=[ENV["FORMO_SOLIDS_WASM"]])
        call, proc = ctx.__enter__()
        active.append((ctx, proc))
        shape = {"op": "cylinder", "radius": 800, "height": 2500, "segments": n}
        result = call(recipe([shape], "apply", call(recipe())["revision"]))
        assert result["ok"]
        (uid,) = result["events"][0]["changes"]["created"]
        return call, {"id": uid}, result["revision"]

    def execute(state):
        call, target, start = state

        def read():
            if use_guest:
                return call({"action": "query", "arguments": {"targets": [target]}}, role)
            return call(recipe([{"op": "inspect_skin", "targets": [target]}]))

        try:
            head = start
            replies = [read()]
            edits = []
            for action in ("apply", "undo", "redo"):
                if history:
                    ops = (
                        [{"op": "set_height", "target": target, "height": 2600}]
                        if action == "apply"
                        else []
                    )
                    change = call(recipe(ops, action, head))
                    edits.append(change)
                    head = change["revision"]
                replies.append(read())
            return target["id"], start, replies, edits
        except BaseException:
            active.pop()[0].__exit__(None, None, None)
            raise

    def verify(value):
        uid, start, replies, edits = value
        ctx, proc = active.pop()
        try:
            print(
                json.dumps(
                    {"series": mode + "." + series, "segments": n, "process": process_memory(proc)}
                ),
                flush=True,
            )
            assert all(r["ok"] and len(r["events"]) == 1 for r in edits)
            heads = [start, *(e["revision"] for e in edits)] if history else [start] * 4
            assert len(set(heads)) == (4 if history else 1)
            rows = []
            for reply, head in zip(replies, heads, strict=True):
                assert reply["ok"] and not reply["events"] and reply["revision"] == head
                if use_guest:
                    assert not reply["results"] and reply["plugin"]["source_revision"] == head
                    data = reply["plugin"]["data"]
                    assert data["instances"] == [{"id": uid, "definition": 0, "editable": True}]
                    data["instances"][0]["id"] = "#0"
                else:
                    (data,) = reply["results"]
                    (item,) = data["instances"]
                    assert item["object"]["id"] == uid and item["handle"]["path"] == [uid]
                    item["object"]["id"] = "#0"
                    item["handle"]["path"] = ["#0"]
                    assert item["handle"]["owner"]
                    item["handle"]["owner"] = "#owner"
                assert data["definitions"] == [
                    {
                        "edges": 3 * n,
                        "faces": n + 2,
                        "boundary": [],
                        "loose": [],
                        "same_direction": [],
                        "non_manifold": [],
                        "xy_cycles": False,
                    }
                ]
                rows.append(data)
            assert rows[0] == rows[2] and rows[1] == rows[3]
            assert (rows[0] != rows[1]) == (history and not use_guest)
            return {"edits": len(edits), "queries": 4, "digest": sha256(encode_sorted(rows)).hexdigest()}
        finally:
            ctx.__exit__(None, None, None)

    try:
        return sample(
            f"mcp.{mode}.{series}.{n}", execute, verify, setup, version=ENV["FORMO_AUDIT_LABEL"]
        )
    finally:
        if active:
            active.pop()[0].__exit__(None, None, None)


def main():
    print(
        json.dumps(
            {
                Path(k).name: sha256(Path(k).read_bytes()).hexdigest()
                for k in [CLI, ENV["FORMO_SOLIDS_WASM"], ENV["FORMO_WALL_WASM"]]
            }
        )
    )
    for size in [256, 2048]:
        for use_guest in (False, True):
            for history in (False, True):
                assert "error" not in run(size, use_guest, history)


if __name__ == "__main__":
    main()
