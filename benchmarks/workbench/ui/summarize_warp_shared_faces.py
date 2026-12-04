"""Analyze and archive WARP shared-face and swapchain timing comparisons."""

import argparse
from collections import Counter
from hashlib import sha256
import json
from math import ceil, isfinite
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory
from zipfile import ZIP_DEFLATED, ZipFile

from scene_scale_run import check_trace, desktop_result, fingerprint


EDITIONS = ("base", "prototype")
ADAPTER = "Microsoft Basic Render Driver"
POINTER_INPUTS = 120
METRICS = (
    "input_to_paint_callback_ms",
    "frame_interval_ms",
    "eframe_cpu_ms",
    "paint_callback_cpu_ms",
    "prepare_cpu_ms",
    "constructor_ms",
    "face_query_ms",
)
SURFACE_METRICS = ("surface_acquire_ms", "previous_queue_submit_ms", "previous_present_ms")
CALLBACK_WITHOUT_ACQUIRE_MS = "callback_without_surface_acquire_ms"
TRIAL_FILES = (
    "result.json", "client.log", "resources.csv", "sampler.log",
    "server-build.json", "server-wire.jsonl", "server.log", "ready.txt",
)
REPLAY_FILES = (
    "prepare_surface_diagnosis.py", "run_surface_diagnosis.py",
    "prepare_surface_frame_latency.py", "run_surface_frame_latency.py",
    "surface-probe.patch", "source-sha256.json", "run-info.json",
)
PROBE_FILES = (
    "scene_scale_pair.py", "scene_scale_run.py", "scene_scale_build.py",
    "scene_scale_fixture.py", "scene_scale_trace.rs",
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read_json(path):
    return json.loads(path.read_bytes())


def scores(samples):
    ordered = sorted(samples)
    return {
        "n": len(ordered),
        "p50": ordered[ceil(len(ordered) * .50) - 1],
        "p95": ordered[ceil(len(ordered) * .95) - 1],
    }


def callback_without_acquire(raw):
    return [callback - acquire for callback, acquire in
            zip(raw["input_to_paint_callback_ms"], raw["surface_acquire_ms"], strict=True)]


def read_trial(directory, manifest, pair, expected_shared, metrics):
    result = read_json(directory / "result.json")
    require(result["status"] == "ok" and result["client"] == "desktop", f"Incomplete desktop trial: {directory}")
    require(result["fixture"] == manifest["fixture"], f"Fixture changed: {directory}")
    core = result["server_build"]["formo_core_source_hash"]
    require(core == manifest["formo_core_source_hash"], f"Native core changed: {directory}")
    check_trace(result, manifest["fixture"])
    require(result["wire_session_response_bytes"] == pair["wire_session_response_bytes"], f"Wire size changed: {directory}")

    trace = result["client_trace"]["result"]
    adapter = trace["adapter"]
    require((adapter["name"], adapter["backend"], adapter["device_type"]) == (ADAPTER, "Dx12", "Cpu"),
            f"Expected a WARP adapter: {directory}")
    hover = trace["hover"]
    require(hover["pointer_inputs"] == hover["geometry_prepare_checks"] == hover["same_snapshot_prepare_hits"] == POINTER_INPUTS,
            f"Expected {POINTER_INPUTS} same-snapshot prepares: {directory}")
    require(hover["drawbuffer_upload_bytes"] == 0, f"Unexpected steady-state geometry upload: {directory}")
    require(hover.get("shared_face_prepares") == expected_shared,
            f"Expected {expected_shared} shared-face prepares in {directory}, got {hover.get('shared_face_prepares')}.")
    raw = {key: hover["raw"][key] for key in metrics if key != CALLBACK_WITHOUT_ACQUIRE_MS}
    if CALLBACK_WITHOUT_ACQUIRE_MS in metrics:
        raw[CALLBACK_WITHOUT_ACQUIRE_MS] = callback_without_acquire(raw)
    for key, samples in raw.items():
        require(all(isfinite(x) and x >= 0 for x in samples) and
                (len(samples) >= POINTER_INPUTS if key == "face_query_ms" else len(samples) == POINTER_INPUTS),
                f"Invalid {key} input series: {directory}")
    resources = result.get("client_process_peaks_by_phase") or {}
    return {
        "raw": f"{directory.name}/result.json",
        "adapter": adapter,
        "pointer_inputs": hover["pointer_inputs"],
        "face_hits": hover["face_hits"],
        "shared_face_prepares": hover["shared_face_prepares"],
        "first_buffer_bytes": trace["first_geometry_drawbuffer_bytes"],
        "hover_buffer_bytes": hover["drawbuffer_upload_bytes"],
        "app_to_first_geometry_callback_ms": trace["first_geometry_paint_ms_from_app"],
        "idle_working_set_bytes": resources.get("loaded_idle", {}).get("working_set_bytes"),
        "metrics": {key: scores(samples) for key, samples in raw.items()},
    }, raw


def compare_metrics(rows, pooled, metrics):
    results = {}
    for key in metrics:
        deltas = [row["candidate_minus_control_p95_ms"][key] for row in rows]
        p50_deltas = [row["trials"]["prototype"]["metrics"][key]["p50"] - row["trials"]["base"]["metrics"][key]["p50"]
                      for row in rows]
        control = [row["trials"]["base"]["metrics"][key]["p95"] for row in rows]
        relative = [delta / base * 100 for delta, base in zip(deltas, control) if base > 0]
        directions = Counter("slower" if d > 0 else "faster" if d < 0 else "tied" for d in deltas)
        results[key] = {
            "paired_p50_delta_median_ms": median(p50_deltas),
            "paired_p50_delta_range_ms": [min(p50_deltas), max(p50_deltas)],
            "paired_p95_delta_median_ms": median(deltas),
            "paired_p95_delta_range_ms": [min(deltas), max(deltas)],
            "paired_p95_delta_median_pct_of_control": median(relative) if relative else None,
            "pair_directions": {name: directions[name] for name in ("slower", "faster", "tied")},
            "paired_p95_delta_by_order_ms": {
                order: [delta for row, delta in zip(rows, deltas) if row["order"][0] == first]
                for order, first in zip(("AB", "BA"), EDITIONS)
            },
            "pooled_descriptive": {name: scores(pooled[name][key]) for name in EDITIONS},
        }
    return results


def analyze_series(root, expected_pairs, expected_shared, metrics=METRICS):
    manifest = read_json(root / "manifest.json")
    fixture = manifest["fixture"]
    require((fixture["case"], fixture["scale"], manifest["kind"], manifest["adapter"]) ==
            ("shared", 10_000, "desktop", ADAPTER), f"Expected the 10,000-instance WARP desktop workload: {root}")
    require(fingerprint(root / "fixture.igz") == fixture["sha256"], f"Wrong fixture bytes: {root}")
    require(len(manifest["pairs"]) == expected_pairs, f"Expected {expected_pairs} complete pairs: {root}")
    files = [root / "manifest.json", root / "fixture.igz"]
    files.extend(root / name for name in REPLAY_FILES if (root / name).is_file())
    run_info_path = root / "run-info.json"
    run_info = read_json(run_info_path) if run_info_path.is_file() else None
    rows = []
    pooled = {name: {metric: [] for metric in metrics} for name in EDITIONS}
    for pair_id, pair in enumerate(manifest["pairs"], 1):
        order = list(EDITIONS if pair_id % 2 else reversed(EDITIONS))
        require(pair["pair"] == pair_id and pair["order"] == order, f"Unexpected order in pair {pair_id}: {root}")
        row = {**pair, "trials": {}}
        for name in order:
            directory = root / f"{pair_id:02d}-{name}"
            trace, raw = read_trial(directory, manifest, pair, expected_shared[name], metrics)
            row["trials"][name] = trace
            files.extend(directory / file for file in TRIAL_FILES if (directory / file).is_file())
            for metric, samples in raw.items():
                pooled[name][metric].extend(samples)
        base, candidate = (row["trials"][name] for name in EDITIONS)
        require(base["adapter"] == candidate["adapter"] and base["face_hits"] == candidate["face_hits"],
                f"Adapter or pick results changed within pair {pair_id}: {root}")
        row["candidate_minus_control_p95_ms"] = {
            key: candidate["metrics"][key]["p95"] - base["metrics"][key]["p95"] for key in metrics
        }
        rows.append(row)
    return {"manifest": manifest, "run_info": run_info, "trials": rows,
            "metrics": compare_metrics(rows, pooled, metrics)}, files


def check_common_workload(reference, candidate):
    before, after = (series["manifest"] for series in (reference, candidate))
    for key in ("fixture", "kind", "adapter", "server_sha256", "formo_core_source_hash"):
        require(before[key] == after[key], f"Series use different {key}.")
    require({row["wire_session_response_bytes"] for series in (reference, candidate) for row in series["trials"]} ==
            {before["pairs"][0]["wire_session_response_bytes"]}, "Session response size varied across the comparisons.")


def check_isolation(isolation):
    manifest = isolation["manifest"]
    require(manifest["gpu_shared_faces_probe"] == {"base": "off", "prototype": "default"},
            "Expected a switch-only shared-face attribution series.")
    require(manifest["fingerprints"]["base"] == manifest["fingerprints"]["prototype"],
            "Shared-face isolation requires the identical executable in both arms.")
    require(all(row["trials"]["prototype"]["first_buffer_bytes"] < row["trials"]["base"]["first_buffer_bytes"]
                for row in isolation["trials"]), "Shared faces did not reduce first-frame writes in attribution.")


def check_diagnosis(isolation, diagnosis):
    check_common_workload(isolation, diagnosis)
    manifest = diagnosis["manifest"]
    require(manifest["surface_frame_latency_probe"] == {"base": 2, "prototype": 1},
            "Expected a synchronized swapchain queue-depth 2-vs-1 diagnosis.")
    require(manifest["fingerprints"]["base"] == manifest["fingerprints"]["prototype"],
            "Swapchain diagnosis requires the identical instrumented executable in both arms.")
    require(all(row["trials"]["prototype"]["first_buffer_bytes"] == row["trials"]["base"]["first_buffer_bytes"]
                for row in diagnosis["trials"]), "First-frame writes changed in swapchain diagnosis.")


def check_repair(isolation, repair):
    check_common_workload(isolation, repair)
    before = isolation["manifest"]
    after = repair["manifest"]
    require(after.get("gpu_shared_faces_probe") in (None, {"base": "default", "prototype": "default"}) and
            after.get("surface_waitable_probe") is None and after.get("surface_frame_latency_probe") is None,
            "Expected a default-vs-default production repair series.")
    old = before["fingerprints"]["base"]["native"]
    require(old == after["fingerprints"]["base"]["native"], "Repair control must use the identical original executable.")
    require(old != after["fingerprints"]["prototype"]["native"], "Repair candidate uses the original executable.")


def read_rejected_surface(root):
    manifest = read_json(root / "manifest.json")
    require(manifest["surface_waitable_probe"] == {"base": "wait", "prototype": "dontwait"},
            f"Expected a rejected wait-vs-dontwait diagnosis: {root}")
    names = ("manifest.json", "fixture.igz", *REPLAY_FILES)
    files = [root / name for name in names if (root / name).is_file()]
    attempts = []
    for result_path in sorted(root.glob("??-*/result.json")):
        result = read_json(result_path)
        directory = result_path.parent
        files.extend(directory / name for name in TRIAL_FILES if (directory / name).is_file())
        attempt = {"trial": directory.name, "status": result["status"], "error": result.get("error")}
        try:
            hover = desktop_result(directory / "client.log")["result"].get("hover", {})
        except RuntimeError:
            hover = {}
        raw = hover.get("raw", {})
        attempt["timings_from_client_log_unscored"] = {
            key: scores(raw[key]) for key in (*METRICS, *SURFACE_METRICS) if raw.get(key)
        }
        if raw.get("surface_acquire_ms") and len(raw["surface_acquire_ms"]) == len(raw.get("input_to_paint_callback_ms", [])):
            attempt["timings_from_client_log_unscored"][CALLBACK_WITHOUT_ACQUIRE_MS] = scores(callback_without_acquire(raw))
        attempts.append(attempt)
    require(any(attempt["status"] != "ok" for attempt in attempts), f"Expected a failed attempt: {root}")
    return {"manifest": manifest, "attempts_unscored": attempts}, files


def publish(output, report, raw_files):
    output.mkdir(parents=True, exist_ok=True)
    source = Path(__file__).resolve()
    stem = "workbench-warp-shared-faces"
    json_name = f"{stem}.json"
    zip_name = f"{stem}-evidence.zip"
    summary = (json.dumps(report, indent=2, ensure_ascii=False, allow_nan=False) + "\n").encode("utf-8")
    tools = [(f"tools/{name}", source.with_name(name)) for name in (source.name, *PROBE_FILES)]
    with TemporaryDirectory(prefix="warp-evidence-", dir=output) as temporary:
        zip_path = Path(temporary) / zip_name
        json_path = Path(temporary) / json_name
        with ZipFile(zip_path, "w", ZIP_DEFLATED, compresslevel=6) as bundle:
            members = {json_name: sha256(summary).hexdigest()}
            for name, path in [*raw_files, *tools]:
                contents = path.read_bytes()
                bundle.writestr(name, contents)
                members[name] = sha256(contents).hexdigest()
            bundle.writestr(json_name, summary)
            bundle.writestr("sha256.json", json.dumps(members, indent=2, sort_keys=True) + "\n")
        with ZipFile(zip_path) as bundle:
            require(bundle.testzip() is None, "Raw evidence archive failed its CRC check.")
        json_path.write_bytes(summary)
        zip_path.replace(output / zip_name)
        json_path.replace(output / json_name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--isolation", required=True, type=Path)
    parser.add_argument("--surface-diagnosis", type=Path)
    parser.add_argument("--rejected-surface", type=Path)
    parser.add_argument("--repair", type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--pairs", type=int, default=6)
    parser.add_argument("--surface-pairs", type=int, default=4)
    parser.add_argument("--repair-shared-prepares", type=int, choices=(0, POINTER_INPUTS), default=0)
    args = parser.parse_args()
    if any(n < 2 or n % 2 for n in (args.pairs, args.surface_pairs)):
        parser.error("Use even pair counts for balanced AB/BA launch order.")
    try:
        isolation, isolation_files = analyze_series(args.isolation, args.pairs, {"base": 0, "prototype": POINTER_INPUTS})
        check_isolation(isolation)
        report = {
            "primary_metric": "input_to_paint_callback_ms",
            "boundary": "CPU paint callback, excluding display presentation.",
            "scoring": "Within-process nearest-rank p95, candidate minus control per independent launch pair.",
            "pooled": "Descriptive distribution. The independent unit is a fresh paired process launch.",
            "production_repair_tested": args.repair is not None,
            "isolation": isolation,
        }
        sources = [("isolation", args.isolation, isolation_files)]
        if args.surface_diagnosis:
            diagnosis, files = analyze_series(args.surface_diagnosis, args.surface_pairs,
                                              dict.fromkeys(EDITIONS, POINTER_INPUTS),
                                              (*METRICS, *SURFACE_METRICS, CALLBACK_WITHOUT_ACQUIRE_MS))
            check_diagnosis(isolation, diagnosis)
            report["surface_diagnosis"] = diagnosis
            sources.append(("surface_diagnosis", args.surface_diagnosis, files))
        if args.rejected_surface:
            rejected, files = read_rejected_surface(args.rejected_surface)
            report["rejected_surface_diagnosis"] = rejected
            sources.append(("rejected_surface_diagnosis", args.rejected_surface, files))
        if args.repair:
            repair, files = analyze_series(args.repair, args.pairs, {"base": POINTER_INPUTS,
                                                                     "prototype": args.repair_shared_prepares})
            check_repair(isolation, repair)
            report["repair"] = repair
            sources.append(("repair", args.repair, files))
        raw_files = [(f"{label}/{path.relative_to(root).as_posix()}", path)
                     for label, root, files in sources for path in files]
        publish(args.output, report, raw_files)
    except (OSError, RuntimeError, TypeError, ValueError, KeyError) as error:
        parser.exit(status=1, message=f"{error}\n")


if __name__ == "__main__":
    main()
