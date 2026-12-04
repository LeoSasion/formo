"""Join Chromium allocator dumps to each requested phase and its independent Windows PID sample."""
import argparse
import gzip
import json
from pathlib import Path

PHASES = ("blank_idle", "loaded_idle", "post_commit_settled")
NODES = {
    "malloc/allocated_objects", "malloc/partitions/allocator", "malloc/partitions/allocator/buckets",
    "gpu/dawn", "gpu/shared_images", "gpu/transfer_memory", "gpu/shader_cache", "skia/gpu_resources",
}


def analyze(root):
    run = json.loads((root / "memory.json").read_text(encoding="utf8"))
    with gzip.open(root / "chromium-memory-infra.json.gz", "rt", encoding="utf8") as stream:
        events = json.load(stream)
    phases = run["phases"]
    app_renderer = max((r for r in phases["blank_idle"]["processes"] if r["role"] == "renderer"),
                       key=lambda r: r["private_bytes"])["pid"]
    gpu_pids = phases["blank_idle"]["gpu_pids"]
    if len(gpu_pids) != 1 or not all(events["phases"][p]["success"] for p in PHASES):
        raise ValueError(f"Incomplete diagnostic in {root}")
    result = {"variant": run["variant"], "input_sha256": run["input_sha256"], "roles": {}}
    for role, pid in (("renderer", app_renderer), ("GPU", gpu_pids[0])):
        # Edge's JSON exporter renumbers these events. The per-PID dump count, their
        # order and their relative timestamps independently constrain the association.
        dumps = sorted((e for e in events["dumps"] if e["pid"] == pid and e.get("allocators")),
                       key=lambda e: e["timestamp"])
        if len(dumps) != len(PHASES):
            raise ValueError(f"Expected {len(PHASES)} allocator dumps from {pid}, got {len(dumps)}")
        readings = {}
        for phase, event in zip(PHASES, dumps):
            stage = phases[phase]
            process = next(p for p in stage["processes"] if p["pid"] == pid)
            page = stage["browser"]
            trace_ms = (event["timestamp"] - dumps[0]["timestamp"]) / 1000
            page_ms = page["page_uptime_ms"] - phases["blank_idle"]["browser"]["page_uptime_ms"]
            if abs(page_ms-trace_ms) > 300:
                raise ValueError(f"Ambiguous dump time for {role}/{phase}: {page_ms}, {trace_ms}")
            allocators = event["allocators"]
            selected = {name: {field: int(attr["value"], 16) for field, attr in node.get("attrs",{}).items()
                               if attr.get("units") == "bytes" and attr.get("type") == "scalar"}
                        for name, node in allocators.items() if "/" not in name or name in NODES or
                        any(tag in name.lower() for tag in ("wasm", "command_buffer", "commandbuffer", "/gl/"))}
            readings[phase] = {"pid":pid, "requested_guid":events["phases"][phase]["dumpGuid"],
                               "exported_guid":event["id"], "elapsed_trace_ms":trace_ms,
                               "elapsed_page_ms":page_ms, "page_uptime_ms":page["page_uptime_ms"],
                               "private_bytes":process["private_bytes"], "working_set":process["working_set"],
                               "wasm_linear_bytes":page["wasm_linear_bytes"], "js_used_bytes":page["heap"]["usedSize"],
                               "local_wddm_bytes":stage["wddm"][0]["local"]["bytes"], "nodes":selected}
        result["roles"][role] = readings
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs",type=Path,nargs="+")
    parser.add_argument("--output",type=Path,required=True)
    args = parser.parse_args()
    args.output.write_text(json.dumps([analyze(run) for run in args.runs],indent=2),encoding="utf8")
