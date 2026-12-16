# SPDX-License-Identifier: GPL-3.0-or-later
"""Check all geometry outputs, then report matched whole-query series."""
import argparse
import json
from pathlib import Path

from summary import fastest, read, tsv


def check(folder):
    rows = []
    for suffix, count in (("", 59), ("-typed", 5)):
        baseline = read(folder / f"consistent{suffix}.jsonl")
        candidate = read(folder / f"memo{suffix}.jsonl")
        assert len(baseline) == len(candidate) == count and candidate.keys() == baseline.keys()
        outputs = {}
        for key, old in baseline.items():
            new = candidate[key]
            for data in (old, new):
                assert data["calls"] == 1 and "error" not in data["values"]
                assert fastest(data)[2] == 9
                results = data["values"], data.get("per_height_with_warmup")
                if key.endswith(".new-geometry"):
                    assert [trial["height_m"] for trial in results[1]] == [2.5 + i/4 for i in range(10)]
                kind = key.split(".")[-1]
                # Across builds, and across equivalent command and plugin routes.
                assert results == outputs.setdefault(kind, results), key
            t0, t1 = fastest(old)[0], fastest(new)[0]
            rows.append([key, t0, t1, f"{100*(t0-t1)/t0:.4f}",
                         "primary" if key == "bound.direct.nearest" else "secondary"])
        if not suffix:
            assert len(outputs) == 11
        else:
            assert outputs["nearest"] == outputs["after64"] == outputs["first"]
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    parser.add_argument("--write", action="store_true", help="also regenerate comparison.tsv")
    args = parser.parse_args()
    values = check(args.folder)
    if args.write:
        tsv(args.folder / "comparison.tsv", "case before_ns after_ns change_pct role", values)
    print(json.dumps(next(row for row in values if row[-1] == "primary")))
