# SPDX-License-Identifier: GPL-3.0-or-later
"""Scoped surface probes over committed shared geometry. Setup edits are untimed."""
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

    def edit(steps=(), action="apply"):
        nonlocal rev
        reply = call(recipe(steps, action, begin()))
        assert reply["ok"] and len(reply["events"]) == 1, reply.get("error")
        rev = reply["revision"]
        return reply["events"][0]["changes"]

    ids = edit([
        {"op": "define_material", "name": "Clay", "rgb": [204, 120, 60]},
        {"op": "cylinder", "as": "body", "radius": 1000, "height": 2000, "segments": 768},
        {"op": "make_component", "target": {"ref": "body"}},
        {"op": "instance", "target": {"ref": "body"}, "origin": [3000, 0, 0]},
    ])["created"]
    assert len(set(ids)) == len(ids) == 2
    targets = [{"id": uid} for uid in ids]
    last = targets[-1]
    # Alternate cap interiors and sides away from the cylinder seam.
    probes, rays = [], []
    for i in range(64):
        x = i % 2 * 3000
        y = 41 + (i * 13) % 450
        top = i % 4 < 2
        p = [x + 145, y, 8000] if top else [x + 1400, y, 1000]
        probes.append(p)
        rays.append({"origin": p, "direction": [0, 0, -1] if top else [-1, 0, 0],
                     "max_distance": 8100 if top else 2700})

    def trial(label, op="nearest", n=16, handles=False, change=None, plugin=False):
        cycle, height, delta = -1, 2., 0.
        cold_results = []
        params = {"targets": targets, "points" if op == "nearest" else "rays":
                  probes[:n] if op == "nearest" else rays[:n]}
        if handles:
            params["with_handles"] = True
        step = {"op": {"nearest": "nearest_surfaces", "trace": "trace_rays", "rays": "cast_rays"}[op], **params}

        def prepare():
            nonlocal cycle, height, delta
            cycle += 1
            if change:
                if cycle:
                    edit(action="undo")
                action = dict(change, target=last)
                if label == "new-geometry":
                    height = 2.5 + cycle * .25
                    action["height"] = int(height * 1000)
                if label == "move":
                    delta = .125
                affected = edit([action])["updated"]
                assert affected == (ids if label == "new-geometry" else ids[1:])
            return begin()

        def execute(base):
            if plugin:
                return call({"action": "query", "base": base, "arguments": params}, "formo.inspect." + op)
            return call(recipe([step], base=base))

        def verify(reply):
            assert reply["ok"] and not reply["events"] and reply["revision"] == rev, reply.get("error")
            value, = reply["results"]
            rows = value["items"]
            assert len(rows) == n
            symbols = ids[:]
            if op != "rays":
                a, b = value["targets"]
                assert a["owner"] == b["owner"]
                symbols.append(a["owner"])
                for ref, uid in zip((a, b), ids, strict=True):
                    assert list(ref["path"]) == [uid] and bool(ref.get("stamp")) == handles
                if handles:
                    assert a["stamp"] == b["stamp"]
            for i, row in enumerate(rows):
                chosen = i % 2
                x, y, z = (v / 1000 for v in probes[i])
                base = delta * chosen
                if op == "nearest":
                    # A probe beyond a convex rim can project onto the
                    # common vertical edge of two neighboring wall faces.
                    assert row["ties"] == 1 or (i % 4 >= 2 and row["ties"] == 2), (i, row)
                    hits = [row["hit"]]
                elif op == "trace":
                    assert row["total"] == len(row["hits"]) == 2
                    hits = row["hits"]
                else:
                    hits = [row]
                for j, hit in enumerate(hits):
                    if op == "rays":
                        assert hit["id"] == ids[chosen]
                    else:
                        assert hit["target"] == chosen
                    if op != "nearest":
                        assert hit["front"] == (not j)
                    assert 0 <= hit["face"] < 770 and abs(math.hypot(*hit["normal"])-1) < 1e-12
                    p = hit["point"]
                    if i % 4 < 2:
                        assert math.dist(p, (x, y, base + (0 if j else height))) < 1e-11
                    else:
                        assert abs(p[2] - z) < 1e-11
                        assert abs(math.hypot(p[0] - 3*chosen, p[1]) - 1) < 8.5e-6
                    assert abs(math.dist(p, (x, y, z)) - hit["distance_m"]) < 1e-11
            if label == "new-geometry":
                # A distinct source for every measured cold read. Enforce
                # point oracle above. Preserve each distinct result for
                # comparison with the same height in other builds.
                cold_results.append({"height_m": height, "digest": digest(value, symbols)})
                return {"count": n, "new_source": True}
            return {"count": n, "digest": digest(value, symbols), "bytes": len(encode(value))}

        result = sample(f"{name}.{'plugin' if plugin else 'direct'}.{label}", execute, verify, prepare,
                        **({"per_height_with_warmup": cold_results} if change and label == "new-geometry" else {}))
        assert "error" not in result
        if change:
            edit(action="undo")
        return result

    trial("new-geometry", change={"op": "set_component_height", "expected": 2})
    reference = trial("nearest")
    trial("one", n=1)
    trial("trace", "trace")
    trial("cast", "rays")
    trial("nearest64", n=64)
    trial("trace64", "trace", 64)
    trial("handles", handles=True)
    assert trial("paint", change={"op": "paint", "material": "Clay"}) == reference
    trial("move", change={"op": "translate", "delta": [0, 0, 125]})
    assert trial("restored") == reference
    if guest:
        assert trial("nearest", plugin=True) == reference
        trial("trace", "trace", plugin=True)
    assert edit(action="undo")["removed"] == ids
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=[os.environ["FORMO_INSPECTOR_WASM"]], heartbeat=True)
