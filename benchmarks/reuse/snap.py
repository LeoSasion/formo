# SPDX-License-Identifier: GPL-3.0-or-later
"""Complete nearest feature calls. Compare geometric and guest results."""
import json
import math
import os
from ctypes import c_float
from time import monotonic

from agent import ROOT, recipe, report, routes
from instances import digest
from samples import sample

TOOL = "formo.inspect.snap"
STEPS = json.loads((ROOT / "examples/model/snap-points.json").read_bytes())["steps"]


def wires():
    # Each crossing belongs to two segments without a shared vertex.
    lines = []
    for k in range(256):
        s = (k - 128) * 20
        lines.extend([[-3000, s, 0], [3000, s, 0], [s, -3000, 0], [s, 3000, 0]])
    return {"op": "linework", "points": lines, "edges": [[i, i+1] for i in range(0, len(lines), 2)]}


def dense():
    points = []
    for i in range(256):
        theta = (i * 157 + .29) * math.tau / 768
        radius = 1100 if i % 8 == 1 else 1000
        points.append([round(radius * math.cos(theta), 5), round(radius * math.sin(theta), 5),
                       450 + 4 * i])
    return points


def exercise(name, call, guest=False, report_child=None, refresh=None):
    tick = 0.
    rev = call(recipe())["revision"]

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 1:
            refresh()
            tick = monotonic()
        return rev

    array = [{"op": "instance", "target": {"ref": "unit"},
              "origin": [2000 * i, 0, 0]} for i in range(1, 64)]
    added = call(recipe([
        *STEPS[:3],
        {"op": "cylinder", "radius": 1000, "height": 2000, "segments": 768},
        wires(),
        {"op": "box", "as": "unit", "size": [1000, 1000, 1000]},
        {"op": "make_component", "target": {"ref": "unit"}},
        *array,
    ], "apply", begin()))
    assert added["ok"], added.get("error")
    ids = added["events"][0]["changes"]["created"]
    rev = added["revision"]
    assert len(ids) == len(set(ids)) == 68

    def trial(label, indices, points, tolerance, plugin=True, **extra):
        args = {"targets": [{"id": ids[i]} for i in indices], "points": points,
                "tolerance": tolerance, **extra}

        def verify(reply):
            assert reply["revision"] == rev and not reply["events"]
            if label == "abort":
                assert not reply["ok"] and not reply["results"]
                error = reply["error"]
                assert (error["code"], error["step"], error["item"]) == ("range", 0, 1)
                return {"probes": 0, "digest": digest(error, [])}
            assert reply["ok"], reply.get("error")
            result, = reply["results"]
            rows = result["items"]
            assert result["kind"] == "snaps" and len(rows) == len(points)
            for i, (p, hit) in enumerate(zip(points, rows, strict=True)):
                if (label == "dense" and i % 8 == 1) or (label == "hole" and i == 3):
                    assert hit is None
                    continue
                assert hit is not None and 0 <= hit["parameter"] <= 1 and not hit["hidden"]
                assert 0 <= hit["distance_m"] <= tolerance * .001
                q = [v * .001 for v in p]
                assert abs(math.dist(q, hit["point"]) - hit["distance_m"]) < 1e-12
                if label == "dense":
                    assert hit["id"] == ids[2] and hit["feature"] == "edge" and hit["soft"]
                    assert abs(math.hypot(*hit["point"][:2]) - 1) < 1e-6
                    assert .0023 < hit["distance_m"] < .0025 and abs(q[2] - hit["point"][2]) < 1e-12
                elif label == "hole":
                    assert hit["id"] == ids[int(i == 4)]
                    assert hit["feature"] == ["vertex", "midpoint", "edge", None, "midpoint"][i]
                elif label == "wires":
                    assert hit["id"] == ids[3] and hit["feature"] == "edge"
                    # At a nominal crossing the two stored f32 coordinates
                    # can have different offsets to the f64 probe.
                    dx, dy = (abs(v - c_float(v).value) for v in q[:2])
                    horizontal, vertical = (math.hypot(d, q[2]) for d in (dy, dx))
                    expected = 2*i if horizontal <= vertical else 2*188+1
                    assert hit["edge"] == expected and hit["vertex"] is None
                    assert abs(hit["distance_m"] - math.hypot(min(dx, dy), .002)) < 1e-15
                elif label == "array":
                    assert hit["id"] == ids[4+i] and hit["feature"] == "midpoint"
                    assert list(hit["point"]) == [2*i+.5, 0, 1]
                else:
                    assert hit["id"] == ids[4] and hit["feature"] == "vertex"
                    assert list(hit["point"]) == [0, 0, 1] and hit["vertex"] is not None
            return {"probes": len(rows), "digest": digest(reply["results"], ids)}

        step = {"op": "snap_points", **args}
        ref = sample(name + "." + label, lambda base: call(recipe([step], base=base)), verify, begin)
        if guest and plugin:
            other = sample(name + ".plugin-" + label,
                           lambda base: call({"action": "query", "arguments": args, "base": base}, TOOL),
                           verify, begin)
            assert ref == other

    trial("single", [4], [[1, 1, 1000]], 2, False, feature="vertex")
    trial("dense", [2], dense(), 4)
    trial("hole", [0, 1], STEPS[-2]["points"], 5)
    trial("wires", [3], [[1200, (i-128)*20, 2] for i in range(64)], 3, feature="edge")
    trial("array", range(4, 68), [[2000*i+500, 0, 1001] for i in range(64)], 2, feature="midpoint")
    trial("abort", [2], [[0, 0, 0], [0, 0, 1e14]], 3)
    undone = call(recipe([], "undo", begin()))
    assert undone["events"][0]["changes"]["removed"] == ids
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=[os.environ["FORMO_INSPECTOR_WASM"]], heartbeat=True)
