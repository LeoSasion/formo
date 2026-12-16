# SPDX-License-Identifier: GPL-3.0-or-later
"""Real requests on two occurrences of one cylinder, all times are whole calls."""
import math
import os
from time import monotonic

from agent import encode, recipe, report, routes
from instances import digest
from samples import sample


def exercise(name, call, guest=False, report_child=None, refresh=None):
    base = call(recipe())["revision"]
    made = call(recipe([
        {"op": "cylinder", "as": "p", "radius": 1000, "height": 2000, "segments": 768},
        {"op": "make_component", "target": {"ref": "p"}},
        {"op": "instance", "target": {"ref": "p"}, "origin": [3000, 0, 0]},
    ], "apply", base))
    assert made["ok"] and len(made["events"]) == 1
    ids = made["events"][0]["changes"]["created"]
    targets = [{"id": uid} for uid in ids]
    assert len(set(ids)) == len(ids) == 2
    rev = made["revision"]
    tick = 0.

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 1:
            refresh()
            tick = monotonic()
        return rev

    levels = [{"origin": [0, 125 + 55*i, 0], "normal": [0, 3, 0]} for i in range(12)]
    top = [{"origin": [0, 0, 1000], "normal": [0, 0, 1]}]
    cap = [{"kind": "face", "index": 0}]
    edges = [{"kind": "edge", "index": i} for i in range(16)]
    cases = {
        "vertical": {"targets": targets, "planes": levels[:1]},
        "twelve": {"targets": targets, "planes": levels},
        "horizontal": {"targets": targets, "planes": top},
        "edges": {"target": targets[0], "elements": edges},
        "cap": {"target": targets[0], "elements": cap},
    }

    def trial(label, args, plugin=False):
        sliced = "planes" in args
        step = {"op": "intersect_planes" if sliced else "adjacency", **args}
        cmd = "formo.inspect." + ("sections" if sliced else "adjacency")

        def execute(revision):
            if plugin:
                return call({"action": "query", "base": revision, "arguments": args}, cmd)
            return call(recipe([step], base=revision))

        def verify(reply):
            assert reply["ok"] and not reply["events"] and reply["revision"] == rev, reply.get("error")
            row, = reply["results"]
            handles = row["targets"] if sliced else [row["handle"]]
            owner = handles[0]["owner"]
            for uid, h in zip(ids if sliced else ids[:1], handles, strict=True):
                assert list(h["path"]) == [uid] and h["owner"] == owner and h["stamp"] == handles[0]["stamp"]
            error = 0.
            if sliced:
                for plane, item in zip(args["planes"], row["items"], strict=True):
                    assert len(item["cuts"]) == 2
                    for i, cut in enumerate(item["cuts"]):
                        loop, = cut["contours"]
                        count = 768 if label == "horizontal" else 4
                        assert len(cut["points"]) == len(cut["segments"]) == len(loop["segments"]) == count
                        assert not cut["ambiguous_faces"] and not cut["coplanar_faces"]
                        y = plane["origin"][1]/1000
                        if label == "horizontal":
                            area = 768 * math.sin(2*math.pi/768)/2
                        else:
                            # Difference from the ideal circle includes intentional faceting.
                            area = 4 * math.sqrt(1 - y*y)
                        error = max(error, abs(loop["signed_area_m2"] - area))
                        for p in cut["points"]:
                            assert p["source"]["kind"] == "edge"
                            x, v, z = p["point"]
                            assert abs(math.hypot(x - i*3, v) - 1) < 8.5e-6
                            assert abs(z - 1 if label == "horizontal" else v - y) < 1e-12
                assert error < (1e-7 if label == "horizontal" else 6e-5)
            else:
                for seed, item in zip(args["elements"], row["items"], strict=True):
                    assert seed == item["source"]
                    if label == "cap":
                        assert all(len(item[key]) == 768 for key in ("vertices", "edges", "faces", "uses"))
                    else:
                        assert len(item["faces"]) == len(item["uses"]) == 2
                        assert len(item["edges"]) == 4
            return {"digest": digest(row, [*ids, owner]), "max_area_error_m2": error,
                    "response_bytes": len(encode(row))}

        result = sample(f"{name}.{'plugin' if plugin else 'direct'}.{label}", execute, verify, begin)
        assert "error" not in result
        return result

    for label, args in cases.items():
        reference = trial(label, args)
        if guest:
            assert trial(label, args, True) == reference
    undone = call(recipe([], "undo", begin()))
    assert undone["ok"] and undone["events"][0]["changes"]["removed"] == ids
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=[os.environ["FORMO_INSPECTOR_WASM"]], heartbeat=True)
