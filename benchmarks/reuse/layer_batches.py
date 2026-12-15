# SPDX-License-Identifier: GPL-3.0-or-later
"""Exercise layer ownership and event history on the same five modeling routes."""
from __future__ import annotations

import json
from pathlib import Path

from agent import DIMS, GUEST, recipe, report, routes, walls
from instances import digest
from samples import sample


def exercise(name, call, guest=False, report_child=None):
    path = Path(__file__).resolve().parents[2] / "examples/model/layers.json"
    steps = json.loads(path.read_text("utf8"))["steps"]
    query = recipe([{"op": "layers"}, {"op": "list"}])
    empty = call(query)
    rev = empty["revision"]
    assert empty["ok"] and empty["results"][0]["total"] == 1 and not empty["results"][1]["items"]

    def measure(case, run, verify):
        result = sample(f"{name}.{case}", run, verify, lambda: rev)
        assert "error" not in result
        return result

    def check(reply, ids):
        assert reply["ok"] and not reply["events"]
        layers, groups = reply["results"][-2:]
        assert layers["active"] == "一层" and layers["total"] == 3
        assert [x["name"] for x in layers["items"]] == ["Layer 0", "一层", "待复核"]
        a, b, c = groups["items"]
        assert [obj["layer"] for obj in (a, b, c)] == [None, "一层", "待复核"]
        assert [obj["id"] for obj in (a, b, c)] == ids
        assert b["prototype_id"] == c["prototype_id"] == ids[1]
        return {"digest": digest(reply["results"], ids)}

    def preview(r):
        assert r["revision"] == rev
        result = check(r, [f"preview:{i}" for i in range(3)])
        assert call(query) == empty
        return result

    expected = measure("preview", lambda base: call(recipe(steps, "preview", base)), preview)

    def replay(r, reset):
        nonlocal rev
        assert r["ok"] and len(r["events"]) == 1 and rev != r["revision"]
        changes = r["events"][0]["changes"]
        u = call(recipe(action="undo", base=r["revision"]))
        assert u["ok"] and u["events"][0]["changes"]["removed"] == changes["created"]
        if "active_layer" in changes:
            assert u["events"][0]["changes"]["active_layer"]["after"] == changes["active_layer"]["before"]
        if "layers_added" in changes:
            assert u["events"][0]["changes"]["layers_removed"] == changes["layers_added"]
        assert call(query)["results"] == reset
        redo = call(recipe(action="redo", base=u["revision"]))
        assert redo["ok"] and redo["events"][0]["changes"] == changes
        u = call(recipe(action="undo", base=redo["revision"]))
        assert u["ok"] and call(query)["results"] == reset
        rev = u["revision"]

    def created(r):
        changes = r["events"][0]["changes"]
        ids = changes["created"]
        assert len(set(ids)) == 3 and changes["layers_added"] == ["一层", "待复核"]
        assert changes["active_layer"] == {"before": "Layer 0", "after": "一层"}
        assert digest(r["results"], ids) == expected["digest"]
        check(call(query), ids)
        replay(r, empty["results"])
        return {"digest": digest([r["results"], changes], ids)}

    measure("create", lambda base: call(recipe(steps, "apply", base)), created)
    fixture = call(recipe(steps, "apply", rev))
    ids = fixture["events"][0]["changes"]["created"]
    rev = fixture["revision"]
    state = call(query)
    check(state, ids)
    initial = state["results"]
    edit = [{"op": "assign_layer", "target": {"id": ids[2]}, "layer": "Layer 0"},
            {"op": "activate_layer", "name": "待复核"},
            {"op": "find_objects", "filter": {"layer": "Layer 0"}}]

    def reassigned(r):
        changes = r["events"][0]["changes"]
        assert changes["updated"] == ids[-1:] and changes["active_layer"]["after"] == "待复核"
        assert [x["id"] for x in r["results"][-1]["items"]] == [ids[0], ids[2]]
        replay(r, initial)
        return {"digest": digest([r["results"], changes], ids)}

    measure("edit", lambda base: call(recipe(edit, "apply", base)), reassigned)
    pending = [*edit, {"op": "define_layer", "name": "暂存"},
               {"op": "activate_layer", "name": "不存在"}]

    def abort(r):
        assert not r["ok"] and not r["events"] and not r["results"] and rev == r["revision"]
        assert r["error"]["code"] == "missing_layer" and r["error"]["step"] == 4
        assert call(query)["results"] == initial
        return {"intact": True, "step": 4, "code": r["error"]["code"]}

    measure("abort", lambda base: call(recipe(pending, "apply", base)), abort)

    def wall(r):
        uid, = r["events"][0]["changes"]["created"]
        assert r["results"][0]["object"]["layer"] == "一层"
        replay(r, initial)
        return {"digest": digest(r["results"], ids + [uid])}

    direct = measure("wall", lambda base: call(recipe(walls(1), "apply", base)), wall)
    if guest:
        other = measure("guest", lambda base: call({"action": "apply", "base": base, "arguments": DIMS}, GUEST), wall)
        assert direct == other
    assert call(recipe(action="undo", base=rev))["ok"]
    assert call(query)["results"] == empty["results"]
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise)
