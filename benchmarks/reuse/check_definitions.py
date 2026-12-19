# SPDX-License-Identifier: GPL-3.0-or-later
"""Check whole SDK calls and compare like-for-like results within each host."""
import argparse
from pathlib import Path

from summary import fastest, jsonl, tsv


def check(folder):
    table = []
    for host in ("mcp", "bound"):
        stages = ("extract", "reuse", "compact") if host == "mcp" else ("extract-bound", "compact-bound")
        stages += ("verified" if host == "mcp" else "verified-bound",)
        expected = {}
        best = None
        for tag in stages:
            cases = {f"{host}.{route}.{q}" for route in ("direct", "plugin")
                     for q in ("features1", "features8", "handles8")}
            cases.update(f"{host}.observer.{q}" for q in ("empty", "family"))
            for row in jsonl(folder / f"{tag}.jsonl"):
                if "case" not in row:
                    continue
                name = row["case"]
                cases.remove(name)
                query = name.split(".")[-1]
                value = row["values"]
                assert row["calls"] == 1 and "error" not in value
                assert len(value["digest"]) == 64 and expected.setdefault(query, value) == value
                if query in ("family", "empty"):
                    assert value["events"] == (17 if query == "family" else 0)
                else:
                    assert value["result_bytes"] > 0
                ns, at, valid = fastest(row)
                assert valid == 9
                primary = name == "mcp.plugin.features8" and not tag.startswith("verified")
                table.append([tag, name, ns, at, valid, "primary" if primary else "secondary"])
                if primary:
                    if best is not None:
                        accepted = min(best, ns)
                        print(tag, "accepted" if accepted == ns else "rejected",
                              f"{100*(best-accepted)/best:.4f}%",
                              "stop" if 100*(best-accepted) < 15*best else "continue")
                    best = min(best, ns) if best is not None else ns
            assert not cases, cases
        for stage in (stages[0], stages[-2], stages[-1]):
            tag = stage.split("-")[0] + "-first" + ("-bound" if host == "bound" else "")
            cases = {f"{host}.plugin.fresh": 2.5, f"{host}.plugin.resized": 4.0}
            for row in jsonl(folder / f"{tag}.jsonl"):
                name = row["case"]
                height = cases.pop(name)
                value = row["values"]
                assert row["calls"] == 1 and value["height_m"] == height
                assert len(value["digest"]) == 64 and expected.setdefault(name, value) == value
                assert (value["digest"] == expected["features8"]["digest"]) == (height == 2.5)
                ns, at, valid = fastest(row)
                assert valid == 9
                table.append([tag, name, ns, at, valid, "secondary"])
            assert not cases, cases
    return table


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    rows = check(args.folder)
    if args.write:
        tsv(args.folder / "series.tsv", "stage case fastest_ns trial valid role", rows)
    print(len(rows), "series,", sum(row[4] for row in rows), "whole calls")
