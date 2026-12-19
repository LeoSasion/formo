# SPDX-License-Identifier: GPL-3.0-or-later
"""Watch a painted placement and a tree of 5,000 shared instances."""
from contextlib import nullcontext
import argparse
import os

from agent import pipe, recipe, report, server
from samples import sample


def run(bound):
    label = "bound" if bound else "local"
    with (server(heartbeat=True) if bound else nullcontext((None, None, None, lambda: None))) as bridge:
        _, backend, env, refresh = bridge
        guests = [os.environ["FORMO_INSPECTOR_WASM"], os.environ["FORMO_INFO_WASM"]]
        with pipe(True, env, extra_plugins=guests) as (call, proc):
            start = call(recipe())["revision"]
            column = {"ref": "column"}
            steps = [{"op": "box", "as": "column", "size": [400, 400, 3000]},
                     {"op": "make_component", "target": column},
                     {"op": "define_material", "name": "Paint", "rgb": [40, 80, 120]},
                     {"op": "paint", "target": column, "material": "Paint"},
                     {"op": "define_layer", "name": "Columns"},
                     {"op": "activate_layer", "name": "Columns"},
                     {"op": "place_assembly", "name": "Tower", "children": [
                         {"op": "group", "name": f"Level {i}", "origin": [0, 0, 3000*i],
                          "children": [{"op": "place_instances", "target": column,
                                        "origins": [[1000*j, 0, 0] for j in range(100)]}]}
                         for i in range(50)]}]
            refresh()
            made = call(recipe(steps, "apply", start))
            assert made["ok"], made.get("error")
            a, b = made["events"][0]["changes"]["created"]
            base = made["revision"]

            def first_child(path):
                result = call(recipe([{"op": "list_children", "target": {"id": b},
                                       "path": path, "limit": 1}], base=base))
                return result["results"][0]["items"][0]["id"]

            level = first_child([])
            leaf = first_child([level])
            one = {"root_id": b, "path": [level, leaf]}
            branch = {"roots": [b], "definitions": [a], "layers": ["Columns", "Layer 0"]}
            both = dict(branch, roots=sorted([a, b]), layers=["Columns", "Layer 0"], materials=["Paint"])
            for case, targets, expected in [("leaf", [one], branch), ("assembly", [{"id": b}], branch),
                                            ("mixed", [{"id": a}, one], both)]:
                args = {"targets": targets}
                body = recipe([{"op": "read_dependencies", **args}], base=base)
                plugin = {"action": "query", "base": base, "arguments": args}

                def verify(reply):
                    assert reply["ok"] and not reply["events"] and reply["revision"] == base
                    assert reply["results"] == [{"kind": "dependencies", "affected": expected}]
                    return {"counts": {k: len(v) for k, v in expected.items()},
                            "layers": expected["layers"], "materials": expected.get("materials", [])}

                for route, invoke in [("direct", lambda _: call(body)),
                                      ("plugin", lambda _: call(plugin, "formo.inspect.dependencies"))]:
                    value = sample(f"{label}.{route}.{case}", invoke, verify, refresh)
                    assert "error" not in value
            head = base
            events = []
            for i in range(16):
                refresh()
                step = ({"op": "set_material_color", "name": "Paint", "rgb": [i, 20, 80]}
                        if i % 2 == 0 else
                        {"op": "set_layer_state", "name": "Columns", "locked": i % 4 == 1})
                result = call(recipe([step], "apply", head))
                assert result["ok"] and len(result["events"]) == 1
                assert not result["events"][0]["changes"]["updated"]
                head = result["revision"]
                events.extend(result["events"])
            for case, keys, matches in [("all", both, events), ("layer", branch, events[1::2]),
                                        ("none", {"layers": ["Other"]}, [])]:
                args = {"action": "query", "base": head, "arguments": {
                    "since": base, "filter": {"affected": keys}, "limit": 64}}

                def verify_page(reply):
                    assert reply["ok"] and not reply["events"] and reply["revision"] == head
                    assert reply["results"] == [{"kind": "changes", "items": matches, "next": head, "more": False}]
                    assert bool(matches) == ("plugin" in reply)
                    if matches:
                        assert reply["plugin"]["data"]["transactions"] == len(matches)
                    return {"transactions": len(matches), "examined": len(events)}

                value = sample(f"{label}.observer.{case}", lambda _: call(args, "formo.info.activity"),
                               verify_page, refresh)
                assert "error" not in value
            report(proc, "native", label)
        if bound:
            report(backend, "server", label)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--bound", action="store_true")
    run(parser.parse_args().bound)
