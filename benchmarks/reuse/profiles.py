# SPDX-License-Identifier: GPL-3.0-or-later
"""Editable horizontal slabs across real sessions. Validate undo/redo outside timing."""
from __future__ import annotations

import json
import math
import os
import sys

from agent import ROOT, recipe, report, routes
from instances import digest
from samples import sample


def courtyard():
    return json.loads((ROOT / "examples/model/courtyard.json").read_text("utf-8"))["steps"]


def grid(width, height):
    def rect(x, y, w, h):
        return [[x, y], [x+w, y], [x+w, y+h], [x, y+h]]

    steps = courtyard()
    steps[0]["vertices"] = rect(0, 0, 2000*(width+1), 2000*(height+1))
    steps[0]["holes"] = [rect(x*1000, y*1000, 1000, 1000)
                         for y in range(1, 2*height, 2) for x in range(1, 2*width, 2)]
    return steps


def outline(n):
    steps = courtyard()[:3]
    shape = steps[0]
    shape.pop("holes")
    shape["vertices"] = [[round(10000 * math.cos(math.tau*i/n), 4),
                          round(10000 * math.sin(math.tau*i/n), 4)] for i in range(n)]
    return steps


def exercise(name, call, guest=False, report_child=None):
    rev = call(recipe())["revision"]

    def bench(label, invoke, verify):
        values = sample(name + "." + label, invoke, verify, lambda: rev)
        assert "digest" in values, (label, values)
        return values

    def restore(reply):
        nonlocal rev
        changes = reply["events"][0]["changes"]
        back = call(recipe(action="undo", base=reply["revision"]))
        assert back["ok"] and back["events"][0]["changes"]["removed"] == changes["created"]
        assert call(recipe([{"op": "list"}]))["results"][0]["total"] == 0
        redo = call(recipe(action="redo", base=back["revision"]))
        assert redo["ok"] and redo["events"][0]["changes"] == changes
        again = call(recipe(action="undo", base=redo["revision"]))
        assert again["ok"]
        rev = again["revision"]

    for label, steps, area in [("corners512", outline(512), None),
                               ("courtyard", courtyard(), 37), ("grid", grid(8, 4), 148)]:
        holes = steps[0].get("holes", [])
        n = len(steps[0]["vertices"]) + sum(map(len, holes))

        def check(reply):
            assert reply["ok"], reply.get("error")
            ids = reply["events"][0]["changes"]["created"]
            rows = reply["results"]
            assert len(ids) == 1 and rows[0]["object"]["id"] == rows[1]["object"]["id"] == ids[0]
            m = rows[2]["geometry"]
            assert (m["vertices"], m["edges"], m["faces"]) == (n * 2, n * 3, n + 2)
            if area is not None:
                topo = rows[3]["topology"]
                assert topo["watertight"] and math.isclose(topo["volume_m3"], area*.25)
                top, = rows[4]["items"]
                assert top["holes"] == len(holes) and math.isclose(top["area_m2"], area)
                assert rows[5]["loops"] == 1 + len(holes) and math.isclose(rows[5]["area_m2"], area)
            restore(reply)
            return {"faces": n + 2, "holes": len(holes), "digest": digest(rows, ids)}

        bench(label, lambda base: call(recipe(steps, "apply", base)), check)

    bad = dict(courtyard()[0], **{"as": "bad"}, holes=[[[0, 0], [30, 0], [30, 50]]])
    invalid = [*courtyard()[:2], bad]

    def abort(answer):
        assert not answer["ok"] and not answer["events"] and not answer["results"]
        assert answer["revision"] == rev and answer["error"]["code"] == "polygon"
        assert answer["error"]["step"] == 2
        assert call(recipe([{"op": "list"}]))["results"][0]["total"] == 0
        return {"digest": digest(answer["error"], [])}

    bench("abort", lambda base: call(recipe(invalid, "apply", base)), abort)
    steps = [*courtyard()[:2], {"op": "make_component", "target": {"ref": "floor"}},
             {"op": "instance", "target": {"ref": "floor"}, "origin": [1000, -2000, 6000]}]
    ready = call(recipe(steps, "apply", rev))
    assert ready["ok"], ready.get("error")
    ids = ready["events"][0]["changes"]["created"]
    assert len(ids) == 2
    rev = ready["revision"]
    queries = [{"op": "inspect", "target": {"id": uid}} for uid in ids]

    def validate(reply):
        assert reply["ok"] and reply["revision"] == rev and not reply["events"]
        for uid, row in zip(ids, reply["results"], strict=True):
            assert uid == row["id"] and math.isclose(row["topology"]["volume_m3"], 9.25)
        return {"digest": digest(reply["results"], ids)}

    direct = bench("inspect", lambda base: call(recipe(queries, base=base)), validate)
    if guest:
        plugin = bench("wasm", lambda base: call(
            {"action": "query", "base": base, "arguments": {"ids": ids}}, "formo.inspect.solids"), validate)
        assert plugin == direct

    def step(reply):
        assert reply["ok"] and not reply["events"] and reply["revision"] == rev
        row, = reply["results"]
        assert row["text"].count("ADVANCED_FACE(") == row["faces"] == 16
        assert math.isclose(row["volume_m3"], 9.25)
        # The STEP header includes a timestamp. Compare the decoded response
        # and entity counts. Entity ordering is not a persistent identifier.
        return {"digest": digest({k: v for k, v in row.items() if k != "text"}, ids),
                "faces": row["faces"]}

    query = [{"op": "export_step", "target": {"id": ids[-1]}}]
    bench("step", lambda base: call(recipe(query, base=base)), step)
    restore(ready)
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    if sys.argv[1:] == ["--fixtures"]:
        print(json.dumps({"courtyard": courtyard(), "row2": grid(2, 1),
                          "row4": grid(4, 1), "row16": grid(16, 1), "row32": grid(32, 1),
                          "column32": grid(1, 32), "grid": grid(8, 4), "corners512": outline(512)}))
    else:
        routes(exercise, extra_plugins=[os.environ["FORMO_INSPECTOR_WASM"]])
