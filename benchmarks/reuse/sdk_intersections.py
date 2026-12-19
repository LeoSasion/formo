# SPDX-License-Identifier: GPL-3.0-or-later
"""Pair queries on two placements of one 768-sided cylinder, headless, no graphics."""
import math
import os
from time import monotonic

from agent import encode, recipe, report, routes
from instances import digest
from samples import sample


def probes(targets):
    def cap(k):
        return {"kind": "face", "target": k, "index": 0}

    def line(a, b):
        return {"kind": "line", "points": [a, b]}

    hits, chords, guides = [], [], []
    for i in range(128):
        x, y = 3000*(i % 2) + 312, 27 + (i*31) % 250
        vertical = line([x, y, -100], [x, y, 2100])
        hits.append([cap(i % 2), vertical])
        horizontal = line([0, y, 0], [1, y, 0])
        chords.append([cap(i % 2), horizontal])
        guides.append([vertical, horizontal])
    return {
        "pierce1": {"targets": targets, "pairs": hits[:1]},
        "pierce128": {"targets": targets, "pairs": hits},
        "chords16": {"targets": targets, "pairs": chords[:16]},
        "cap": {"targets": targets, "pairs": [[cap(0), cap(0)]]},
        "separate": {"targets": targets, "pairs": [[cap(0), cap(1)]]},
        "guides128": {"pairs": guides},
    }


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
    assert len(set(ids)) == len(ids) == 2
    rev = initial["revision"]

    def trial(label, args, plugin=False):
        def run(revision):
            if plugin:
                return call({"action": "query", "base": revision, "arguments": args},
                            "formo.inspect.intersections")
            return call(recipe([{"op": "intersect_elements", **args}], base=revision))

        def verify(reply):
            assert reply["ok"] and not reply["events"] and reply["revision"] == rev, reply.get("error")
            value, = reply["results"]
            assert value["kind"] == "element_intersections"
            handles = value["targets"]
            names = []
            if "targets" in args:
                owner = handles[0]["owner"]
                for uid, hit in zip(ids, handles, strict=True):
                    assert list(hit["path"]) == [uid] and hit["owner"] == owner and hit["stamp"]
                names = [*ids, owner]
            else:
                assert not handles
            rows = value["items"]
            assert len(rows) == len(args["pairs"])
            for i, row in enumerate(rows):
                if label == "cap":
                    assert row["state"] == "planar_overlap" and len(row["regions"][0][0]) == 768
                    assert abs(row["area_m2"] - 384*math.sin(2*math.pi/768)) < 1e-7
                elif label == "separate":
                    assert row["state"] == "disjoint"
                elif label == "chords16":
                    assert not row["points"]
                    (a, b), = row["segments"]
                    y = (27+(i*31) % 250)/1000
                    assert a[0] < b[0] and abs(a[1]-y) < 1e-12 and abs(b[1]-y) < 1e-12
                    for p in (a, b):
                        assert p[2] == 0 and abs(math.hypot(p[0]-3*(i % 2), p[1])-1) < 9e-6
                else:
                    p, = row["points"]
                    assert not row["segments"]
                    assert math.dist(p, [(3000*(i % 2)+312)/1000, (27+(i*31) % 250)/1000, 0]) < 1e-12
            return {"digest": digest(value, names), "result_bytes": len(encode(value))}

        result = sample(f"{name}.{'plugin' if plugin else 'direct'}.{label}", run, verify, begin)
        assert "error" not in result, result
        return result

    for label, args in probes([{"id": uid} for uid in ids]).items():
        result = trial(label, args)
        if guest:
            assert trial(label, args, True) == result
    undone = call(recipe([], "undo", begin()))
    assert undone["ok"] and undone["events"][0]["changes"]["removed"] == ids
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=[os.environ["FORMO_INSPECTOR_WASM"]], heartbeat=True)
