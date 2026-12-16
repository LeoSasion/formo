# SPDX-License-Identifier: GPL-3.0-or-later
"""Measure only a controlled rejection. Do not credit it as a saved file."""
import argparse
import json
import os
from pathlib import Path
from time import perf_counter_ns

from agent import pipe, recipe
from samples import process_memory


def trial(path):
    assert not path.exists()
    with pipe(True, output=path) as (call, proc):
        rev = call(recipe())["revision"]
        for n in range(48):
            items = [{"op": "cylinder", "radius": 550, "height": 1200, "origin": [i*1200, n*1800, 0],
                      "segments": 2048, "name": "植被"} for i in range(4)]
            made = call(recipe(items, "apply", rev))
            assert made["ok"] and len(made["events"][0]["changes"]["created"]) == 4
            rev = made["revision"]
        before = process_memory(proc)
        start = perf_counter_ns()
        reply = call({"base": rev}, "save_document")
        elapsed = perf_counter_ns() - start
        after = process_memory(proc)
        assert reply["error"]["code"] == "limit" and not path.exists()
        assert call(recipe())["revision"] == rev
        undo = call(recipe(action="undo", base=rev))
        redo = call(recipe(action="redo", base=undo["revision"]))
        assert redo["events"][0]["changes"]["created"] == made["events"][0]["changes"]["created"]
        assert not list(path.parent.iterdir())
    return {"ns": elapsed, "stable": True, "before": before, "host": after}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("dest", type=Path)
    parser.add_argument("version")
    opts = parser.parse_args()
    opts.dest.mkdir(parents=True, exist_ok=False)
    rows = []
    for i in range(int(os.environ.get("FORMO_AUDIT_RUNS", 9)) + 1):
        try:
            result = trial(opts.dest / f"{i}.fm")
        except Exception as exc:
            print(json.dumps({"failure": type(exc).__name__, "sample": i, "prior": rows}), flush=True)
            raise
        if i:
            rows.append(result)
    print(json.dumps({"case": "oversize.reject", "calls": 1, "version": opts.version,
                      "values": {"error": "limit", "objects": 192, "segments": 2048, "published": False},
                      "samples": rows, "after": rows[-1]["host"]}), flush=True)
