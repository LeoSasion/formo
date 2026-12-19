# SPDX-License-Identifier: GPL-3.0-or-later
"""Check the three matched subscription series, excluding the initial probe."""
import argparse
from pathlib import Path

from summary import fastest, jsonl


def check(folder):
    previous = None
    for version in ("poll", "wake", "reader"):
        routes = {"agent", "workbench", "local"}
        for row in jsonl(folder / (version + ".jsonl")):
            if "case" not in row:
                continue
            route, suffix = row["case"].split(".")
            routes.remove(route)
            assert suffix == "commit_notice_observe" and row["calls"] == 1
            assert row["values"] == {"objects": 2, "net_objects": 2, "transactions": 1,
                                     "undos": 0, "redos": 0,
                                     "topics": ["objects", "geometry", "topology", "placements"]}
            ns, at, valid = fastest(row)
            assert valid == 9
            print(version, route, ns, "ns", "trial", at)
            if route == "agent":
                if previous is not None:
                    accepted = min(previous, ns)
                    print("accepted" if accepted == ns else "rejected",
                          f"{100*(previous-accepted)/previous:.4f}%",
                          "stop" if 100*(previous-accepted) < 15*previous else "continue")
                    previous = accepted
                else:
                    previous = ns
        assert not routes


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    check(parser.parse_args().folder)
