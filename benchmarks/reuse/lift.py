# SPDX-License-Identifier: GPL-3.0-or-later
"""A second transaction lifts the first one's profiles. Verify original and redo by ID."""
from __future__ import annotations

from math import isclose
from agent import recipe, report, routes
from instances import digest
from profiles import courtyard, grid, outline
from samples import sample

GUEST = "formo.example.extrude_profiles"


def lift(ids):
    return [{"op": op, "target": {"id": uid}, **({"height": 250} if op == "extrude" else {})}
            for uid in ids for op in ("extrude", "measure", "inspect")]


def exercise(name, call, guest=False, report_child=None):
    rev = call(recipe())["revision"]

    def bench(label, invoke, verify):
        result = sample(name + "." + label, invoke, verify, lambda: rev)
        assert "digest" in result, label
        return result

    for label, shape, count, volume in [
            ("slab", courtyard()[0], 1, 9.25), ("grid", grid(8, 4)[0], 1, 37.),
            ("dense", outline(512)[0], 1, 78.53784464995145),
            ("many", courtyard()[0], 32, 9.25)]:
        shapes = [dict(shape, **{"as": f"slab{i}"}, origin=[0, 0, i*1000]) for i in range(count)]
        steps = [{"op": "define_layer", "name": "Floor"}, {"op": "activate_layer", "name": "Floor"},
                 {"op": "define_material", "name": "Clay", "rgb": [160, 70, 40]}, *shapes,
                 {"op": "paint", "material": "Clay", "target": {"ref": "slab0"}}]
        made = call(recipe(steps, "apply", rev))
        assert made["ok"], made.get("error")
        rev = made["revision"]
        ids = made["events"][0]["changes"]["created"]
        assert len(set(ids)) == count
        measures = [{"op": "measure", "target": {"id": uid}} for uid in ids]
        flat = call(recipe(measures))["results"]
        assert all(row["geometry"]["faces"] == 1 for row in flat)
        commands = lift(ids)
        control = call(recipe(commands, "preview", rev))
        assert control["ok"] and not control["events"] and control["revision"] == rev
        assert call(recipe(commands, "validate", rev))["ok"]
        assert call(recipe(measures))["results"] == flat
        expected = control["results"]

        def verify(reply):
            nonlocal rev
            assert reply["ok"] and len(reply["events"]) == 1
            changes = reply["events"][0]["changes"]
            assert changes["updated"] == ids and not changes["created"] and not changes["removed"]
            assert reply["results"] == expected
            for index, uid in enumerate(ids):
                obj, m, topo = reply["results"][index*3:index*3+3]
                assert obj["object"]["id"] == m["id"] == topo["id"] == uid
                assert obj["object"]["layer"] == "Floor"
                assert obj["object"]["material"] == (None if index else "Clay")
                assert topo["topology"]["watertight"] and isclose(topo["topology"]["volume_m3"], volume)
                assert m["geometry"]["bounds"][1][2] == index + .25
            assert call(recipe(measures))["results"] == expected[1::3]
            stale = call(recipe(commands, "apply", rev))
            assert not stale["ok"] and stale["error"]["code"] == "conflict"
            undo = call(recipe(action="undo", base=reply["revision"]))
            assert undo["ok"] and call(recipe(measures))["results"] == flat
            redo = call(recipe(action="redo", base=undo["revision"]))
            assert redo["events"][0]["changes"] == changes and call(recipe(measures))["results"] == expected[1::3]
            reset = call(recipe(action="undo", base=redo["revision"]))
            assert reset["ok"] and call(recipe(measures))["results"] == flat
            rev = reset["revision"]
            return {"digest": digest(expected, ids), "edits": count}

        direct = bench(label, lambda base: call(recipe(commands, "apply", base)), verify)
        if guest:
            args = {"ids": ids, "height_mm": 250}
            wrapped = bench("plugin-" + label, lambda base: call(
                {"action": "apply", "base": base, "arguments": args}, GUEST), verify)
            assert direct == wrapped
        if label == "many":
            invalid = [*commands, commands[0]]

            def aborted(r):
                assert not r["ok"] and not r["results"] and not r["events"] and r["revision"] == rev
                assert r["error"]["step"] == len(commands) and r["error"]["code"] == "not_rectangle"
                restored = call(recipe(measures))["results"]
                assert restored == flat
                return {"digest": digest(restored, ids), "edits": 0}

            bench("abort", lambda base: call(recipe(invalid, "apply", base)), aborted)
        undone = call(recipe(action="undo", base=rev))
        assert undone["ok"] and not call(recipe([{"op": "list"}]))["results"][0]["items"]
        rev = undone["revision"]
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise)
