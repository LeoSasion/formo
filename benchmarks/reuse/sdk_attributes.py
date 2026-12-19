# SPDX-License-Identifier: GPL-3.0-or-later
"""Definition-local assignment reads and a reversible shared edit, over real MCP."""
from contextlib import nullcontext
import argparse
import os

from agent import pipe, recipe, report, server
from samples import sample


def setup(faces, edges):
    # One connected strip with shared vertical edges.
    mesh = {"points": [[100 * i, y, 0] for i in range(faces + 1) for y in (0, 200)],
            "faces": [[[i, i+2, i+3, i+1]] for i in range(0, faces * 2, 2)]}
    table = {"edges": [{"edge": i, "layer": "Edges", "material": "Line"} for i in range(edges)],
             "faces": [{"face": i, "material": "Stone", "back_material": "Line"} for i in range(faces)]}
    ref = {"ref": "strip"}
    return [
        {"op": "define_material", "name": "Stone", "rgb": [127, 0, 120]},
        {"op": "define_material", "name": "Line", "rgb": [80, 140, 22]},
        {"op": "define_layer", "name": "Edges"},
        {"op": "build_mesh", "as": "strip", "mesh": mesh, "attributes": table},
        {"op": "make_component", "target": ref},
        {"op": "place_instances", "target": ref, "origins": [[0, 1000*i, 0] for i in range(1, 64)]},
    ], table


def run(bound, faces):
    edges = faces * 3 + 1
    label = "bound" if bound else "local"
    with (server(heartbeat=True) if bound else nullcontext((None, None, None, lambda: None))) as bridge:
        _, backend, env, refresh = bridge
        with pipe(True, env, extra_plugins=[os.environ["FORMO_SOLIDS_WASM"]]) as (call, proc):
            steps, table = setup(faces, edges)
            made = call(recipe(steps, "apply", call(recipe())["revision"]))
            assert made["ok"], made.get("error")
            ids = made["events"][0]["changes"]["created"]
            assert len(ids) == len(set(ids)) == 64
            targets = [{"id": uid} for uid in ids]
            head = made["revision"]
            graph = {"op": "read_meshes", "targets": targets, "with_attributes": True}
            deps = {"op": "read_dependencies", "targets": targets}
            args = {"action": "query", "base": head, "arguments": {"targets": targets}}
            def verify(reply):
                if case == "plugin" and faces > 32 and not reply["ok"]:
                    assert reply["error"]["code"] == "plugin_budget"
                    assert not reply.get("events")
                    # A bound host can reject the guest before publishing a
                    # revision. Re-read the binding outside the timed interval.
                    assert call(recipe(base=head))["revision"] == head
                    return {"rejected": "plugin_budget", "placements": len(ids), "faces": faces}
                assert reply["ok"] and not reply["events"] and reply["revision"] == head, reply.get("error")
                if case == "dependencies":
                    assert reply["results"][0]["affected"] == {
                        "materials": ["Line", "Stone"], "layers": ["Edges", "Layer 0"],
                        "roots": sorted(ids), "definitions": ids[:1]}
                else:
                    item = reply["plugin"]["data"] if case == "plugin" else reply["results"][0]
                    assert [i["definition"] for i in item["instances"]] == [0] * 64
                    definition, = item["definitions"]
                    if case == "plugin":
                        for key, name, count in (("edge_materials", "Line", edges), ("edge_layers", "Edges", edges),
                                                 ("front_materials", "Stone", faces), ("back_materials", "Line", faces)):
                            assert definition[key] == [{"name": name, "indices": list(range(count))}]
                    else:
                        assert item.get("attributes") == ([table] if case == "attributes" else None)
                        assert len(definition["edges"]) == edges and len(definition["faces"]) == faces
                return {"placements": 64, "definitions": 1, "edges": edges, "faces": faces}

            for case, invoke in [
                ("geometry", lambda _: call(recipe([dict(graph, with_attributes=False)], base=head))),
                ("attributes", lambda _: call(recipe([graph], base=head))),
                ("dependencies", lambda _: call(recipe([deps], base=head))),
                ("plugin", lambda _: call(args, "formo.solid.attributes")),
            ]:
                assert "error" not in sample(f"{label}.{case}", invoke, verify, refresh)

            original = call(recipe([graph], base=head))["results"][0]
            step = {"op": "edit_topology", "target": targets[0], "expected": original["instances"][0]["handle"],
                    "scope": {"kind": "definition", "expected": 64},
                    "edit": {"kind": "set_attributes", "attributes": {"faces": [{"face": 0, "hidden": True}]}}}

            def cycle(_):
                nonlocal head
                changed = call(recipe([step, graph], "apply", head))
                restored = call(recipe([], "undo", changed["revision"]))
                head = restored["revision"]
                return changed, restored, call(recipe([graph], base=head))

            def verify_cycle(records):
                changed, restored, checked = records
                for reply in (changed, restored):
                    assert reply["ok"] and len(reply["events"]) == 1, reply.get("error")
                updated = dict(table, faces=[{"face": 0, "hidden": True}, *table["faces"][1:]])
                assert changed["results"][1]["attributes"] == [updated]
                assert checked["results"] == [original] and not checked["events"]
                return {"placements": 64, "edits": 1, "reads": 2, "undo": 1}

            assert "error" not in sample(f"{label}.edit_check_undo_check", cycle, verify_cycle, refresh)
            report(proc, "native", label)
        if bound:
            report(backend, "server", label)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--bound", action="store_true")
    parser.add_argument("--faces", type=int, default=32, choices=(32, 64, 128))
    options = parser.parse_args()
    run(options.bound, options.faces)
