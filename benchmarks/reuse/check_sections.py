# SPDX-License-Identifier: GPL-3.0-or-later
"""Check stable whole calls and original geometry on each authorized route."""
import argparse
from pathlib import Path

from summary import fastest, read, tsv


def check(folder):
    cases = {"vertical", "twelve", "horizontal", "edges", "cap"}
    routes = {name + ".direct" for name in ("stdio", "mcp", "live", "http", "bound")}
    routes.update({"mcp.plugin", "bound.plugin"})
    direct = read(folder / "direct.jsonl")
    typed = read(folder / "typed.jsonl")
    costs = read(folder / "manifest-cold.jsonl")
    assert set(direct) == {f"{r}.{c}" for r in routes for c in cases}
    assert set(typed) == {f"typed.{s}.{c}" for s in ("execute", "encode", "decode") for c in cases}
    assert set(costs) == {"describe.dynamic", "describe.prebuilt"}
    values = {}
    for key, row in direct.items():
        case = key.split(".")[-1]
        value = row["values"]
        assert "error" not in value and len(value["digest"]) == 64
        assert value["max_area_error_m2"] < (1e-7 if case == "horizontal" else 6e-5)
        assert value == values.setdefault(case, value), key
    for case in cases:
        record = typed[f"typed.execute.{case}"]["values"]
        assert record == typed[f"typed.encode.{case}"]["values"] == typed[f"typed.decode.{case}"]["values"]
        assert record["full_reply_bytes"] > 0
    dynamic = costs["describe.dynamic"]["values"]
    prebuilt = costs["describe.prebuilt"]["values"]
    assert dynamic["commands"] == prebuilt["commands"] == 15
    assert dynamic["normal_limit"] == prebuilt["normal_limit"] == 20_000_000
    assert prebuilt["fuel"] < 20_000_000 < dynamic["fuel"]
    assert dynamic["response_bytes"] == prebuilt["response_bytes"]
    assert dynamic["normal_error"] == "plugin_budget" and prebuilt["normal_error"] is None
    table = []
    for key, data in {**direct, **typed, **costs}.items():
        ns, index, count = fastest(data)
        assert data["calls"] == 1 and count == 9
        if key in costs:
            assert all(s["fuel"] == data["values"]["fuel"] for s in data["samples"])
        role = "calibration" if key in costs else "stage" if key in typed else "whole"
        table.append([key, ns, index, count, role])
    return table


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    rows = check(args.folder)
    if args.write:
        tsv(args.folder / "series.tsv", "case fastest_ns trial valid scope", rows)
    print(len(rows), "series,", sum(r[3] for r in rows), "valid trials")
