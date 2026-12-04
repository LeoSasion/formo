"""Summarize phase markers and coarse Windows maxima without mixing accounting layers."""
import argparse
import json
import math
from pathlib import Path
from statistics import median


def gpu_totals(ledger):
    totals = {}
    for name, row in ledger["groups"].items():
        kind, _, _ = name.partition("/")
        stage = totals.setdefault(kind, {"live_bytes": 0, "created_bytes": 0, "unknown_sizes": 0})
        stage["live_bytes"] += row["reachable_known_bytes"]
        stage["created_bytes"] += row["created_known_bytes"]
        stage["unknown_sizes"] += row["unknown_byte_size"]
    return totals


def adapter_for(samples, requested):
    readings = {}
    for sample in samples:
        for luid, rows in (sample["wddm"] or {}).items():
            if len(rows) == 1:
                row, = rows
                if row["local"]["status"] == row["nonlocal"]["status"] == 0 and row["node_runtime_100ns"]:
                    readings.setdefault(luid, {})[sample["unix_start"]] = (
                        row["pid"], row["local"]["bytes"], row["nonlocal"]["bytes"])
    valid = {luid: rows for luid, rows in readings.items() if any(local for _, local, _ in rows.values())}
    names = sorted(valid)
    if requested:
        if requested not in valid:
            raise ValueError(f"Fixed LUID {requested} has no nonzero residency and GPU work. Observed {names}")
        return requested, names
    if len(names) > 1:
        common = set.intersection(*(set(valid[name]) for name in names))
        if not common or any(len({valid[name][t] for name in names}) != 1 for t in common):
            return None, names
    chosen = max(names, key=lambda name: len(valid[name])) if names else None
    return chosen, names


def os_totals(sample, luid):
    metrics = {}
    for row in sample["processes"]:
        memory = row["memory"]
        if not memory:
            continue
        for kind in ("working_set", "private_bytes"):
            by_role = f"{row['type'].lower()}_{kind}"
            total = f"browser_tree_{kind}"
            metrics[by_role] = metrics.get(by_role, 0) + memory[kind]
            metrics[total] = metrics.get(total, 0) + memory[kind]
    selected = (sample["wddm"] or {}).get(luid, [])
    if len(selected) == 1:
        for kind in ("local", "nonlocal"):
            entry = selected[0][kind]
            if entry["status"] == 0:
                metrics[f"wddm_{kind}"] = entry["bytes"]
    return metrics


def summarize(path, requested):
    if path.is_dir():
        path /= "open-memory.json"
    trial = json.loads(path.read_bytes())
    page = trial["page"]
    stages = page["stages"]
    origin = page["time_origin"]
    geometry = stages["geometry_ready"]["detail"]
    samples = trial["os_samples"]
    luid, possible = adapter_for(samples, requested)
    scanned = [(0.5 * (row["unix_start"] + row["unix_end"]) - origin, os_totals(row, luid)) for row in samples]
    timeline = {}
    previous = 0
    phases = ("wasm_instantiated", "session_fetch", "session_headers", "session_body_available",
              "geometry_ready", "first_loaded_paint", "first_model_submit", "first_model_completed", "settled")
    for phase in sorted(phases, key=lambda name: stages[name]["at"]):
        instant = stages[phase]["at"]
        matching = [(t, row) for t, row in scanned if previous <= t < instant]
        nearest_t, nearest = min(scanned, key=lambda row: abs(row[0] - instant))
        peaks = {}
        for _, row in matching:
            for key, value in row.items():
                peaks[key] = max(peaks.get(key, 0), value)
        timeline[phase] = {
            "navigation_ms": instant, "interval": [previous, instant],
            "os_interval_count": len(matching), "os_interval_peaks": peaks,
            "os_nearest": nearest if abs(nearest_t - instant) <= 45 else {},
            "os_nearest_delta_ms": nearest_t - instant,
        }
        previous = instant
    markers = {name: {k: v for k, v in row.items() if k != "gpu"} | {"gpu_tallies": gpu_totals(row["gpu"])}
               for name, row in stages.items()}
    os_peaks = {}
    for t, row in scanned:
        if not 0 <= t <= stages["settled"]["at"]:
            continue
        for key, value in row.items():
            os_peaks[key] = max(os_peaks.get(key, 0), value)
    return {"source": str(path), "fixture_sha256": trial["fixture_sha256"], "luid": luid,
            "candidate_luids": possible, "fixed_adapter": requested is not None,
            "webgpu_adapter": stages["settled"]["gpu"]["adapter"],
            "geometry_array_capacity_bytes": sum(
                value for key, value in geometry.items() if key.endswith("_capacity_bytes")),
            "browser_peak_sampled": os_peaks, "wire_bytes": trial["wire"][0]["response_bytes"],
            "timeline": timeline, "markers": markers, "resource_timing": page["resources"],
            "settled_heap_cdp": page["cdpHeap"], "inputs": trial["inputs"]}


def stats(values):
    values = sorted(values)
    return {"n": len(values), "p50": median(values),
            "p95": values[math.ceil(.95 * len(values)) - 1], "min": values[0], "max": values[-1]}


def aggregate(runs):
    wanted = ["browser_tree_private_bytes", "renderer_private_bytes", "gpu_private_bytes", "wddm_local", "wddm_nonlocal"]
    result = {"peak_sampled": {}, "phases": {}}
    for key in wanted:
        values = [r["browser_peak_sampled"][key] for r in runs if key in r["browser_peak_sampled"]]
        if values:
            result["peak_sampled"][key] = stats(values)
    for phase in ("wasm_instantiated", "session_fetch", "session_headers", "session_body_available",
                  "geometry_ready", "first_loaded_paint", "first_model_submit", "first_model_completed", "settled"):
        group = result["phases"][phase] = {}
        for key in ("at", "wasm_bytes", "js_used_bytes", "js_total_bytes"):
            values = [r["markers"][phase][key] for r in runs if key in r["markers"][phase]]
            if values:
                group[key] = stats(values)
        for kind in ("buffer", "texture"):
            values = [r["markers"][phase]["gpu_tallies"].get(kind, {}).get("live_bytes", 0) for r in runs]
            group[f"known_webgpu_{kind}_bytes"] = stats(values)
        if phase in runs[0]["timeline"]:
            for key in wanted:
                readings = [r["timeline"][phase]["os_nearest"][key] for r in runs
                            if key in r["timeline"][phase]["os_nearest"]]
                if readings:
                    group[key] = stats(readings)
    for key in ("geometry_array_capacity_bytes", "wire_bytes"):
        result[key] = stats([r[key] for r in runs])
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--luid", type=str.upper, help="Use one verified DXGI LUID throughout all trials")
    parser.add_argument("trials", nargs="+", help="LABEL=directory or LABEL=open-memory.json")
    args = parser.parse_args()
    grouped = {}
    for trial in args.trials:
        label, _, path = trial.partition("=")
        grouped.setdefault(label, []).append(summarize(Path(path), args.luid))
    adapters = {json.dumps(run["webgpu_adapter"], sort_keys=True) for runs in grouped.values() for run in runs}
    if len(adapters) != 1 or "null" in adapters:
        raise ValueError(f"WebGPU adapter changed across trials: {adapters}")
    result = {label: {"aggregate": aggregate(runs), "runs": runs} for label, runs in grouped.items()}
    args.output.write_text(json.dumps(result, indent=2) + "\n", encoding="utf8")


if __name__ == "__main__":
    main()
