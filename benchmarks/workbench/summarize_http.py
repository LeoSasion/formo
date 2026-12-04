"""Summarize rotated HTTP runs by within-run and then across-run median."""
import argparse
import json
from pathlib import Path
from statistics import median


def summarize(runs):
    output = {}
    keys = ("client_encode", "tcp_connect", "wait_for_headers", "http", "server",
            "snapshot", "command", "server_encode", "client_decode", "total", "response_bytes")
    for run in runs:
        for scenario, capture in run["scenarios"].items():
            for label in dict.fromkeys(row["label"] for row in capture["samples"]):
                stages = output.setdefault(scenario, {}).setdefault(label, {})
                metrics = stages.setdefault(run["stage"], {})
                rows = [row for row in capture["samples"] if row["label"] == label]
                for key in keys:
                    values = [row[key] for row in rows if key in row]
                    if values:
                        metrics.setdefault(key, []).append(median(values))
    for operations in output.values():
        for stages in operations.values():
            for metrics in stages.values():
                for key, values in metrics.items():
                    metrics[key] = round(median(values), 5)
    return output


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("raw", type=Path)
    cli.add_argument("--output", type=Path)
    args = cli.parse_args()
    summary = json.dumps(summarize(json.loads(args.raw.read_text(encoding="utf-8"))["runs"]),
                         ensure_ascii=False, indent=2)
    if args.output:
        args.output.write_text(summary + "\n", encoding="utf-8")
    else:
        print(summary)
