# SPDX-License-Identifier: GPL-3.0-or-later
"""Whole clearance requests across five hosts, including the real inspector guest."""
from itertools import combinations
import math
import os
from time import monotonic

from agent import recipe, report, routes
from instances import digest
from samples import sample

TOOL = "formo.inspect.clearances"


def exercise(name, call, guest=False, report_child=None, refresh=None):
    tick = 0.
    rev = call(recipe())["revision"]

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 1:
            refresh()
            tick = monotonic()
        return rev

    def write(steps=(), action="apply"):
        nonlocal rev
        result = call(recipe(steps, action, begin()))
        assert result["ok"] and rev != result["revision"], result.get("error")
        rev = result["revision"]
        event, = result["events"]
        return event["changes"]

    ids = write([
        {"op": "box", "size": [1000, 1000, 1000], "origin": [-2000, 0, 0], "as": "first"},
        {"op": "make_component", "target": {"ref": "first"}},
        {"op": "place_instances", "target": {"ref": "first"}, "grid": {
            "origin": [0, 0, 0], "counts": [8, 8, 1], "spacing": [1500, 1500, 0]}}
    ])["created"]
    assert len(set(ids)) == len(ids) == 65
    locations = {uid: (i % 8 * 1.5, i // 8 * 1.5) for i, uid in enumerate(ids[1:])}
    grid = {"filter": {"instances_of": {"id": ids[0]}, "origin": {
        "min": [0, 0, 0], "max": [10500, 10500, 0]}}, "expected": 64}

    def trial(label, selected, threshold, offset=0, targets=None, plugin=False):
        params = {"targets": targets or [{"id": uid} for uid in selected],
                  "max_gap": threshold, "offset": offset, "limit": 100}
        hits = []
        for a, b in combinations(selected, 2):
            gap = math.hypot(*(max(0., abs(x - y) - 1.) for x, y in zip(locations[a], locations[b])))
            if gap <= threshold / 1000:
                hits.append((a, b, gap))

        def verify(reply):
            assert reply["revision"] == rev and not reply["events"]
            if not selected:
                assert not reply["ok"] and not reply["results"]
                assert reply["error"]["code"] == "count_mismatch"
                return {"hits": 0, "digest": digest(reply["error"], [])}
            assert reply["ok"], reply.get("error")
            row, = reply["results"]
            assert row["kind"] == "clearances" and row["ids"] == selected
            assert row["max_gap_m"] == threshold / 1000
            assert row["pairs"] == len(selected) * (len(selected) - 1) // 2
            assert row["total"] == len(hits)
            for (a, b, gap), item in zip(hits[offset:offset+100], row["items"], strict=True):
                assert item["a"] == a and item["b"] == b and item["contact"] == "separated"
                assert math.isclose(item["gap_m"], gap, rel_tol=1e-14)
                assert math.isclose(item["flush_tolerance_m"], math.sqrt(3.) * 1e-4, rel_tol=1e-14)
            return {"hits": row["total"], "digest": digest(row, ids)}

        direct = sample(name + "." + label, lambda base: call(recipe(
            [{"op": "check_clearances", **params}], base=base)), verify, begin)
        assert direct["hits"] == len(hits)
        if guest and plugin:
            other = sample(name + ".plugin-" + label, lambda base: call(
                {"action": "query", "base": base, "arguments": params}, TOOL), verify, begin)
            assert direct == other

    trial("pair", [ids[2], ids[1]], 500)
    trial("grid", ids[1:], 500, targets=grid, plugin=True)
    trial("tail", ids[1:], 500, offset=100, targets=grid)
    trial("none", ids[1:], 0, targets=grid)
    trial("all", ids[1:][::-1], 20000, plugin=True)
    trial("abort", [], 500, targets=dict(grid, expected=63), plugin=True)
    assert write(action="undo")["removed"] == ids
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=[os.environ["FORMO_INSPECTOR_WASM"]], heartbeat=True)
