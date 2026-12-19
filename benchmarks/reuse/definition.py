# SPDX-License-Identifier: GPL-3.0-or-later
"""Commit one definition edit, then check all affected IDs and both sides of history."""
import json
from math import isclose, sin, tau
from time import monotonic

from agent import ROOT, recipe, report, routes
from instances import digest
from samples import sample

TOOL = "formo.example.set_component_height"
COLUMNS = json.loads((ROOT / "examples/model/column-grid.json").read_bytes())["steps"][:5]
SLABS = json.loads((ROOT / "examples/model/courtyard.json").read_bytes())["steps"][:2]
SLABS.extend([
    {"op": "make_component", "target": {"ref": "floor"}},
    {"op": "place_instances", "target": {"ref": "floor"},
     "grid": {"origin": [0, 0, 6000], "spacing": [0, 0, 3000], "counts": [1, 1, 63]}},
])
WALL = [{"op": "box", "as": "wall", "size": [4000, 250, 3000]},
        {"op": "make_component", "target": {"ref": "wall"}}]


def exercise(name, call, guest=False, report_child=None, refresh=None):
    rev = call(recipe())["revision"]
    tick = 0.

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 1:
            refresh()
            tick = monotonic()
        return rev

    for label, setup, n, area in [
        ("single", WALL, 1, 1.),
        ("slabs", SLABS, 64, 37.),
        ("columns", COLUMNS, 5001, 768 * .2**2 * sin(tau / 768) / 2),
    ]:
        added = call(recipe(setup, "apply", begin()))
        assert added["ok"], added.get("error")
        ids = added["events"][0]["changes"]["created"]
        rev = added["revision"]
        assert len(ids) == len(set(ids)) == n
        member = {"id": ids[-1]}
        step = {"op": "set_component_height", "target": member, "height": 3500, "expected": n}
        checks = [{"op": "summarize_objects",
                   "targets": {"filter": {"instances_of": member}, "expected": n}},
                  {"op": "measure", "target": {"id": ids[0]}}, {"op": "measure", "target": member},
                  {"op": "get", "target": member}]

        def read(revision):
            result = call(recipe(checks, base=revision))
            assert result["ok"] and result["revision"] == revision and not result["events"], result.get("error")
            return result["results"]

        old = read(rev)
        dry = call(recipe([step, *checks], "preview", begin()))
        assert dry["ok"] and not dry["events"] and dry["revision"] == rev, dry.get("error")
        edit, *new = dry["results"]
        assert edit["count"] == n and (edit["first_id"], edit["last_id"]) == (ids[0], ids[-1])
        assert new[0]["solids"] == n and new[0]["sources"] == 1
        assert new[-1] == old[-1]
        assert isclose(new[0]["volume_m3"], n * area * 3.5, rel_tol=1e-6)
        assert call(recipe([step], "validate", begin()))["ok"] and read(rev) == old

        def verify(reply):
            nonlocal rev
            assert reply["ok"] and reply["results"] == [edit], reply.get("error")
            event, = reply["events"]
            changes = event["changes"]
            assert changes["updated"] == ids and not changes["created"] and not changes["removed"]
            assert read(reply["revision"]) == new
            undo = call(recipe(action="undo", base=reply["revision"]))
            assert undo["ok"] and read(undo["revision"]) == old
            redo = call(recipe(action="redo", base=undo["revision"]))
            assert redo["events"][0]["changes"] == changes and read(redo["revision"]) == new
            reset = call(recipe(action="undo", base=redo["revision"]))
            rev = reset["revision"]
            assert reset["ok"] and read(rev) == old
            return {"edits": n, "digest": digest([edit, new, changes, old], ids)}

        direct = sample(name + "." + label, lambda base: call(recipe([step], "apply", base)), verify, begin)
        assert "digest" in direct
        if guest:
            args = {"source_id": ids[-1], "height_mm": 3500, "expected": n}
            wrapped = sample(name + ".plugin-" + label, lambda base: call(
                {"action": "apply", "base": base, "arguments": args}, TOOL), verify, begin)
            assert wrapped == direct
        if label == "slabs":
            bad = [step, dict(step, expected=63)]

            def failed(reply):
                assert not reply["ok"] and not reply["events"] and not reply["results"]
                err = reply["error"]
                assert (err["step"], err["code"]) == (1, "count_mismatch")
                assert reply["revision"] == rev and read(rev) == old
                return {"edits": 0, "digest": digest([old, err], ids)}

            failure = sample(name + ".abort", lambda base: call(recipe(bad, "apply", base)), failed, begin)
            assert "digest" in failure
        undo = call(recipe(action="undo", base=begin()))
        assert undo["events"][0]["changes"]["removed"] == ids
        rev = undo["revision"]
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, heartbeat=True)
