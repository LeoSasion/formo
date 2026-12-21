# SPDX-License-Identifier: GPL-3.0-or-later
"""Verify release-only geometry, observer and WASM measurement records."""
import argparse
import json
from collections import defaultdict
from pathlib import Path

GROUPS = {
    "containment": 18,
    "intersection-plan": 8,
    "intersections": 18,
    "manifest": 2,
    "sections": 15,
    "spatial": 5,
    "tool_latency": 1,
    "tool_latency_providers": 2,
    "transfer_alignment": 6,
    "transfer_cylinders": 14,
    "transfer_events": 6,
}


def summarize(root):
    def rows(group):
        text = (root / f"{group}.jsonl").read_text(encoding="utf-8-sig")
        return [json.loads(line) for line in text.splitlines()]

    def fastest(group, name, samples, key="ns"):
        assert len(samples) == 9, (group, name, len(samples))
        assert all(s[key] > 0 for s in samples)
        index = min(range(9), key=lambda i: samples[i][key])
        return group, name, key, index + 1, samples[index][key]

    for group, count in GROUPS.items():
        series = rows(group)
        if group == "tool_latency":
            assert series.pop(0)["module_bytes"] > 0
        assert count == len(series) == len({r["case"] for r in series})
        for r in series:
            assert r["calls"] == 1 and all(s["stable"] for s in r["samples"])
            if group == "manifest":
                v = r["values"]
                assert v["commands"] == 19
                dynamic = r["case"] == "describe.dynamic"
                assert v["normal_error"] == ("plugin_budget" if dynamic else None)
                assert (v["fuel"] > v["normal_limit"]) == dynamic
            yield fastest(group, r["case"], r["samples"])

    for group, field, count, key in [
        ("lifecycle", "end", 4, "pair_ns"),
        ("views", "case", 3, "deliver_60_ns"),
    ]:
        by_case = defaultdict(list)
        for r in rows(group):
            if group == "lifecycle":
                assert r["stable"] and r["warmup"] == (r["trial"] == 0)
            by_case[r[field]].append(r)
        assert len(by_case) == count
        for name, trials in by_case.items():
            assert [r["trial"] for r in trials] == list(range(int(group == "views"), 10))
            yield fastest(group, name, trials[-9:], key)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    for entry in summarize(args.directory):
        print(*entry, sep="\t")
