# SPDX-License-Identifier: GPL-3.0-or-later
"""Measure one object-state transaction. Query flags and replay after each call."""
import json
from time import monotonic

from agent import ROOT, recipe, report, routes
from bulk_edits import edit
from instances import digest
from samples import sample

GRID = json.loads((ROOT / "examples/model/column-grid.json").read_bytes())["steps"][:5]
TOOL = "formo.example.object_state"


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
        r = call(recipe(steps, action, begin()))
        assert r["ok"], r.get("error")
        rev = r["revision"]
        return r["events"][0]["changes"]

    ids = write(GRID)["created"]
    source, *grid = ids
    assert len(set(ids)) == len(ids) == 5001
    all_placed = {"filter": {"layer": "东区"}, "expected": 5000}
    floor = {"filter": {"origin": {"min": [4000, -76000, 6000], "max": [100000, 0, 6000]}},
             "expected": 500}

    def trial(label, operation, targets, expected):
        nonlocal rev
        assert operation in {"lock", "unlock", "hide", "show"}
        field = "locked" if operation in ("lock", "unlock") else "hidden"
        value = operation in ("lock", "hide")
        step = edit(targets, {"op": "set_" + field, field: value})
        query = [{"op": "get", "target": {"id": uid}} for uid in
                 (source, expected[0], expected[len(expected) // 2], expected[-1])]
        query.extend([{"op": "find_objects", "filter": {field: True}, "limit": 1},
                      {"op": "find_objects", "filter": {"editable": True}, "limit": 1}])

        def state(enabled):
            reply = call(recipe(query, base=rev))
            assert reply["ok"] and reply["revision"] == rev and not reply["events"]
            entries = reply["results"]
            count = len(expected) if enabled else 0
            assert (entries[4]["total"], entries[5]["total"]) == (count, 5001 - count)
            assert entries[0]["object"]["editable"]
            for item in entries[1:4]:
                obj = item["object"]
                assert obj["prototype_id"] == source and obj["layer"] == "东区"
                assert obj.get(field, False) is enabled and obj["editable"] != enabled
            return entries

        old = state(not value)
        before = call(recipe([step], "preview", begin()))
        assert before["ok"] and not before["events"] and before["revision"] == rev

        def verify(r):
            nonlocal rev
            assert r["ok"] and r["results"] == before["results"], r.get("error")
            assert r["revision"] != rev
            rev = r["revision"]
            changes = r["events"][0]["changes"]
            assert changes["updated"] == expected and not changes["created"] and not changes["removed"]
            current = state(value)
            assert write(action="undo")["updated"] == expected and state(not value) == old
            return {"count": len(expected), "digest": digest([old, current, changes, r["results"]], ids)}

        direct = sample(name + "." + label, lambda base: call(recipe([step], "apply", base)), verify, begin)
        assert "digest" in direct
        if guest:
            args = {"targets": targets, "operation": operation}
            other = sample(name + ".plugin-" + label,
                           lambda base: call({"action": "apply", "arguments": args, "base": base}, TOOL),
                           verify, begin)
            assert direct == other
        assert write(action="redo")["updated"] == expected
        state(value)
        assert write(action="undo")["updated"] == expected and state(not value) == old

    trial("single", "hide", [{"id": grid[0]}], grid[:1])
    trial("explicit", "lock", [{"id": uid} for uid in grid[:128]], grid[:128])
    trial("floor", "hide", floor, grid[1000:1500])
    trial("lock", "lock", all_placed, grid)
    block = edit(all_placed, {"op": "set_locked", "locked": True})
    assert write([block])["updated"] == grid
    trial("unlock", "unlock", {"filter": {"locked": True}, "expected": 5000}, grid)

    def failed(reply):
        assert not reply["ok"] and not reply["results"] and not reply["events"] and reply["revision"] == rev
        error = reply["error"]
        assert (error["code"], error["step"], error["item"]) == ("locked", 0, 1)
        assert call(recipe([{"op": "get", "target": {"id": source}}]))["results"][0]["object"]["editable"]
        return {"count": 0, "digest": digest(error, ids)}

    abort = edit([{"id": source}, {"id": grid[0]}], {"op": "set_hidden", "hidden": True})
    value = sample(name + ".abort", lambda base: call(recipe([abort], "apply", base)), failed, begin)
    assert "digest" in value
    assert write(action="undo")["updated"] == grid
    assert write(action="undo")["removed"] == ids
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, heartbeat=True)
