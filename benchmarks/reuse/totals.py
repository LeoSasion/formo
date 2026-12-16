# SPDX-License-Identifier: GPL-3.0-or-later
"""Quantity over shared columns, independent walls, perforated slabs and wires."""
import json
import math
import os
from time import monotonic

from agent import ROOT, recipe, report, routes
from instances import digest
from samples import sample

TOOL = "formo.inspect.totals"
SLABS = json.loads((ROOT / "examples/model/summarize.json").read_bytes())["steps"]
COLUMNS = json.loads((ROOT / "examples/model/column-grid.json").read_bytes())["steps"][:5]


def exercise(name, call, guest=False, report_child=None, refresh=None):
    tick = 0.
    rev = call(recipe())["revision"]

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 1:
            refresh()
            tick = monotonic()
        return rev

    walls = [{"op": "box", "size": [4000, 250, 3000], "origin": [0, 2000*i, 0]}
             for i in range(64)]
    added = call(recipe([*SLABS, *walls, *COLUMNS], "apply", begin()))
    assert added["ok"], added.get("error")
    ids = added["events"][0]["changes"]["created"]
    rev = added["revision"]
    assert len(ids) == len(set(ids)) == 5069
    base = call(recipe([{"op": "inspect", "target": {"id": ids[68]}}], base=begin()))
    single = base["results"][0]["topology"]
    assert math.isclose(single["volume_m3"], math.pi * .2**2 * 2.8, rel_tol=2e-5)
    area = volume = 0.
    for _ in range(5000):
        area += single["area_m2"]
        volume += single["volume_m3"]

    def trial(label, targets, count, sources, solids, shapes, m2, m3):
        args = {"targets": targets}

        def verify(reply):
            assert reply["revision"] == rev and not reply["events"]
            if label == "abort":
                assert not reply["ok"] and not reply["results"]
                error = reply["error"]
                assert (error["code"], error["step"], error["item"]) == ("limit", 0, 64)
                return {"placements": 0, "digest": digest(error, [])}
            assert reply["ok"], reply.get("error")
            row, = reply["results"]
            assert row["kind"] == "summary" and row["placements"] == count
            assert row["sources"] == sources and row["solids"] == solids
            assert row["area_m2"] == m2 and row["volume_m3"] == m3
            geometry = row["geometry"]
            assert tuple(geometry[k] for k in ("vertices", "edges", "faces")) == shapes
            lo, hi = geometry["bounds"]
            if label == "columns":
                assert abs(lo[0] - 3.8) < 1e-5 and abs(lo[1] + 76.2) < 1e-5
                assert abs(hi[0] - 100.2) < 1e-5 and abs(hi[2] - 29.8) < 1e-5
            elif label == "walls":
                assert list(lo) == [0, 0, 0] and list(hi) == [4, 126.25, 3]
            return {"placements": count, "digest": digest(reply["results"], [])}

        step = {"op": "summarize_objects", **args}
        ref = sample(name + "." + label, lambda base: call(recipe([step], base=base)), verify, begin)
        if guest:
            other = sample(name + ".plugin-" + label,
                           lambda base: call({"action": "query", "arguments": args, "base": base}, TOOL),
                           verify, begin)
            assert ref == other

    def select(a, b):
        return [{"id": uid} for uid in ids[a:b]]

    trial("single", select(4, 5), 1, 1, 1, (8, 12, 6), 27.5, 3.)
    trial("walls", select(4, 68), 64, 64, 64, (512, 768, 384), 1760., 192.)
    trial("mixed", select(0, 4), 4, 2, 3, (50, 73, 30), 141., None)
    trial("columns", {"filter": {"layer": "东区"}, "expected": 5000},
          5000, 1, 5000, (7680000, 11520000, 3850000), area, volume)
    trial("abort", select(4, 69), 0, 0, 0, (), None, None)
    undone = call(recipe([], "undo", begin()))
    assert undone["events"][0]["changes"]["removed"] == ids
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=[os.environ["FORMO_INSPECTOR_WASM"]], heartbeat=True)
