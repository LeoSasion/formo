# SPDX-License-Identifier: GPL-3.0-or-later
"""Whole face-picking commands over dense, shared and perforated geometry."""
import json
import math
import os
from time import monotonic

from agent import ROOT, recipe, report, routes
from instances import digest
from samples import sample

TOOL = "formo.inspect.rays"
STEPS = json.loads((ROOT / "examples/model/cast-rays.json").read_bytes())["steps"]


def dense():
    rays = []
    for i in range(256):
        y = (i * 137 % 1907) - 951
        if i % 8 == 0:
            rays.append({"origin": [0, y, 4000], "direction": [0, 0, -1]})
        else:
            rays.append({"origin": [2000, 1125 if i % 8 == 1 else y, 600 + i * 3],
                         "direction": [-1, 0, 0]})
    return rays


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
        {"op": "box", "as": "unit", "size": [1000, 1000, 1000]},
        {"op": "make_component", "target": {"ref": "unit"}},
        *array,
    ], "apply", begin()))
    assert added["ok"], added.get("error")
    ids = added["events"][0]["changes"]["created"]
    rev = added["revision"]
    assert len(ids) == len(set(ids)) == 67
    boxes = [{"origin": [i * 2000 + 500, 500, 3000], "direction": [0, 0, -1]}
             for i in range(64)]

    def trial(label, indices, rays, plugin=False):
        args = {"targets": [{"id": ids[i]} for i in indices], "rays": rays}

        def verify(reply):
            assert reply["revision"] == rev and not reply["events"]
            if label == "abort":
                assert not reply["ok"] and not reply["results"]
                error = reply["error"]
                assert (error["code"], error["step"], error["item"]) == ("ray", 0, 2)
                return {"rays": 0, "digest": digest(error, [])}
            assert reply["ok"], reply.get("error")
            result, = reply["results"]
            rows = result["items"]
            assert result["kind"] == "ray_hits" and len(rows) == len(rays)
            for i, (r, hit) in enumerate(zip(rays, rows, strict=True)):
                if (label == "dense" and i % 8 == 1) or (label == "hole" and i == 2):
                    assert hit is None
                    continue
                assert hit["front"] and isinstance(hit["face"], int)
                t, p, n = hit["distance_m"], hit["point"], hit["normal"]
                assert abs(math.hypot(*n) - 1) < 1e-12
                q = [x / 1000 + u * t for x, u in zip(r["origin"], r["direction"], strict=True)]
                assert math.dist(q, p) < 1e-12
                if label == "dense":
                    assert hit["id"] == ids[2] and 0 <= hit["face"] < 770
                    if i % 8 == 0:
                        assert abs(t - 2) < 1e-12 and list(n) == [0., 0., 1.]
                    else:
                        assert abs(math.hypot(*p[:2]) - 1) < 8.5e-6 and p[0] > 0 and n[0] > 0
                elif label == "hole":
                    assert hit["id"] == ids[int(i == 1)] and t == [1.75, 5., None, 1.][i]
                    assert hit["face"] == [1, 0, None, 8][i]
                else:
                    assert hit["id"] == ids[3+i] and t == 2 and hit["face"] == 0
            return {"rays": len(rows), "digest": digest(reply["results"], ids)}

        step = {"op": "cast_rays", **args}
        ref = sample(name + "." + label, lambda base: call(recipe([step], base=base)), verify, begin)
        if guest and plugin:
            other = sample(name + ".plugin-" + label,
                           lambda base: call({"action": "query", "arguments": args, "base": base}, TOOL),
                           verify, begin)
            assert ref == other

    trial("single", [3], boxes[:1])
    trial("dense", [2], dense(), True)
    trial("hole", [1, 0], STEPS[-1]["rays"], True)
    trial("array", range(3, 67), boxes, True)
    trial("abort", [2], boxes[:2] + [dict(boxes[0], direction=[0, 0, 0])], True)
    undone = call(recipe([], "undo", begin()))
    assert undone["events"][0]["changes"]["removed"] == ids
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=[os.environ["FORMO_INSPECTOR_WASM"]], heartbeat=True)
