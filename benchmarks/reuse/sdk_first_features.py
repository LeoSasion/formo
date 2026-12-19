# SPDX-License-Identifier: GPL-3.0-or-later
"""First read of a fresh shared definition and first read after its edit."""
import argparse
import math
import os

from agent import pipe, recipe, server
from instances import digest
from samples import sample


def run(label, env=None, refresh=None):
    with pipe(True, env, extra_plugins=[os.environ["FORMO_INSPECTOR_WASM"],
                                       os.environ["FORMO_INFO_WASM"]]) as (call, proc):
        cursor = call(recipe())["revision"]
        root = {"ref": "c"}
        steps = [{"op": "cylinder", "as": "c", "radius": 800, "height": 2500, "segments": 768},
                 {"op": "make_component", "target": root},
                 {"op": "place_instances", "target": root, "origins": [[4000*i, 0, 0] for i in range(1, 8)]}]
        ids = []
        args = {}

        def create():
            nonlocal cursor, ids, args
            if refresh:
                refresh()
            made = call(recipe(steps, "apply", cursor))
            assert made["ok"]
            ids = made["events"][0]["changes"]["created"]
            assert len(set(ids)) == 8
            cursor = made["revision"]
            args = {"action": "query", "base": cursor, "arguments": {"targets": [{"id": i} for i in ids]}}

        def read(_):
            return call(args, "formo.inspect.features")

        def verify(reply, height):
            assert reply["ok"] and not reply["events"] and reply["revision"] == cursor
            row, = reply["results"]
            table = row["targets"]
            assert [h["path"] for h in table] == [[x] for x in ids]
            assert len({h["owner"] for h in table}) == 1 and len(row["items"]) == 8
            for i, item in enumerate(row["items"]):
                cyl, = item["cylinders"]
                assert math.dist(cyl["center"], [4*i, 0, height/2]) < 1e-6
                assert abs(cyl["height_m"]-height) < 1e-6
            return {"digest": digest(row, [*ids, table[0]["owner"]]), "height_m": height}

        def resize():
            nonlocal cursor
            create()
            verify(read(None), 2.5)
            edited = call(recipe([{"op": "set_component_height", "target": {"id": ids[2]},
                                   "height": 4000, "expected": 8}], "apply", cursor))
            assert edited["ok"] and edited["events"][0]["changes"]["updated"] == ids
            cursor = args["base"] = edited["revision"]

        for case, setup, height in [("fresh", create, 2.5), ("resized", resize, 4.)]:
            result = sample(f"{label}.plugin.{case}", read, lambda r: verify(r, height), setup)
            assert "error" not in result


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--bound", action="store_true")
    if parser.parse_args().bound:
        with server(heartbeat=True) as (_, _, env, refresh):
            run("bound", env, refresh)
    else:
        run("mcp")
