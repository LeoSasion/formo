# SPDX-License-Identifier: GPL-3.0-or-later
"""Per-transaction timings for exact counted sets, including edited-ID replies."""
from time import monotonic

from agent import recipe, report, routes
from instances import digest
from placements import GRID
from samples import sample

TOOL = "formo.example.shift_instances"
MOVE = {"op": "translate", "delta": [0, 0, 250]}


def edit(targets, change=MOVE):
    return {"op": "edit_objects", "targets": targets, "edit": change}


def exercise(name, call, guest=False, report_child=None, refresh=None, *, reflected=False, turned=False):
    move = {"op": "mirror", "axis": "x", "at": 1000} if reflected else MOVE
    tool = "formo.example.mirror_instances" if reflected else TOOL
    if turned:
        assert not reflected
        move = {"op": "rotate", "axis": "x", "degrees": 90, "pivot": [1000, -2000, 3000]}
        tool = "formo.example.rotate_instances"
    tick = 0.

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 1:
            refresh()
            tick = monotonic()
        return rev

    rev = call(recipe())["revision"]

    def write(steps=(), action="apply"):
        nonlocal rev
        r = call(recipe(steps, action, begin()))
        assert r["ok"] and not r.get("error"), r.get("error")
        rev = r["revision"]
        return r["events"][0]["changes"]

    source, = write([{"op": "cylinder", "as": "part", "radius": 200, "height": 2800,
                      "name": "Column", "segments": 768},
                     {"op": "make_component", "target": {"ref": "part"}},
                     {"op": "define_layer", "name": "Hall"}, {"op": "activate_layer", "name": "Hall"}])["created"]
    grid = write([{"op": "place_instances", "target": {"id": source}, "grid": GRID}])["created"]
    assert len(grid) == len(set(grid)) == 5000
    ids = [source, *grid]

    def select(low, high, count):
        bounds = {"min": [4000, -76000, low], "max": [100000, 0, high]}
        subset = {"filter": {"instances_of": {"id": source}, "origin": bounds}, "expected": count}
        params = {"source_id": source, "min_mm": bounds["min"], "max_mm": bounds["max"],
                  "expected": count, "delta_mm": MOVE["delta"]}
        if reflected:
            params = {"targets": subset, "axis": move["axis"], "at_mm": move["at"]}
        if turned:
            params = {"targets": subset, "axis": move["axis"], "degrees": move["degrees"],
                      "pivot_mm": move["pivot"]}
        return subset, params

    floor, floor_args = select(6000, 6000, 500)
    full, all_args = select(0, 27000, 5000)
    some = [{"id": k} for k in grid[:128]]
    floor_ids = grid[1000:1500]
    changes = [{"op": "define_layer", "name": "Raised"},
               {"op": "define_material", "name": "Gold", "rgb": [213, 172, 75]},
               edit(floor, {"op": "assign_layer", "layer": "Raised"}),
               edit({"filter": {"layer": "Raised"}, "expected": 500}, {"op": "paint", "material": "Gold"}),
               edit({"filter": {"layer": "Raised"}, "expected": 500}, move)]

    def bench(label, execute, verify):
        value = sample(name + "." + label, execute, verify, begin)
        assert "digest" in value, (name, label, value)
        return value

    proofs = {}
    for label, steps, expected, args in [
            ("single", [dict(move, target=t) for t in some], grid[:128], None),
            ("explicit", [edit(some, move)], grid[:128], None),
            ("floor", [edit(floor, move)], floor_ids, floor_args),
            ("all", [edit(full, move)], grid, all_args),
            ("mixed", changes, floor_ids, None)]:
        indices = [0, len(expected)//2, len(expected)-1]
        check = [source, expected[0], expected[indices[1]], expected[-1]]
        if len(expected) != len(grid):
            check.append(grid[-1])
        query = recipe([{"op": "get", "target": {"id": k}} for k in check])
        before = [row["object"] for row in call(query)["results"]]
        assert all(o["prototype_id"] == source for o in before)

        def verify(r):
            nonlocal rev
            assert r["ok"] and r["revision"] != rev, r.get("error")
            rev = r["revision"]
            event, = r["events"]
            delta = event["changes"]
            assert event["action"] == "apply" and not delta["created"] and delta["updated"] == expected
            if label == "single":
                assert [x["object"]["id"] for x in r["results"]] == expected
            else:
                assert r["results"][-1] == {"kind": "edited", "count": len(expected),
                    "first_id": expected[0], "last_id": expected[-1]}
            after = [row["object"] for row in call(query)["results"]]
            assert after[0] == before[0] and (len(check) == 4 or after[-1] == before[-1])
            for i in (1, 2, 3):
                p = before[i]["translation"]
                if turned:
                    assert list(after[i]["translation"]) == [p[0], 1-p[2], 5+p[1]]
                    assert [list(row) for row in after[i]["frame"]] == [[1, 0, 0], [0, 0, -1], [0, 1, 0]]
                    assert "mirrored" not in after[i] and "rotation_z" not in after[i]
                elif reflected:
                    assert list(after[i]["translation"]) == [2.-p[0], p[1], p[2]]
                    assert after[i]["rotation_z"] == 180 and after[i]["mirrored"] is True
                else:
                    assert list(after[i]["translation"]) == [p[0], p[1], p[2]+.25]
                assert after[i]["prototype_id"] == source and after[i]["id"] == check[i]
                assert after[i]["layer"] == ("Raised" if label == "mixed" else "Hall")
                assert after[i]["material"] == ("Gold" if label == "mixed" else None)
            assert write(action="undo")["updated"] == expected
            assert [row["object"] for row in call(query)["results"]] == before
            return {"count": len(expected), "digest": digest([delta, before, after], ids)}

        proofs[label] = bench(label, lambda base: call(recipe(steps, "apply", base)), verify)
        if args and guest:
            assert bench("plugin-" + label,
                         lambda base: call({"action": "apply", "base": base, "arguments": args}, tool),
                         verify) == proofs[label]

    assert proofs["single"] == proofs["explicit"]

    def failed(r):
        assert not r["ok"] and not r["results"] and not r["events"] and r["revision"] == rev
        assert r["error"]["step"] == 3 and r["error"]["code"] == "count_mismatch"
        return {"count": 0, "digest": digest(r["error"], ids)}

    abort = [*changes[:3], edit(dict(full, expected=4999), move)]
    bench("abort", lambda base: call(recipe(abort, "apply", base)), failed)
    assert write(action="redo")["updated"] == floor_ids
    assert write(action="undo")["updated"] == floor_ids
    assert write(action="undo")["removed"] == grid
    assert write(action="undo")["removed"] == [source]
    assert call(recipe([{"op": "list"}]))["results"][0]["total"] == 0
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, heartbeat=True)
