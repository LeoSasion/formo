# SPDX-License-Identifier: GPL-3.0-or-later
"""A second transaction lifts a profile or changes a prism. Check original and redo by ID."""
from __future__ import annotations

from math import isclose, sin, tau
from agent import recipe, report, routes
from instances import digest
from profiles import courtyard, grid, outline
from samples import sample

GUEST = "formo.example.extrude_profiles"


def wire(shape):
    """Same boundaries as the profile series, in reversed and interleaved edge order."""
    import random

    edges, points = [], []
    for ring in [*shape.get("holes", []), shape["vertices"]]:
        start = len(points)
        points.extend([[x, y, 0] for x, y in ring])
        for i in range(len(ring)):
            a, b = start + i, start + (i + 1) % len(ring)
            edges.append([a, b] if i % 2 else [b, a])
    random.Random(38171).shuffle(edges)
    return {"op": "linework", "points": points, "edges": edges, "name": shape["name"]}


def lift(ids, fill=False, resize=False):
    ops = ("set_height" if resize else "extrude", "measure", "inspect")
    if fill:
        ops = ("fill_profile", *ops)
    return [{"op": op, "target": {"id": uid}, **({"height": 250} if op in ("extrude", "set_height") else {})}
            for uid in ids for op in ops]


def exercise(name, call, guest=False, report_child=None, *, fill=False, resize=False, refresh=None):
    rev = call(recipe())["revision"]

    def bench(label, invoke, verify):
        if refresh:
            refresh()
        result = sample(name + "." + label, invoke, verify, lambda: rev)
        assert "digest" in result, label
        return result

    cases = [
            ("slab", courtyard()[0], 1, 9.25), ("grid", grid(8, 4)[0], 1, 37.),
            ("dense", outline(512)[0], 1, 78.53784464995145),
            ("many", courtyard()[0], 32, 9.25)]
    if resize:
        cases += [
            ("boxes", {"op": "box", "size": [2000, 1000, 2000]}, 64, .5),
            ("columns", {"op": "cylinder", "radius": 1000, "height": 2000, "segments": 768},
             8, 768 * sin(tau / 768) / 8),
        ]
    for label, shape, count, volume in cases:
        if fill:
            shape = wire(shape)
        stride = 4 if fill else 3
        shapes = [dict(shape, **{"as": f"slab{i}"}, origin=[0, 0, i*1000]) for i in range(count)]
        if resize and shape["op"] == "polygon":
            shapes.extend({"op": "extrude", "target": {"ref": f"slab{i}"}, "height": 2000}
                          for i in range(count))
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
        if resize:
            assert all(row["geometry"]["bounds"][1][2] == i + 2 for i, row in enumerate(flat))
        else:
            assert all(row["geometry"]["faces"] == (0 if fill else 1) for row in flat)
        commands = lift(ids, fill, resize)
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
                end = (index + 1) * stride
                obj, m, topo = reply["results"][end-3:end]
                if fill:
                    assert reply["results"][end-4] == obj
                assert obj["object"]["id"] == m["id"] == topo["id"] == uid
                assert obj["object"]["layer"] == "Floor"
                assert obj["object"]["material"] == (None if index else "Clay")
                assert topo["topology"]["watertight"] and isclose(
                    topo["topology"]["volume_m3"], volume, rel_tol=2e-7 if label == "columns" else 1e-9)
                assert m["geometry"]["bounds"][1][2] == index + .25
            solid = expected[stride-2::stride]
            assert call(recipe(measures))["results"] == solid
            stale = call(recipe(commands, "apply", rev))
            assert not stale["ok"] and stale["error"]["code"] == "conflict"
            undo = call(recipe(action="undo", base=reply["revision"]))
            assert undo["ok"] and call(recipe(measures))["results"] == flat
            redo = call(recipe(action="redo", base=undo["revision"]))
            assert redo["events"][0]["changes"] == changes and call(recipe(measures))["results"] == solid
            reset = call(recipe(action="undo", base=redo["revision"]))
            assert reset["ok"] and call(recipe(measures))["results"] == flat
            rev = reset["revision"]
            return {"digest": digest(expected, ids), "edits": count}

        direct = bench(label, lambda base: call(recipe(commands, "apply", base)), verify)
        if guest:
            args = {"ids": ids, "height_mm": 250}
            if fill:
                args["fill_first"] = True
            wrapped = bench("plugin-" + label, lambda base: call(
                {"action": "apply", "base": base, "arguments": args}, "formo.example.set_heights" if resize else GUEST), verify)
            assert direct == wrapped
        if label == "many":
            invalid = [*commands, dict(commands[0], height=0) if resize else commands[0]]

            def aborted(r):
                assert not r["ok"] and not r["results"] and not r["events"] and r["revision"] == rev
                assert r["error"]["step"] == len(commands) and r["error"]["code"] == (
                    "size" if resize else "not_wire" if fill else "not_rectangle")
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
    import argparse
    from functools import partial

    parser = argparse.ArgumentParser()
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--fill", action="store_true")
    mode.add_argument("--resize", action="store_true")
    args = parser.parse_args()
    routes(partial(exercise, fill=args.fill, resize=args.resize), heartbeat=args.fill or args.resize)
