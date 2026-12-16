# SPDX-License-Identifier: GPL-3.0-or-later
"""Check a new native MCP snapshot per process. Never reuse an output path."""
from __future__ import annotations

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
from time import perf_counter_ns

from agent import CLI, DIMS, ENV, GUEST, ROOT, encode, pipe, recipe
from instances import digest
from samples import process_memory


def trial(path, payload, tool, count):
    assert not path.exists()
    start = perf_counter_ns()
    with pipe(True, output=path) as (call, proc):
        base = call(recipe())["revision"]
        made = call(dict(payload, base=base), tool)
        checkpoint = perf_counter_ns()
        receipt = call({"base": made["revision"]}, "save_document")
        end = perf_counter_ns()
        mem = process_memory(proc)
        assert made["ok"] and receipt["saved"] and receipt["format"] == "fm"
        assert receipt["document_id"] == made["document_id"]
        assert receipt["revision"] == made["revision"]
        ids = made["events"][0]["changes"]["created"]
        assert len(ids) == len(set(ids)) == count
        query = recipe([{"op": "measure", "target": {"id": ids[-1]}},
                        {"op": "get", "target": {"id": ids[-1]}}, {"op": "layers"}])
        before = call(query)
        assert before["revision"] == receipt["revision"]
        assert before["results"][0]["geometry"]["faces"] == (6 if count == 1 else 770)
    raw = path.read_bytes()
    assert len(raw) == receipt["bytes"]
    scene = json.loads(raw)["scene"]
    assert [g["uid"] for g in scene["groups"]] == ids
    assert len(scene["protos"]) == 1 and all(g["proto"] == 0 for g in scene["groups"])
    reopened = json.loads(subprocess.run([CLI, "run", "--open", path], input=encode(query),
                                         capture_output=True, env=ENV, check=True, timeout=30).stdout)
    assert reopened["ok"] and reopened["document_id"] != made["document_id"]
    assert reopened["results"] == before["results"]
    proof = {"objects": count, "definitions": 1, "bytes": len(raw),
             "digest": digest(scene, [scene["ifc_namespace"], *ids]), "reopened": True}
    timing = {"save": end - checkpoint, "start_apply_save": end - start}
    return proof, timing, mem, sha256(raw).hexdigest()


def execute(folder, version):
    folder.mkdir(parents=True, exist_ok=False)
    grid = json.loads((ROOT / "examples/model/column-grid.json").read_bytes())
    wall = {"action": "apply", "arguments": DIMS}
    runs = int(os.environ.get("FORMO_AUDIT_RUNS", 9))
    for tag, payload, tool, count in [("plugin_wall", wall, GUEST, 1),
                                       ("column_grid", grid, "formo_model", 5001)]:
        samples = {"save": [], "start_apply_save": []}
        for i in range(runs + 1):
            try:
                proof, timing, mem, checksum = trial(folder / f"{tag}_{i}.fm", payload, tool, count)
            except Exception as exc:
                print(json.dumps({"failure": type(exc).__name__, "sample": i, "workload": tag}), flush=True)
                raise
            if not i:
                reference = proof
                continue
            for stage, ns in timing.items():
                samples[stage].append({"ns": ns, "stable": reference == proof, "host": mem,
                                       "file_sha256": checksum, **({} if reference == proof else {"values": proof})})
        for stage, rows in samples.items():
            print(json.dumps({"case": f"{tag}.{stage}", "version": version, "calls": 1,
                              "samples": rows, "values": reference, "after": rows[-1]["host"]}), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    parser.add_argument("version")
    opts = parser.parse_args()
    execute(opts.folder, opts.version)
