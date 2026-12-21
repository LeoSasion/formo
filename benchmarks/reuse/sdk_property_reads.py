# SPDX-License-Identifier: GPL-3.0-or-later
"""Sparse and dense subelement property reads, across two real MCP paths."""

from contextlib import nullcontext
from hashlib import sha256
import json
import os
import sys

from agent import ENV, encode_sorted, pipe, recipe, report, server
from samples import sample
from sdk_attributes import setup


def workload(faces, dense):
    # A connected strip with 64 placements. Sparse assignments include the
    # final element on each stream, not just a prefix of the definition.
    edges = faces * 3 + 1
    steps, table = setup(faces, edges)
    if not dense:
        for key in ("edges", "faces"):
            rows = table[key]
            rows[:] = [*rows[:: max(1, len(rows) // 15)][:15], rows[-1]]
    table["faces"][0]["hidden"] = True
    table["faces"][-1].pop("back_material")
    table["faces"][-1]["double_sided"] = True
    return steps, table


def assignments(table):
    edges = [row["edge"] for row in table["edges"]]
    faces = [row["face"] for row in table["faces"]]
    return {
        "attributed_edges": len(edges),
        "attributed_faces": len(faces),
        "edge_materials": [{"name": "Line", "indices": edges}],
        "front_materials": [{"name": "Stone", "indices": faces}],
        "back_materials": [{"name": "Line", "indices": faces[:-1]}],
        "edge_layers": [{"name": "Edges", "indices": edges}],
        "face_layers": [],
        "hidden_edges": [],
        "hidden_faces": [faces[0]],
        "double_sided_faces": [faces[-1]],
        "protected_edges": [],
        "protected_faces": [],
    }


def exercise(bound, faces, dense, compact):
    host = "bound" if bound else "native"
    tag = f"properties.{host}.{faces}.{'dense' if dense else 'sparse'}"
    with server(heartbeat=True) if bound else nullcontext((None, None, None, lambda: None)) as bridge:
        _, backend, env, refresh = bridge
        with pipe(True, env, extra_plugins=[ENV["FORMO_SOLIDS_WASM"]]) as (call, proc):
            steps, expected = workload(faces, dense)
            made = call(recipe(steps, "apply", call(recipe())["revision"]))
            assert made["ok"], made.get("error")
            base = made["revision"]
            targets = [{"id": uid} for uid in made["events"][0]["changes"]["created"]]
            assert len(targets) == 64
            full = {"op": "read_meshes", "targets": targets, "with_attributes": True}
            ref = call(recipe([full], base=base))
            assert ref["ok"], ref.get("error")
            (graph,) = ref["results"]
            assert graph["attributes"] == [expected]
            assert [row["definition"] for row in graph["instances"]] == [0] * 64
            place = [{"handle": row["handle"], "definition": 0} for row in graph["instances"]]
            (mesh,) = graph["definitions"]
            assert len(mesh["edges"]) == faces * 3 + 1 and len(mesh["faces"]) == faces
            assert not any(mesh.get(k) for k in ("soft", "hidden", "curved"))
            reduced = {"op": "read_mesh_attributes", "targets": targets}
            direct = recipe([reduced if compact else full], base=base)
            args = {"action": "query", "base": base, "arguments": {"targets": targets}}
            summary = assignments(expected)
            for kind, run in [
                ("model", lambda _: call(direct)),
                ("plugin", lambda _: call(args, "formo.solid.attributes")),
            ]:
                sizes = set()

                def verify(reply):
                    assert reply["ok"], reply.get("error")
                    assert not reply["events"] and reply["revision"] == base
                    if kind == "plugin":
                        assert reply["plugin"]["source_revision"] == base
                        data = reply["plugin"]["data"]
                        assert data["instances"] == place and data["definitions"] == [summary]
                        semantic = summary
                    else:
                        (data,) = reply["results"]
                        assert data["instances"] == graph["instances"]
                        if compact:
                            assert data["definitions"] == [
                                {"edge_count": faces * 3 + 1, "face_count": faces, "attributes": expected}
                            ]
                        else:
                            assert data == graph
                        semantic = expected
                    sizes.add(len(encode_sorted(data)))
                    return {
                        "placements": 64,
                        "faces": faces,
                        "digest": sha256(encode_sorted(semantic)).hexdigest(),
                    }

                case = f"{tag}.{kind}"
                assert "error" not in sample(case, run, verify, refresh)
                assert len(sizes) == 1
                print(json.dumps({"output": case, "bytes": sizes.pop()}), flush=True)
            report(proc, "mcp", tag)
            if backend:
                report(backend, "workbench", tag)


def snapshots(path):
    """Give the host transfer test both projections from the exact same revision."""
    pairs = []
    for faces, dense in ((64, False), (240, True), (2048, False)):
        with pipe(True) as (call, _):
            steps, table = workload(faces, dense)
            made = call(recipe(steps, "apply", call(recipe())["revision"]))
            assert made["ok"], made.get("error")
            targets = [{"id": uid} for uid in made["events"][0]["changes"]["created"]]
            # Each selection already consumes the entire 64-placement budget.
            projections = []
            for step in [
                {"op": "read_meshes", "targets": targets, "with_attributes": True},
                {"op": "read_mesh_attributes", "targets": targets},
            ]:
                reply = call(recipe([step], base=made["revision"]))
                assert reply["ok"] and not reply["events"], reply.get("error")
                assert reply["document_id"] == made["document_id"] and reply["revision"] == made["revision"]
                projections.append(reply["results"][0])
            graph, reduced = projections
            assert graph["instances"] == reduced["instances"]
            assert graph["attributes"] == [reduced["definitions"][0]["attributes"]] == [table]
            pairs.append(
                [
                    faces,
                    [
                        {
                            "document_id": made["document_id"],
                            "revision": made["revision"],
                            "results": [value],
                        }
                        for value in projections
                    ],
                ]
            )
    with open(path, "xb") as target:
        target.write(encode_sorted(pairs))


if __name__ == "__main__" and sys.argv[1:2] == ["snapshots"]:
    snapshots(sys.argv[2])
elif __name__ == "__main__":
    compact = os.environ["FORMO_COMPACT_READ"] == "1"
    for bound in (False, True):
        for faces, dense in ((64, False), (240, True), (2048, False)):
            exercise(bound, faces, dense, compact)
