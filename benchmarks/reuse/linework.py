# SPDX-License-Identifier: GPL-3.0-or-later
"""Measure one complete wire commit. Check the published graph and history after timing."""
import os
from time import monotonic

from agent import recipe, report, routes
from instances import digest
from samples import sample

TOOL = "formo.levels.grid_lines"


def grid(stations):
    # Build index pairs independently of the guest's order for local points.
    ids, edges = {}, []

    def point(x, y):
        p = (x, y, 0)
        return ids.setdefault(p, len(ids))

    for x in stations:
        edges.append([point(x, stations[0]), point(x, stations[-1])])
    for y in stations:
        edges.append([point(stations[0], y), point(stations[-1], y)])
    return {"name": "Grid", "points": list(ids), "edges": edges}


def exercise(name, call, guest=False, report_child=None, refresh=None):
    tick = 0.
    rev = call(recipe())["revision"]

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 1:
            refresh()
            tick = monotonic()
        return rev

    def history(action):
        nonlocal rev
        result = call(recipe([], action, begin()))
        assert result["ok"] and result["revision"] != rev, result.get("error")
        rev = result["revision"]
        event, = result["events"]
        return event["changes"]

    def trial(label, graph, count, plugin=None):
        steps = [{"op": "linework", "as": "wire", **graph},
                 {"op": "measure", "target": {"ref": "wire"}}]
        if not count:
            steps.insert(0, {"op": "box", "size": [1000] * 3})

        def verify(reply):
            nonlocal rev
            if not count:
                assert not reply["ok"] and not reply["events"] and not reply["results"]
                err = reply["error"]
                assert (err["code"], err["step"], err["item"]) == ("edge", 1, 1)
                assert reply["revision"] == rev and call(recipe([{"op": "list"}]))["results"][0]["total"] == 0
                return {"edges": 0, "digest": digest(err, [])}
            assert reply["ok"] and reply["revision"] != rev, reply.get("error")
            rev = reply["revision"]
            event, = reply["events"]
            uid, = event["changes"]["created"]
            made, measure = reply["results"]
            assert made["object"]["id"] == uid == measure["id"]
            mesh = measure["geometry"]
            assert (mesh["vertices"], mesh["edges"], mesh["faces"]) == (len(graph["points"]), count, 0)
            read = call(recipe([{"op": op, "target": {"id": uid}} for op in ("measure", "inspect")],
                               base=begin()))
            assert read["ok"] and not read["events"] and read["revision"] == rev, read.get("error")
            current, view = read["results"]
            assert current == measure
            t = view["topology"]
            assert t["loose_edges"] == count and not t["watertight"] and t["volume_m3"] is None
            assert history("undo")["removed"] == [uid]
            assert history("redo") == event["changes"]
            assert history("undo")["removed"] == [uid]
            return {"edges": count, "digest": digest([made, measure, view, event["changes"]], [uid])}

        direct = sample(name + "." + label, lambda base: call(recipe(steps, "apply", base)), verify, begin)
        if guest and plugin:
            wasm = sample(name + ".plugin-" + label, lambda base: call(
                {"action": "apply", "base": base, "arguments": plugin}, TOOL), verify, begin)
            assert direct == wasm

    trial("single", {"points": [[0, 0, 0], [2000, 1000, 0]]}, 1)
    stations = [i * 3000 for i in range(128)]
    trial("grid", grid(stations), 256, {"x_mm": stations, "y_mm": stations})
    trial("dense", {"points": [[i % 4 * 1000, i % 100 * 100, i * 1000] for i in range(4096)]}, 4095)
    trial("abort", {"points": [[0, 0, 0], [1000, 0, 0]], "edges": [[1, 0], [0, 1]]}, 0)
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=[os.environ["FORMO_LEVELS_WASM"]], heartbeat=True)
