# SPDX-License-Identifier: GPL-3.0-or-later
"""Authored connectivity, including edges which must not split the surface."""
import json

import pytest

from core import lazy_mesh
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_edges import read
from tests.test_formo_model_linework import EXAMPLES, SQUARE, as_json
from tests.test_formo_model_topology import meshes


PANEL = json.loads((EXAMPLES / "build-mesh.json").read_bytes())["steps"][0]
NONMANIFOLD = {"points": [[0, 0, 0], [2000, 0, 0], [0, 300, 0], [0, 0, 700],
                          [0, -500, -1000], [500, -500, 0], [500, 500, 0]],
               "faces": [[[0, 1, 2]], [[1, 0, 3]], [[0, 1, 4]]],
               "edges": [[5, 6]], "hidden": [0, 1], "soft": [1]}
WIRE = {"points": SQUARE[:-1], "edges": [[2, 1], [3, 0], [0, 1], [2, 3]], "soft": [0], "hidden": [2]}
TILTED = {"points": [[0, 0, 0], [1000, 0, 500], [1000, 1000, 500], [0, 1000, 0]],
          "faces": [[[2, 1, 0, 3]]]}
SPLIT = {"points": SQUARE[:-1], "faces": [[[0, 1, 2]], [[2, 3, 0]]]}


@pytest.mark.parametrize("mesh,counts", [
    (PANEL["mesh"], [0] + [1]*9),
    (NONMANIFOLD, [0, 3] + [1]*6),
    (WIRE, [0]*4),
    (TILTED, [1]*4),
    (SPLIT, [1, 1, 2, 1, 1]),
])
def test_mesh_graph_history_materialization_and_file_both_ways(document, tmp_path, mesh, counts):
    cli, _ = binaries()
    ref = {"ref": "panel"}
    steps = [dict(PANEL, mesh=mesh), meshes(ref), read(ref), {"op": "inspect", "target": ref}]
    dry = apply(document, steps, action="preview", access=False)
    assert dry["ok"], dry.get("error")
    assert not dry["events"] and not document.history.undo_stack
    assert as_json(dry["results"]) == execute_cli([cli, "run"], recipe("preview", steps))["results"]
    assert apply(document, steps, access=False)["error"]["code"] == "permission"
    created = apply(document, steps)
    assert created["ok"], created.get("error")
    group, = document.scene.groups
    target = {"id": group.uid}
    assert group.ext == {"formo.mesh.v1": 1}
    query = [meshes(target), read(target), {"op": "inspect", "target": target}]
    expected = as_json(created["results"][1:])
    graph, = expected[0]["definitions"]
    edges = expected[1]["items"]
    assert [e["faces"] for e in edges] == counts
    assert len(graph["points"]) == len(mesh["points"])
    assert len(graph["faces"]) == len(mesh.get("faces", []))
    assert graph.get("soft", []) == mesh.get("soft", [])
    assert graph.get("hidden", []) == mesh.get("hidden", [])
    assert expected[2]["topology"]["loose_edges"] == counts.count(0)
    if mesh == PANEL["mesh"]:
        assert expected[2]["topology"]["area_m2"] == pytest.approx(11)
        assert graph["faces"] == [[[3, 2, 4, 5, 6], [7, 8, 9, 10]]]

    def check(doc):
        reply = apply(doc, query, action="query", access=False)
        assert reply["ok"], reply.get("error")
        assert as_json(reply["results"]) == expected

    assert lazy_mesh.plan_of(group.mesh) is not None
    check(document)
    assert len(document.history.undo_stack) == 1 and document.history.undo()
    assert not document.scene.groups and document.history.redo()
    assert document.scene.groups == [group]
    check(document)
    base, native = tmp_path / "live.fm", tmp_path / "native.fm"
    igz.save_scene(document.scene, base)
    reply = execute_cli([cli, "run", "--open", base, "--output", native],
                        recipe("apply", [*query, {"op": "rename", "target": target, "name": "Panel"}]))
    assert reply["ok"] and reply["results"][:3] == expected
    back = Document(native)
    try:
        # Compare under the same object metadata.
        assert apply(back, [{"op": "rename", "target": target, "name": group.name}])["ok"]
        check(back)
    finally:
        back.close()
    assert [len(e.faces) for e in group.mesh.edges] == counts
    check(document)


def test_mesh_instances_source_and_independence(document, tmp_path):
    a, b = {"ref": "panel"}, {"ref": "other"}
    steps = [PANEL, {"op": "make_component", "target": a},
             {"op": "instance", "target": a, "as": "other", "origin": [4321, 2222, 0]},
             {"op": "mirror", "target": b, "axis": "x"}, meshes(a, b)]
    made = apply(document, steps)
    assert made["ok"], made.get("error")
    first, other = document.scene.groups
    assert first.ext == other.ext == {"formo.mesh.v1": 1} and first.ext is not other.ext
    assert first.mesh is other.mesh and len(made["results"][-1]["definitions"]) == 1
    query = [meshes({"id": first.uid}, {"id": other.uid})]
    cli, _ = binaries()
    path = tmp_path / "shared.fm"
    igz.save_scene(document.scene, path)
    assert execute_cli([cli, "run", "--open", path], recipe("query", query))["results"] == as_json(made["results"][-1:])
    result = apply(document, [{"op": "make_unique", "target": {"id": other.uid}}, *query])
    assert result["ok"] and len(result["results"][-1]["definitions"]) == 2
    assert first.mesh is not other.mesh and first.ext == other.ext
    assert document.history.undo() and first.mesh is other.mesh
    assert document.history.redo() and first.mesh is not other.mesh


@pytest.mark.parametrize("mesh,code", [
    (dict(WIRE, soft=[2, 2]), "edge_flags"), (dict(WIRE, hidden=[4]), "edge_flags"),
    (dict(WIRE, curved=[0]), "curve"), (dict(WIRE, edges=[[0, 1], [1, 0]], hidden=[]), "edge"),
    (dict(SPLIT, faces=[[]]), "face"), (dict(SPLIT, faces=[[[0, 1]]]), "face"),
    (dict(SPLIT, faces=[[[0, 1, 2, 0]]]), "face"), (dict(SPLIT, faces=[[[0, 1, 4]]]), "face"),
    (dict(SPLIT, faces=[[[0, 2, 3, 1]]]), "polygon"),
    (dict(TILTED, points=TILTED["points"][:3]+[[0, 1000, 1]]), "non_planar"),
    (dict(PANEL["mesh"], faces=[[[0, 1, 2, 3, 4], [8, 7, 6, 5]]]), "winding"),
    (dict(SPLIT, points=[*SQUARE[:-1], [2000, 100, 20]]), "linework"),
    (dict(WIRE, points=[*SQUARE[:3], [0.01, 0, 0]]), "size"),
])
def test_invalid_graph_cannot_publish_earlier_commands(document, mesh, code):
    start = document.revision
    bad = apply(document, [{"op": "box", "size": [100]*3}, dict(PANEL, mesh=mesh)])
    assert not bad["ok"] and bad["error"]["code"] == code, bad.get("error")
    assert bad["error"]["step"] == 1 and not bad["results"] and not bad["events"]
    assert start == document.revision and not document.scene.groups and not document.history.undo_stack


@pytest.mark.parametrize("mesh,op", [(WIRE, "fill_profile"), (SPLIT, "extrude")])
def test_explicit_topology_never_autofills_or_becomes_a_prism(document, mesh, op):
    target = {"ref": "panel"}
    change = {"op": op, "target": target}
    if op == "extrude":
        change["height"] = 1234
    before = document.revision
    reply = apply(document, [dict(PANEL, mesh=mesh), change])
    assert not reply["ok"] and document.revision == before
    assert not document.scene.groups and not document.history.undo_stack
