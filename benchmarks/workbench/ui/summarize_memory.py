"""Combine complete memory trials; retain all per-process snapshots and corresponding paired load deltas."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
from statistics import median


def statistics(values):
    return {"n": len(values), "median": median(values), "min": min(values), "max": max(values)}


def metrics(stage, client):
    totals = defaultdict(int)
    for row in stage["processes"] + [dict(stage["server"], role="server")]:
        # The application process is the native comparison unit. Console helper memory is explicit.
        role = row["role"]
        scopes = [role]
        if role != "server":
            scopes.append("client_tree")
            if client=="web" and role not in ("browser","GPU","renderer"):
                scopes.append("other_browser_processes")
        for scope in scopes:
            def add(metric, value):
                totals[f"{scope}/{metric}"] += value
            for key in ("working_set", "private_bytes"):
                add(key, row[key])
            for kind, value in row["committed_va"].items():
                add(f"commit/{kind}", value)
            for sharing, kinds in row["resident_bytes"].items():
                add(f"resident/{sharing}/total",sum(kinds.values()))
                for kind, value in kinds.items():
                    add(f"resident/{sharing}/{kind}", value)
            for name, value in row["top_named_image_mapped_resident"].items():
                add(f"top_named_resident/{name}", value)
    for row in stage["wddm"]:
        for kind in ("local", "nonlocal"):
            if row[kind]["status"] != 0:
                raise ValueError(f"Unavailable {kind} WDDM sample from {row['pid']}")
            totals["wddm/" + kind] += row[kind]["bytes"]
    if client == "web":
        snap = stage["browser"]
        totals["web/wasm_linear_bytes"] = snap["wasm_linear_bytes"]
        for field, value in snap["heap"].items():
            totals["cdp/" + field] = value
        for label, row in snap["gpu"]["groups"].items():
            resource = label.split("/", 1)[0]
            for field, value in row.items():
                totals[f"webgpu/{resource}/{field}"] += value
    return dict(sorted(totals.items()))


def combine(paths):
    observations = defaultdict(lambda: defaultdict(list))
    trials = []
    for path in paths:
        trial = json.loads(path.read_text(encoding="utf8"))
        group = f"{trial['variant']}/{trial['client']}"
        values = {key: metrics(stage, trial["client"]) for key, stage in trial["phases"].items()}
        for report in trial.get("device_allocations",[]):
            phase=report["phase"]
            if phase in values:
                target=values[phase]
                target["wgpu/allocated"]=report["actual_allocated"]
                target["wgpu/reserved"]=report["reserved"]
                target["wgpu/allocation_count"]=len(report["allocations"])
                for label,size in report["allocations"]:
                    key="wgpu/by_label/"+label
                    target[key]=target.get(key,0)+size
        blank, loaded = values["blank_idle"], values["loaded_idle"]
        values["within_process_load_delta"] = {k: loaded[k] - blank[k] for k in loaded.keys() & blank.keys()}
        for phase, readings in values.items():
            for key, value in readings.items():
                observations[group][phase, key].append(value)
        trials.append({"trial": path.parent.name, **trial})
    summary = {}
    for group, readings in observations.items():
        summary[group] = {}
        for (phase, key), values in sorted(readings.items()):
            summary[group].setdefault(phase, {})[key] = statistics(values)
    return {"schema": 1, "units": "bytes except counts and time fields named otherwise",
            "method": "Each trial launches a fresh client, applies new, waits blank_idle, applies demo, waits loaded_idle. "
                      "OS snapshots start 1.65s after each phase marker. Delta is computed within one process before aggregating. "
                      "OS file caches and the driver shader cache were not cleared. Client-tree Working Set sums shared pages across processes.",
            "summary": summary, "trials": trials}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trials", type=Path, nargs="+", help="Each successful trial's memory.json")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    result = combine(args.trials)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, separators=(",", ":")), encoding="utf8")
