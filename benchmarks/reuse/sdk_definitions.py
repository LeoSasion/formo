# SPDX-License-Identifier: GPL-3.0-or-later
"""Measure retained sessions. Match output within each host across builds."""
import argparse
import math
import os
from time import monotonic

from agent import encode, pipe, recipe, report, server
from instances import digest
from samples import sample


def exercise(label, env=None, refresh=None):
    plugins = [os.environ["FORMO_INSPECTOR_WASM"], os.environ["FORMO_INFO_WASM"]]
    with pipe(True, env, extra_plugins=plugins) as (call, proc):
        tick = 0.

        def pulse():
            nonlocal tick
            if refresh and monotonic() - tick > 1:
                refresh()
                tick = monotonic()

        pulse()
        start = call(recipe())["revision"]
        refs = {"ref": "c"}
        initial = call(recipe([
            {"op": "cylinder", "as": "c", "radius": 800, "height": 2500, "segments": 768},
            {"op": "make_component", "target": refs},
            {"op": "place_instances", "target": refs,
             "origins": [[i*4000, 0, 0] for i in range(1, 8)]},
        ], "apply", start))
        assert initial["ok"] and len(initial["events"]) == 1
        created = initial["events"][0]["changes"]
        ids = created["created"]
        owner = ids[0]
        assert len(set(ids)) == 8 and created["definitions"] == [
            {"prototype_id": owner, "geometry": True, "membership": True, "placement": False}]
        current = initial["revision"]
        addresses = [{"id": x} for x in ids]
        for n, handles in [(8, False), (1, False), (8, True)]:
            params = {"targets": addresses[:n], "with_handles": handles}
            body = recipe([dict(op="feature_reports", **params)], base=current)
            args = {"action": "query", "base": current, "arguments": params}

            def check(reply):
                assert reply["ok"] and not reply["events"] and reply["revision"] == current
                row, = reply["results"]
                table = row["targets"]
                assert [h["path"] for h in table] == [[x] for x in ids[:n]]
                assert len({h["owner"] for h in table}) == 1
                assert all(bool(h.get("stamp")) == handles for h in table)
                assert len(row["items"]) == n
                for i, result in enumerate(row["items"]):
                    cyl, = result["cylinders"]
                    assert cyl["faces"] == 768 and len(result["planes"]) == 2
                    assert abs(cyl["radius_m"] - .8) < 1e-6 and abs(cyl["height_m"] - 2.5) < 1e-6
                    assert math.dist(cyl["center"], [i*4., 0., 1.25]) < 1e-6
                    assert all(abs(p["centroid"][0]-i*4.) < 1e-6 for p in result["planes"])
                return {"digest": digest(row, [*ids, table[0]["owner"]]), "result_bytes": len(encode(row))}

            name = "handles" if handles else "features"
            expected = sample(f"{label}.plugin.{name}{n}", lambda _: call(args, "formo.inspect.features"), check, pulse)
            assert "error" not in expected
            assert sample(f"{label}.direct.{name}{n}", lambda _: call(body), check, pulse) == expected

        history = [initial["events"][0]]
        versions = [start, current]
        for i in range(16):
            pulse()
            step = {"op": "rename", "target": addresses[i % 8], "name": f"Column {i}"}
            reply = call(recipe([step], "apply", versions[-1]))
            assert reply["ok"] and len(reply["events"]) == 1
            history.extend(reply["events"])
            versions.append(reply["revision"])
        for name, key, matches in [("family", owner, history), ("empty", ids[-1], [])]:
            params = {"since": start, "filter": {"definitions": [key]}, "limit": 64}
            args = {"action": "query", "base": versions[-1], "arguments": params}

            def verify_events(reply):
                assert reply["ok"] and not reply["events"]
                page, = reply["results"]
                assert page["items"] == matches and not page["more"] and page["next"] == versions[-1]
                assert ("plugin" in reply) == bool(matches)
                return {"digest": digest(page, [*ids, *versions]), "events": len(matches)}

            row = sample(f"{label}.observer.{name}", lambda _: call(args, "formo.info.activity"), verify_events, pulse)
            assert "error" not in row
        assert call(recipe())["revision"] == versions[-1]
        report(proc, "native", label)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--bound", action="store_true")
    if parser.parse_args().bound:
        with server(heartbeat=True) as (_, backend, env, refresh):
            exercise("bound", env, refresh)
            report(backend, "server", "bound")
    else:
        exercise("mcp")
