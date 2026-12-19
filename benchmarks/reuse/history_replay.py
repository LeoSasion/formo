# SPDX-License-Identifier: GPL-3.0-or-later
"""One complete undo then redo, including both public replies."""
from time import monotonic
from agent import recipe, report, routes
from instances import digest
from placements import GRID
from samples import sample


def exercise(name, call, guest=False, report_child=None, refresh=None):
    tick = 0.
    rev = call(recipe())["revision"]
    ids = []

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 2:
            refresh()
            tick = monotonic()
        return rev

    def apply(steps):
        nonlocal rev
        made = call(recipe(steps, "apply", begin()))
        assert made["ok"], made.get("error")
        rev = made["revision"]
        changes = made["events"][0]["changes"]
        ids.extend(changes["created"])
        return changes

    def bench(label, changes):
        t = {"id": ids[-1]}
        query = recipe([{"op": "get", "target": t}, {"op": "measure", "target": t},
                        {"op": "list", "limit": 1, "offset": len(ids)-1},
                        {"op": "layers"}, {"op": "materials"}])
        original = call(query)["results"]
        assert original[0]["object"]["prototype_id"] == ids[0]
        assert original[1]["geometry"]["faces"] == 770
        assert original[2]["total"] == len(ids) and original[2]["items"] == [original[0]["object"]]

        def pair(before):
            undo = call(recipe(action="undo", base=before))
            redo = call(recipe(action="redo", base=undo["revision"]))
            return undo, redo

        def verify(result):
            nonlocal rev
            undo, redo = result
            assert undo["ok"] and redo["ok"] and not undo["results"] and not redo["results"]
            assert rev != undo["revision"] != redo["revision"] != rev
            a, b = undo["events"][0], redo["events"][0]
            assert a["action"] == "undo" and b["action"] == "redo"
            assert b["changes"] == changes and a["changes"]["updated"] == changes["updated"]
            assert a["changes"]["removed"] == changes["created"] and not a["changes"]["created"]
            assert a["changes"]["materials_removed"] == changes["materials_added"]
            assert a["changes"].get("layers_removed") == changes.get("layers_added")
            if "active_layer" in changes:
                active = changes["active_layer"]
                assert a["changes"]["active_layer"] == {"before": active["after"], "after": active["before"]}
            recent = call(recipe([{"op": "changes_since", "since": rev}]))
            assert recent["ok"] and recent["results"] == [
                {"kind": "changes", "items": [a, b], "more": False, "next": redo["revision"]}]
            assert call(query)["results"] == original
            rev = redo["revision"]
            return {"refs": len(changes["created"]) + len(changes["updated"]),
                    "digest": digest([a["changes"], b["changes"], original], ids)}

        assert "digest" in sample(name + "." + label, pair, verify, begin)

    column = apply([{"op": "cylinder", "as": "p", "name": "Column", "segments": 768,
                     "radius": 200, "height": 2800},
                    {"op": "make_component", "target": {"ref": "p"}}])
    bench("one", column)
    grid = apply([{"op": "place_instances", "target": {"id": ids[0]}, "grid": GRID}])
    assert len(ids) == len(set(ids)) == 5001
    bench("array", grid)

    mixed = apply([{"op": "define_material", "name": "Clay", "rgb": [112, 57, 43]},
                   {"op": "define_layer", "name": "Finish"}, {"op": "activate_layer", "name": "Finish"},
                   *({"op": "assign_layer", "layer": "Finish", "target": {"id": uid}} for uid in ids[-128:]),
                   {"op": "paint", "material": "Clay", "target": {"id": ids[-1]}}])
    bench("resources", mixed)
    for _ in range(3):
        result = call(recipe(action="undo", base=begin()))
        assert result["ok"]
        rev = result["revision"]
    assert call(recipe([{"op": "list"}]))["results"][0]["total"] == 0
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, heartbeat=True)
