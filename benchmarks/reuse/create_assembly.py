# SPDX-License-Identifier: GPL-3.0-or-later
"""One root addition with local placement grids. Verify outside the timed call."""
from hashlib import sha256
import json
import os
from time import monotonic

from agent import encode, encode_sorted, recipe, report, routes
from samples import sample

PLUGIN = "formo.levels.assembly"
SEED = [{"op": "box", "as": "unit", "name": "Column", "size": [500, 500, 3000]},
        {"op": "make_component", "target": {"ref": "unit"}}]


def building(uid, floors, nx, ny):
    grid = {"spacing": [4000, 5000, 0], "counts": [nx, ny, 1]}
    levels = [{"name": f"F{i + 1}", "elevation_mm": i * 3500} for i in range(floors)]
    args = {"name": "Block", "source_id": uid, "origin_mm": [-1000, 2000, 500], "grid": grid, "levels": levels}
    leaf = {"op": "place_instances", "target": {"id": uid}, "grid": grid}
    branches = [{"op": "group", "name": level["name"], "origin": [0, 0, level["elevation_mm"]],
                 "children": [leaf]} for level in levels]
    root = {"op": "place_assembly", "name": "Block", "as": "building",
            "origin": args["origin_mm"], "children": branches}
    return args, [root, {"op": "measure", "target": {"ref": "building"}},
                  {"op": "list_children", "target": {"ref": "building"}}]


def normalize(rows):
    # Verify the same references throughout the reply before masking IDs.
    origin = rows[0]["object"]["id"]
    assert rows[1]["id"] == rows[2]["root_id"] == rows[2]["parent_id"] == origin
    ids = [origin, *[floor["id"] for floor in rows[2]["items"]]]
    assert len(ids) == len(set(ids))
    out = encode_sorted(rows)
    for i, uid in enumerate(ids):
        out = out.replace(encode(uid), encode(f"@{i}"))
    return out


def exercise(name, call, guest=False, report_child=None, refresh=None):
    rev = call(recipe())["revision"]
    tick = 0.

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 1:
            refresh()
            tick = monotonic()
        return rev

    def replay(action, expected):
        nonlocal rev
        result = call(recipe(action=action, base=begin()))
        assert result["ok"] and result["revision"] != rev
        rev = result["revision"]
        assert result["events"][0]["changes"]["removed" if action == "undo" else "created"] == expected

    def roots():
        result = call(recipe([{"op": "list"}], base=begin()))
        assert result["ok"] and result["revision"] == rev
        return json.loads(encode(result["results"][0]["items"]))

    assert not roots()
    setup = call(recipe(SEED, "apply", begin()))
    uid, = setup["events"][0]["changes"]["created"]
    rev = setup["revision"]
    initial = roots()
    assert len(initial) == 1 and initial[0]["id"] == uid

    def schedule(label, floors, nx, ny):
        args, steps = building(uid, floors, nx, ny)
        count = floors * nx * ny
        dry = call(recipe(steps, "preview", begin()))
        assert dry["ok"] and dry["revision"] == rev and not dry["events"]
        expected = normalize(dry["results"])
        high = [-.5 + (nx - 1) * 4, 2.5 + (ny - 1) * 5, 3.5 * floors]
        geometry = {"vertices": count * 8, "edges": count * 12, "faces": count * 6,
                    "bounds": [[-1, 2, .5], high]}
        assert json.loads(expected)[1]["geometry"] == geometry
        last = None

        def check(result):
            nonlocal rev, last
            assert result["ok"] and result["revision"] != rev, result.get("error")
            rev = result["revision"]
            assert len(result["events"]) == 1
            changes = result["events"][0]["changes"]
            root, = changes["created"]
            assert root != uid and not changes["updated"] and not changes["removed"]
            rows = json.loads(encode(result["results"]))
            assert rows[0]["object"]["id"] == root and normalize(rows) == expected
            assert rows[0]["object"]["child_count"] == floors
            levels = rows[-1]["items"]
            assert len(levels) == floors and all(g["child_count"] == nx * ny for g in levels)
            assert all(g["world"]["origin"] == [-1, 2, .5 + 3.5 * i] for i, g in enumerate(levels))
            target = {"id": root}
            page = {"op": "list_children", "target": target, "path": [levels[-1]["id"]], "limit": 100}
            verify = [page, {"op": "measure", "target": target}]
            after = call(recipe(verify, base=begin()))
            assert after["ok"] and after["revision"] == rev
            branch, placed = json.loads(encode(after["results"]))
            assert placed == rows[1] and branch["total"] == nx * ny
            leaves = branch["items"]
            ids = {uid, root, *[g["id"] for g in levels], *[g["id"] for g in leaves]}
            assert len(ids) == 2 + floors + nx * ny
            for index, leaf in enumerate(leaves):
                assert leaf["component"] and leaf["name"] == "Column" and not leaf["child_count"]
                x, y = (index % nx) * 4, (index // nx) * 5
                assert leaf["local"]["origin"] == [x, y, 0]
                assert leaf["world"]["origin"] == [x - 1, y + 2, high[-1] - 3]
            replay("undo", [root])
            assert roots() == initial
            last = root, verify, after["results"]
            return {"count": count, "digest": sha256(expected).hexdigest()}

        direct = sample(name + "." + label, lambda base: call(recipe(steps, "apply", base)), check, begin)
        assert "digest" in direct
        if guest:
            plugin = sample(name + ".plugin-" + label, lambda base: call(
                {"action": "apply", "arguments": args, "base": base}, PLUGIN), check, begin)
            assert plugin == direct
        if label == "create":
            abort = [*steps, {"op": "set_component_height", "target": {"id": uid}, "expected": 1, "height": 4000}]

            def reject(result):
                assert result["revision"] == rev and not result["ok"]
                assert not result["events"] and not result["results"] and roots() == initial
                error = result["error"]
                assert (error["code"], error["step"]) == ("definition_conflict", len(steps))
                return {"count": 0, "digest": sha256(encode_sorted(error)).hexdigest()}

            failed = sample(name + ".abort", lambda base: call(recipe(abort, "apply", base)), reject, begin)
            assert "digest" in failed
        root, verify, after = last
        replay("redo", [root])
        assert call(recipe(verify, base=begin()))["results"] == after
        replay("undo", [root])
        assert roots() == initial

    schedule("small", 2, 3, 1)
    schedule("create", 50, 10, 10)
    replay("undo", [uid])
    assert not roots()
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=[os.environ["FORMO_LEVELS_WASM"]], heartbeat=True)
