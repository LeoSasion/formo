# SPDX-License-Identifier: GPL-3.0-or-later
"""Select a middle placement or a floor in a live 5,001-object document."""
from time import monotonic

from agent import recipe, report, routes
from instances import digest
from placements import GRID
from samples import sample


def exercise(name, call, guest=False, report_child=None, refresh=None, *, bounds=False):
    tick = 0.

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 2:
            refresh()
            tick = monotonic()
        return rev

    rev = call(recipe())["revision"]

    def write(steps=(), action="apply"):
        nonlocal rev
        outcome = call(recipe(steps, action, begin()))
        assert outcome["ok"], outcome.get("error")
        rev = outcome["revision"]
        return outcome["events"][0]["changes"]

    seed = write([{"op": "cylinder", "as": "p", "radius": 200, "height": 2800,
                   "name": "Column", "segments": 768},
                  {"op": "make_component", "target": {"ref": "p"}},
                  {"op": "define_layer", "name": "Hall"}, {"op": "activate_layer", "name": "Hall"}])
    source, = seed["created"]
    grid = write([{"op": "place_instances", "target": {"id": source}, "grid": GRID}])["created"]
    assert len(set(grid)) == len(grid) == 5000
    ordered = [source, *grid]
    point = [56000, -20000, 6000]
    chosen = grid[1138]
    where = {"op": "find_objects", "filter": {"origin": point, "name": "Column"},
             "limit": 1, "as": "item"}
    ref = {"ref": "item"}
    floor = {"op": "find_objects", "offset": 137, "limit": 3,
             "filter": {"origin": {"min": [4000, -76000, 6000], "max": [100000, 0, 6000]},
                        "instances_of": {"id": source}, "layer": "Hall"}}
    shifted = [56000, -19000, 6000]
    old, new, args = {"origin": point}, {"origin": shifted}, {"origin_mm": point}
    if bounds:
        # Use a station partway up each column. No placement origin is here.
        def station(p):
            x, y, z = p
            return {"bounds": {"min": [x+100, y, z+1250], "max": [x+125, y, z+1350],
                               "relation": "contains"}}

        old, new = station(point), station(shifted)
        where["filter"] = {**old, "name": "Column"}
        args = {"bounds_mm": old["bounds"]}
        region = {"relation": "intersects", "min": [3000, -77000, 7400], "max": [101000, 1000, 7400]}
        floor["filter"] = {"bounds": region, "instances_of": {"id": source}, "layer": "Hall"}
    moved = [where, {"op": "translate", "target": ref, "delta": [0, 1000, 0]},
             {"op": "find_objects", "filter": old},
             {"op": "find_objects", "filter": new, "as": "new"}]
    lookup = [{"op": "get", "target": {"id": chosen}}]
    snapshot = call(recipe(lookup))["results"][0]["object"]
    assert snapshot["id"] == chosen and list(snapshot["translation"]) == [56., -20., 6.]

    def bench(label, body, check, tool=None):
        def verify(r):
            assert r["revision"] == rev and not r["events"]
            assert r["ok"] == (label != "ambiguous"), r.get("error")
            return {"count": check(r), "digest": digest(r.get("error", r["results"]), ordered)}

        def execute(base):
            args = dict(body, base=base)
            return call(args, tool) if tool else call(args)

        result = sample(name + "." + label, execute, verify, begin)
        assert "digest" in result, (name, label)
        return result

    def hit(r):
        result = r["results"][0]
        assert result["total"] == 1 and result["items"] == [snapshot]
        return 1

    def page(r):
        row, = r["results"]
        assert row["total"] == 500 and [o["id"] for o in row["items"]] == grid[1137:1140]
        assert row["items"][1] == snapshot
        return row["total"]

    def inspection(r):
        hit(r)
        _, measure, check = r["results"]
        assert measure["id"] == chosen and measure["geometry"]["faces"] == 770
        assert check["topology"]["watertight"]
        return 1

    def preview(r):
        hit(r)
        _, changed, old, new = r["results"]
        assert not old["total"] and not old["items"]
        assert new["total"] == 1 and new["items"] == [changed["object"]]
        assert changed["object"]["id"] == chosen and list(changed["object"]["translation"]) == [56., -19., 6.]
        return 1

    def failure(r):
        assert not r["results"] and r["error"]["code"] == "ambiguous" and r["error"]["step"] == 2
        return 0

    bench("point", recipe([where]), hit)
    bench("floor", recipe([floor]), page)
    bench("shift", recipe(moved, "preview"), preview)
    # A second placement occupies the same point later in this transaction.
    bench("ambiguous", recipe([{"op": "rename", "target": {"id": source}, "name": "Changed"},
                               {"op": "instance", "target": {"id": grid[0]}, "origin": point,
                                "name": "Column"}, where], "apply"), failure)
    read = recipe([where, {"op": "measure", "target": ref}, {"op": "inspect", "target": ref}])
    direct = bench("inspect", read, inspection)
    if guest:
        body = {"action": "query", "arguments": {"name": "Column", **args}}
        assert bench("plugin-inspect", body, inspection, "formo.example.inspect_named") == direct

    if bounds:
        def count_edit(r):
            assert r["results"] == [{"kind": "edited", "count": 500,
                                     "first_id": grid[1000], "last_id": grid[1499]}]
            return 500

        change = {"op": "edit_objects", "targets": {"expected": 500, "filter": {
            "bounds": region, "instances_of": {"id": source}}},
            "edit": {"op": "translate", "delta": [0, 0, 100]}}
        floor_edit = bench("raise", recipe([change], "preview"), count_edit)
        if guest:
            body = {"action": "preview", "arguments": {"source_id": source, "expected": 500,
                    "min_mm": region["min"], "max_mm": region["max"],
                    "bounds_relation": "intersects", "delta_mm": [0, 0, 100]}}
            assert bench("plugin-raise", body, count_edit, "formo.example.shift_instances") == floor_edit
        assert write([change])["updated"] == grid[1000:1500]
        assert write(action="undo")["updated"] == grid[1000:1500]

    assert write(moved)["updated"] == [chosen]
    assert write(action="undo")["updated"] == [chosen]
    assert call(recipe(lookup))["results"][0]["object"] == snapshot
    assert write(action="redo")["updated"] == [chosen]
    assert write(action="undo")["updated"] == [chosen]
    assert write(action="undo")["removed"] == grid
    assert write(action="undo")["removed"] == [source]
    assert call(recipe([{"op": "list"}]))["results"][0]["total"] == 0
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, heartbeat=True)
