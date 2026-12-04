"""Summarize two matching --protocol runs and retain the original sample timings."""
import argparse
import hashlib
import json
import math
from pathlib import Path


STAGES = {
    "request_encode": "serde_json Value::to_string plus conversion into the HTTP request bytes",
    "snapshot_decode": "serde_json::from_slice of the actual response bytes into Snapshot",
    "ui_apply_snapshot": "Time inside Workbench::apply_snapshot, including any early return",
    "ui_receive_apply": "Enclosing Snapshot event branch, including cache patching, apply_snapshot, and post-apply hooks",
}


def summarize(folder, client):
    if client == "desktop":
        lines = (folder / "native.log").read_text(encoding="utf-8").splitlines()
        payload, = [json.loads(line.removeprefix("FORMO_TRACE_RESULT ")) for line in lines
                    if line.startswith("FORMO_TRACE_RESULT ")]
        adapter = payload["adapter"]
    else:
        web = json.loads((folder / "web-trace.json").read_text(encoding="utf-8"))
        payload = web["result"]
        adapter = {**payload["adapter"], "browser_adapter_info": web["adapter"]}
    if payload["error"] or payload["commands"] != ["move"] * 16:
        raise ValueError(f"{folder}/{client} did not complete the expected 16 Move commands")
    raw = payload["timings"]
    summary = {}
    for stage in STAGES:
        samples = [row for row in raw if row["stage"] == stage and row["sample"] != 0]
        if sorted(row["sample"] for row in samples) != list(range(1, 17)):
            raise ValueError(f"Incomplete series for {folder}/{client}/{stage}")
        elapsed = sorted(row["ms"] for row in samples)
        threads = {row["ui_thread"] for row in samples}
        if threads != {client == "web" or stage != "snapshot_decode"}:
            raise ValueError(f"Unexpected execution thread for {client}/{stage}")
        result = {"n": len(elapsed), "p50_ms": elapsed[math.ceil(0.5 * len(elapsed)) - 1],
                  "p95_ms": elapsed[math.ceil(0.95 * len(elapsed)) - 1],
                  "ui_thread": threads.pop()}
        sizes = [row["bytes"] for row in samples if row["bytes"] is not None]
        if sizes:
            result.update(min_bytes=min(sizes), max_bytes=max(sizes))
        summary[stage] = result
    return {"adapter": adapter, "summary": summary, "raw": raw}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--before", type=Path, required=True)
    parser.add_argument("--after", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    fixture = "qa/foldline/Courtyard Pavilion.igz"
    model = Path(__file__).resolve().parents[3] / fixture
    report = {
        "fixture": fixture, "fixture_sha256": hashlib.sha256(model.read_bytes()).hexdigest(),
        "operation": "16 serialized Move edits of Canopy, alternating +0.125 and -0.125 metres along world X",
        "build": "unoptimized Rust dev builds with dev debuginfo disabled",
        "timing": "Monotonic elapsed milliseconds. Rust Instant on native and window.performance.now() on Web.",
        "percentiles": "Nearest rank on samples 1 through 16. Sample 0 is session initialization.",
        "stages": STAGES,
        "interpretation": [
            "ui_apply_snapshot is contained within ui_receive_apply. Do not add the two intervals.",
            "bytes is the raw JSON body length at the encoder or decoder, excluding HTTP headers.",
            "ui_thread compares each call's actual Rust thread ID to the one that created the workbench.",
            "In this browser run, sub-0.1 ms intervals may read as zero.",
        ],
        "runs": {version: {client: summarize(folder, client) for client in ("desktop", "web")}
                 for version, folder in (("before", args.before), ("after", args.after))},
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
