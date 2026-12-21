# SPDX-License-Identifier: GPL-3.0-or-later
"""Whole local MCP writes. Each process receives a single-use selection."""
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import sys
from time import perf_counter_ns

from agent import CLI, ENV, ROOT, encode, pipe, recipe
from samples import process_memory


def prepare(path):
    if not path.exists():
        steps = json.loads((ROOT / "examples/model/column-grid.json").read_bytes())["steps"][:5]
        steps[0] = {"op": "box", "name": "柱", "as": "source", "size": [300, 300, 2800]}
        slab = {"op": "box", "name": "楼板", "size": [8000, 6000, 200], "origin": [0, 0, -200]}
        subprocess.run([CLI, "run", "--output", path], input=encode(recipe([slab, *steps], "apply")),
                       env=ENV, check=True, capture_output=True, timeout=60)
    original = path.read_bytes()
    groups = json.loads(original)["scene"]["groups"]
    assert len(groups) == 5002 and groups[0]["name"] == "楼板"
    assert len({g["proto"] for g in groups[1:]}) == 1 and groups[0]["proto"] != groups[1]["proto"]
    return original, [g["uid"] for g in groups]


def exercise(root, log_dir, runs):
    source = root / "columns.fm"
    original, ids = prepare(source)
    log_dir.mkdir(exist_ok=False)
    for case, index in (("placement", 2501), ("slab", 0)):
        target = ids[index]
        expected = ids[:index] + ids[index+1:]
        for trial in range(runs + 1):
            output = log_dir / f"{case}-{trial}.fm"
            row = {"case": case, "trial": trial, "warmup": trial == 0, "valid": False,
                   "bytes": len(original), "source_sha256": sha256(original).hexdigest()}
            try:
                with pipe(True, document=source, output=output, removal_ids=[target]) as (call, proc):
                    base = call(recipe())["revision"]
                    body = recipe([{"op": "remove_objects", "ids": [target]}], "apply", base)
                    row["before"] = process_memory(proc)
                    start = perf_counter_ns()
                    try:
                        reply = call(body)
                    finally:
                        row["ns"] = perf_counter_ns() - start
                    row["after"] = process_memory(proc)
                    event, = reply["events"]
                    assert reply["ok"] and event["changes"]["removed"] == [target]
                    assert event["revision"] == reply["revision"] != base
                    undo = call(recipe(action="undo", base=reply["revision"]))
                    assert undo["events"][0]["changes"]["created"] == [target]
                    redo = call(recipe(action="redo", base=undo["revision"]))
                    assert redo["events"][0]["changes"] == event["changes"]
                    assert call({"base": redo["revision"]}, "save_document")["saved"]
                data = output.read_bytes()
                assert [g["uid"] for g in json.loads(data)["scene"]["groups"]] == expected
                assert source.read_bytes() == original
                row.update(valid=True, result_sha256=sha256(data).hexdigest())
            except Exception as exc:
                row["error"] = type(exc).__name__
                raise
            finally:
                print(json.dumps(row, separators=(",", ":")), flush=True)


if __name__ == "__main__":
    directory = Path(sys.argv[1])
    directory.mkdir(exist_ok=True)
    exercise(directory, directory / sys.argv[2], int(os.environ.get("FORMO_AUDIT_RUNS", 7)))
