# SPDX-License-Identifier: GPL-3.0-or-later
"""Verify tables and full-response digests. Never add component minima."""
import argparse
from pathlib import Path

from summary import fastest, jsonl, read, tsv

CASES = {"pierce1", "pierce128", "chords16", "separate", "cap", "guides128"}
ROUTES = {"bound.direct", "bound.plugin", "stdio.direct", "mcp.direct", "mcp.plugin",
          "http.direct", "live.direct"}
PRIMARY = "bound.direct.pierce128"
SERIES = ("shared", "parity", "blocks")


def check_fuel(folder):
    cases = {f"plan.{op}{n}" for n in [1, 64, 128, 256] for op in ("guides", "pierce")}
    lengths = {}
    rows = []
    for stage in ("value", "raw"):
        records = read(folder / f"{stage}-fuel.jsonl")
        assert records.keys() == cases
        for name, row in records.items():
            values = row["values"]
            assert lengths.setdefault(name, (values["input_bytes"], values["reply_bytes"])) == (
                values["input_bytes"], values["reply_bytes"])
            assert values["normal_limit"] == 20_000_000 and values["test_limit"] == 80_000_000
            over = values["fuel"] > values["normal_limit"]
            assert over == (name.endswith("256") or (stage == "value" and name == "plan.guides128"))
            assert values["normal_error"] == ("plugin_budget" if over else None)
            assert all(s["fuel"] == values["fuel"] for s in row["samples"])
            ns, trial, valid = fastest(row)
            assert valid == 9 and ns > 0
            rows.append([stage, name, ns, trial, valid, values["fuel"], values["linear_memory"],
                         values["normal_error"] or "ok"])
    return rows


def check(folder):
    expected = {}
    rows = []
    previous = None
    for version in SERIES:
        for typed in (False, True):
            stage = version + ("-typed" if typed else "")
            path = folder / (stage + ".jsonl")
            records = read(path)
            routes = ("typed.execute", "typed.encode", "typed.decode") if typed else ROUTES
            assert set(records) == {f"{route}.{case}" for route in routes for case in CASES}
            assert sum("case" in row for row in jsonl(path)) == len(records)
            for name, row in sorted(records.items()):
                case = name.split(".")[-1]
                data = row["values"]
                assert "error" not in data and row["calls"] == 1
                assert data == expected.setdefault((typed, case), data), (stage, name)
                if typed:
                    assert data["full_reply_bytes"] > 0
                else:
                    assert data["result_bytes"] > 0 and len(data["digest"]) == 64
                ns, trial, valid = fastest(row)
                assert valid == len(row["samples"]) == 9 and ns > 0
                role = "stage" if typed else "primary" if name == PRIMARY else "secondary"
                rows.append([stage, name, ns, trial, valid, role])
                if name == PRIMARY:
                    if previous is not None:
                        current = min(previous, ns)
                        print(stage, "accepted" if current == ns else "rejected",
                              f"{100*(previous-current)/previous:.4f}%",
                              "stop" if 100*(previous-current) < 15*previous else "continue")
                    else:
                        current = ns
                    previous = current
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    series = check(args.folder)
    fuel = check_fuel(args.folder)
    if args.write:
        tsv(args.folder / "fuel.tsv", "plan case calibration_ns trial valid fuel memory normal", fuel)
        tsv(args.folder / "series.tsv", "series case fastest_ns trial valid scope", series)
    print(len(series), "series,", sum(row[4] for row in series), "valid trials")
