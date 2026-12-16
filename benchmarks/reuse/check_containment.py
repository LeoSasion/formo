# SPDX-License-Identifier: GPL-3.0-or-later
"""Require matching geometry, payloads, trial counts and accepted whole samples."""
import argparse
from pathlib import Path

from summary import fastest, jsonl, read, tsv


CASES = {"mixed16", "mixed128", "far128", "handles", "graph", "measures"}
ROUTES = {"bound.direct", "bound.plugin", "stdio.direct", "mcp.direct", "mcp.plugin",
          "http.direct", "live.direct"}
PRIMARY = "bound.direct.mixed128"
SERIES = ("baseline", "prism", "padded")


def check(folder):
    expected = {}
    rows = []
    for stage in (*SERIES, "prism-typed", "padded-typed"):
        typed = stage.endswith("-typed")
        path = folder / (stage + ".jsonl")
        records = read(path)
        routes = ("typed.execute", "typed.encode", "typed.decode") if typed else ROUTES
        assert set(records) == {f"{route}.{case}" for route in routes for case in CASES}
        assert sum("case" in row for row in jsonl(path)) == len(records)
        measurements = {}
        for name, row in records.items():
            case = name.split(".")[-1]
            data = row["values"]
            assert "error" not in data and row["calls"] == 1
            assert data == expected.setdefault((typed, case), data), (stage, name)
            if typed:
                assert data["full_reply_bytes"] > 0
            else:
                assert data["result_bytes"] > 0 and len(data["digest"]) == 64
            ns, trial, valid = fastest(row)
            assert valid == 9 and ns > 0
            role = "stage" if typed else "primary" if name == PRIMARY else "secondary"
            measurements[name] = ns
            rows.append([stage, name, ns, trial, valid, role])
        if not typed:
            graph = expected[False, "graph"]
            small = expected[False, "measures"]
            assert small["contour_metrics"] == graph["contour_metrics"]
            assert small["result_bytes"] < graph["result_bytes"]
            if stage != SERIES[0]:
                t1 = min(t0, measurements[PRIMARY])
                print(stage, "accepted" if t1 == measurements[PRIMARY] else "rejected",
                      f"{100*(t0-t1)/t0:.4f}%", "stop" if 100*(t0-t1) < 15*t0 else "continue")
            else:
                t1 = measurements[PRIMARY]
            t0 = t1
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    series = check(args.folder)
    if args.write:
        tsv(args.folder / "series.tsv", "series case fastest_ns trial valid scope", series)
    print(len(series), "series,", sum(row[4] for row in series), "valid trials")
