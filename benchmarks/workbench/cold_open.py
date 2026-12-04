"""Measure a fresh interpreter's first and subsequent snapshots. Times are milliseconds."""
import argparse
import hashlib
import inspect
import json
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time
from types import ModuleType

from modeling_http import ROOT, fixture


def timed(fn, *args, **kwargs):
    start = time.perf_counter_ns()
    result = fn(*args, **kwargs)
    return (time.perf_counter_ns() - start) / 1e6, result


def trial(source, copies):
    from core import _native
    from core.mesh import face_count

    path = ROOT / "scripts/formo_workbench.py"
    server = path.read_bytes() if source == "working" else Path(source).read_bytes()
    wb = ModuleType("cold_workbench")
    wb.__file__ = str(path)
    exec(compile(server, str(path), "exec"), wb.__dict__)
    _native.require()
    probe = _native._probe_hypot
    probes = []

    def measure_probe(mod):
        elapsed, formula = timed(probe, mod)
        probes.append(elapsed)
        return formula

    _native._probe_hypot = measure_probe
    row = {"server_sha256": hashlib.sha256(server).hexdigest(), "probes": probes}
    with tempfile.TemporaryDirectory() as directory:
        igz = Path(directory) / "scene.igz"
        igz.write_bytes(fixture(copies))
        row["cold_document"], doc = timed(wb.Document, igz, igz.name)
        row["cold_snapshot"], state = timed(doc.snapshot, "bench")
        groups = [g.uid for g in doc.scene.groups]
        row["groups"] = len(groups)
        row["faces"] = sum(face_count(g.mesh) for g in doc.scene.groups)
        row["hot_document"], warm = timed(wb.Document, igz, igz.name)
        row["hot_snapshot"], _ = timed(warm.snapshot, "bench")
        row["multi_snapshot"] = []
        row["three_group_faces"] = sum(face_count(g.mesh) for g in doc.scene.groups[:3])
        patch = {"changed_groups": set(groups[:3])} if "changed_groups" in inspect.signature(doc.snapshot).parameters else {}
        for _ in range(5):
            doc.command({"op": "move", "ids": groups[:3], "delta": [0, .1, 0]})
            duration, _ = timed(doc.snapshot, "bench", **patch)
            row["multi_snapshot"].append(duration)
        doc.command({"op": "move", "ids": groups, "delta": [0, 0, .1]})
        row["bulk_snapshot"], _ = timed(doc.snapshot, "bench")
        geometry = [state["mesh"][key] for key in ("triangles", "edges")]
        row["geometry_sha256"] = hashlib.sha256(json.dumps(
            geometry, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
    return row


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--trial", nargs=2, metavar=("SOURCE", "COPIES"))
    cli.add_argument("--source", action="append", metavar="NAME=FILE")
    cli.add_argument("--rounds", type=int, default=3)
    cli.add_argument("--output", type=Path)
    args = cli.parse_args()
    if args.trial:
        print(json.dumps(trial(args.trial[0], int(args.trial[1]))))
        return
    sources = dict(spec.split("=", 1) for spec in args.source)
    result = []
    for cycle in range(args.rounds):
        names = list(sources)
        offset = (cycle // 2) % len(names)
        names = names[offset:] + names[:offset]
        if cycle % 2:
            names.reverse()
        for copies in (0, 64):
            for name in names:
                proc = subprocess.run([sys.executable, __file__, "--trial", sources[name], str(copies)],
                                      check=True, capture_output=True, text=True, encoding="utf-8")
                result.append(dict(round=cycle + 1, stage=name, copies=copies, **json.loads(proc.stdout)))
        args.output.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    for copies in (0, 64):
        for name in sources:
            rows = [r for r in result if r["stage"] == name and r["copies"] == copies]
            medians = {key: round(statistics.median(r[key] for r in rows), 3)
                       for key in ("cold_snapshot", "hot_snapshot", "bulk_snapshot")}
            medians["multi_snapshot"] = round(statistics.median(
                statistics.median(row["multi_snapshot"]) for row in rows), 3)
            print(copies, name, medians, flush=True)


if __name__ == "__main__":
    main()
