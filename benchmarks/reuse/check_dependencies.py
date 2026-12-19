# SPDX-License-Identifier: GPL-3.0-or-later
"""Verify matched revision wakeups and absolute costs for scoped dependencies."""
import argparse
from pathlib import Path

from summary import fastest, jsonl, tsv


def check(folder):
    table = []
    previous = None
    for tag in ("poll", "wait", "nodelay", "transport"):
        routes = {"agent", "workbench", "local"}
        for row in jsonl(folder / (tag + ".jsonl")):
            if "case" not in row:
                continue
            route, task = row["case"].split(".")
            routes.remove(route)
            assert task == "commit_notice_observe" and row["calls"] == 1
            assert row["values"] == {"objects": 2, "net_objects": 2, "transactions": 1,
                                     "undos": 0, "redos": 0,
                                     "topics": ["objects", "geometry", "topology", "placements"]}
            ns, at, valid = fastest(row)
            assert valid == 9
            role = "secondary"
            if route == "workbench":
                role = "baseline"
                if previous is not None:
                    accepted = min(previous, ns)
                    role = "accepted" if accepted == ns else "rejected"
                    print(tag, role, f"{100*(previous-accepted)/previous:.4f}%",
                          "stop" if 100*(previous-accepted) < 15*previous else "continue")
                    previous = accepted
                else:
                    previous = ns
            table.append([tag, row["case"], ns, at, valid, role])
        assert not routes
    for tag, host in [("keys", "local"), ("keys-bound", "bound")]:
        cases = {f"{host}.{route}.{scope}" for scope in ("leaf", "assembly", "mixed")
                 for route in ("direct", "plugin")}
        matches = {"all": 16, "layer": 8, "none": 0}
        cases.update(f"{host}.observer.{scope}" for scope in matches)
        for row in jsonl(folder / (tag + ".jsonl")):
            if "case" not in row:
                continue
            cases.remove(row["case"])
            _, route, scope = row["case"].split(".")
            if route == "observer":
                expected = {"transactions": matches[scope], "examined": 16}
            elif scope == "mixed":
                expected = {"counts": {"roots": 2, "definitions": 1, "layers": 2, "materials": 1},
                            "layers": ["Columns", "Layer 0"], "materials": ["Paint"]}
            else:
                expected = {"counts": {"roots": 1, "definitions": 1, "layers": 1},
                            "layers": ["Columns"], "materials": []}
            assert row["calls"] == 1 and row["values"] == expected
            ns, at, valid = fastest(row)
            assert valid == 9
            table.append([tag, row["case"], ns, at, valid, "absolute"])
        assert not cases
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
