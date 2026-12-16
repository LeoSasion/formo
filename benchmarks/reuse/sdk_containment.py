# SPDX-License-Identifier: GPL-3.0-or-later
"""Release geometry queries and selected output sizes, across the same five host routes."""
import math
import os
from time import monotonic

from agent import encode, recipe, report, routes
from instances import digest
from samples import sample


def exercise(name, call, guest=False, report_child=None, refresh=None):
    rev = call(recipe())["revision"]
    tick = 0.

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 1:
            refresh()
            tick = monotonic()
        return rev

    initial = call(recipe([
        {"op": "cylinder", "as": "p", "radius": 1000, "height": 2000, "segments": 768},
        {"op": "make_component", "target": {"ref": "p"}},
        {"op": "instance", "target": {"ref": "p"}, "origin": [3000, 0, 0]},
    ], "apply", begin()))
    assert initial["ok"] and len(initial["events"]) == 1
    ids = initial["events"][0]["changes"]["created"]
    targets = [{"id": uid} for uid in ids]
    assert len(set(ids)) == len(ids) == 2
    rev = initial["revision"]
    points = []
    for i in range(128):
        center = 3000*(i//4 % 2)
        y = 27 + (i*31) % 250
        points.append([[center+312, y, 1000], [center-312, y, 2000],
                       [center+1400, y, 1000], [center+870, 870, 1000]][i % 4])
    cases = {
        "mixed16": {"points": points[:16]},
        "mixed128": {"points": points},
        "far128": {"points": [[x, y, 5000] for x, y, _ in points]},
        "handles": {"points": points[:16], "with_handles": True},
        "graph": {"planes": [{"origin": [0, 0, 1000], "normal": [0, 0, 1]}]},
        "measures": {"planes": [{"origin": [0, 0, 1000], "normal": [0, 0, 1]}], "output": "measures"},
    }

    def trial(label, probes, plugin=False):
        sliced = "planes" in probes
        args = {"targets": targets, **probes}
        step = {"op": "intersect_planes" if sliced else "classify_points", **args}
        cmd = "formo.inspect." + ("sections" if sliced else "classify")

        def execute(revision):
            if plugin:
                return call({"action": "query", "base": revision, "arguments": args}, cmd)
            return call(recipe([step], base=revision))

        def verify(reply):
            assert reply["ok"] and not reply["events"] and reply["revision"] == rev, reply.get("error")
            value, = reply["results"]
            owner = value["targets"][0]["owner"]
            for uid, hit in zip(ids, value["targets"], strict=True):
                assert list(hit["path"]) == [uid] and hit["owner"] == owner
                assert bool(hit.get("stamp")) == (sliced or label == "handles")
            rows = value["items"]
            if sliced:
                assert len(rows) == 1 and len(rows[0]["cuts"]) == 2
                for cut in rows[0]["cuts"]:
                    loop, = cut["contours"]
                    if label == "graph":
                        assert len(loop["segments"]) == len(cut["points"]) == len(cut["segments"]) == 768
                    else:
                        assert loop["segments"] == cut["points"] == cut["segments"] == 768
                    assert abs(loop["signed_area_m2"] - 384 * math.sin(2*math.pi/768)) < 1e-7
            else:
                assert len(rows) == len(probes["points"])
                for i, row in enumerate(rows):
                    states = ["outside"]*2
                    chosen = i//4 % 2
                    if label != "far128":
                        states[chosen] = ["inside", "boundary", "outside", "outside"][i % 4]
                    assert [r["state"] for r in row["relations"]] == states
                    if states[chosen] == "boundary":
                        near = row["relations"][chosen]["nearest"]
                        assert near["ties"] == 1 and near["hit"]["target"] == chosen
                        assert near["hit"]["distance_m"] == 0. and near["hit"]["normal"][2] == 1.
            result = {"digest": digest(value, [*ids, owner]), "result_bytes": len(encode(value))}
            if sliced:
                result["contour_metrics"] = [[c["length_m"], c["signed_area_m2"]]
                                             for cut in rows[0]["cuts"] for c in cut["contours"]]
            return result

        result = sample(f"{name}.{'plugin' if plugin else 'direct'}.{label}", execute, verify, begin)
        assert "error" not in result
        return result

    results = {}
    for label, args in cases.items():
        results[label] = trial(label, args)
        if guest:
            assert trial(label, args, True) == results[label]
    assert results["graph"]["contour_metrics"] == results["measures"]["contour_metrics"]
    undone = call(recipe([], "undo", begin()))
    assert undone["ok"] and undone["events"][0]["changes"]["removed"] == ids
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=[os.environ["FORMO_INSPECTOR_WASM"]], heartbeat=True)
