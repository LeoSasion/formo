# SPDX-License-Identifier: GPL-3.0-or-later
"""Original loops and graph indices for scoped public plugin data reads."""
import pytest

from core import lazy_mesh
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_edges import CYLINDER, HOLES, read
from tests.test_formo_model_linework import WIRE, as_json
from tests.test_formo_model_members import FILE, PAIR, tower  # noqa: F401


def meshes(*targets):
    return {"op": "read_meshes", "targets": list(targets)}


@pytest.mark.parametrize("spec", [
    WIRE[0], HOLES, {"op": "rectangle", "size": [1234, 3344]},
    {"op": "box", "size": [3321, 123, 456]}, dict(CYLINDER, segments=9), CYLINDER,
])
def test_original_graph_across_projection_deferred_realized_and_saved(document, tmp_path, spec):
    cli, _ = binaries()
    steps = [dict(spec, **{"as": "part"}), meshes({"ref": "part"})]
    dry = apply(document, steps, action="preview", access=False)
    assert dry["ok"], dry.get("error")
    assert as_json(dry["results"]) == execute_cli([cli, "run"], recipe("preview", steps))["results"]
    created = apply(document, steps)
    assert created["ok"], created.get("error")
    group, = document.scene.groups
    expected = as_json(created["results"][-1])
    data, = expected["definitions"]
    uid = group.uid
    query = [meshes({"id": uid})]
    state = (document.revision, len(document.history.undo_stack))
    plan = lazy_mesh.plan_of(group.mesh)
    report = apply(document, query, action="query", access=False)
    assert report["ok"] and not report["events"], report.get("error")
    assert as_json(report["results"]) == [expected]
    assert lazy_mesh.plan_of(group.mesh) is plan
    assert state == (document.revision, len(document.history.undo_stack))
    path = tmp_path / "graph.fm"
    igz.save_scene(document.scene, path)
    assert execute_cli([cli, "run", "--open", path], recipe("query", query))["results"] == [expected]
    other = Document(path)
    try:
        assert as_json(apply(other, query, action="query")["results"]) == [expected]
    finally:
        other.close()
    m = group.mesh
    ids = {v: i for i, v in enumerate(m.vertices)}
    assert data["points"] == [list(v.position.toTuple()) for v in m.vertices]
    assert data["edges"] == [[ids[e.v0], ids[e.v1]] for e in m.edges]
    assert data["faces"] == [[[ids[v] for v in r] for r in [f.loop, *f.hole_loops]] for f in m.faces]
    for k in ("soft", "hidden", "curved"):
        assert data.get(k, []) == [i for i, e in enumerate(m.edges)
                                   if (e.curve is not None if k == "curved" else getattr(e, k))]
    assert as_json(apply(document, query, action="query")["results"]) == [expected]


def test_nested_prototypes_have_one_local_graph_and_different_world_edges(tower):
    query = [meshes(*PAIR), *(read(t) for t in PAIR)]
    cli, _ = binaries()
    result = apply(tower, query, action="query", access=False)
    assert result["ok"], result.get("error")
    rows = as_json(result["results"])
    assert execute_cli([cli, "run", "--open", FILE], recipe("query", query))["results"] == rows
    parts = rows[0]["instances"]
    graph, = rows[0]["definitions"]
    assert [p["definition"] for p in parts] == [0, 0]
    for target, placement, page in zip(PAIR, parts, rows[1:]):
        obj = placement["object"]
        assert obj["id"] == target["path"][-1] and not obj["editable"] and "prototype_id" not in obj
        for i, e in enumerate(page["items"]):
            assert graph["edges"][i] == e["vertices"]
            for j, point in zip(e["vertices"], (e["start"], e["end"])):
                world = [v + sum(a * b for a, b in zip(axis, graph["points"][j]))
                         for v, axis in zip(obj["translation"], placement["axes"])]
                assert world == point


def test_definitions_and_selection_use_staged_forks_then_rollback(document):
    a, b = {"ref": "a"}, {"ref": "b"}
    steps = [dict(HOLES, **{"as": "a"}), {"op": "extrude", "target": a, "height": 1000},
             {"op": "make_component", "target": a},
             {"op": "instance", "target": a, "as": "b", "origin": [4321, 2222, 0]},
             {"op": "mirror", "target": b, "axis": "x"}, meshes(a, b),
             {"op": "make_unique", "target": b}, {"op": "set_component_height", "target": b,
                                                 "height": 2000, "expected": 1},
             {"op": "read_meshes", "targets": {"filter": {"hidden": False}, "expected": 2}}]
    revision = document.revision
    failed = apply(document, [*steps, meshes(a, a)])
    assert not failed["ok"] and failed["error"]["code"] == "duplicate_target"
    assert failed["error"]["item"] == 1 and not failed["results"] and not failed["events"]
    assert revision == document.revision and not document.scene.groups
    result = apply(document, steps)
    assert result["ok"], result.get("error")
    shared, separate = [result["results"][i] for i in (5, -1)]
    assert len(shared["definitions"]) == 1
    assert [r["definition"] for r in separate["instances"]] == [0, 1]
    assert [max(p[2] for p in m["points"]) for m in separate["definitions"]] == [1., 2.]
    live = apply(document, steps[-1:], action="query")
    assert as_json(live["results"]) == [as_json(separate)]
    assert document.history.undo() and not document.scene.groups
    assert document.history.redo()
    assert as_json(apply(document, steps[-1:], action="query")["results"]) == [as_json(separate)]


def test_authored_free_geometry_is_read_only_even_when_nonmanifold(document):
    from PySide6.QtGui import QVector3D as V
    from core.group import Group

    g = Group(name="Uneven")
    document.scene.groups.append(g)
    a, b = V(0, 0, 0), V(3, 4, 0)
    g.mesh.add_edge(a, b)
    for p in [V(0, 0, 1), V(0, 1, -1), V(0, -1, -1)]:
        g.mesh.add_face([a, b, p])
    e = g.mesh.add_edge(V(1, 0, 1), V(2, 0, 1))
    e.soft = e.hidden = True
    e.curve = 77
    g.locked = True
    reply = apply(document, [meshes({"id": g.uid})], action="query", access=False)
    assert reply["ok"], reply.get("error")
    data, = as_json(reply["results"])
    graph, = data["definitions"]
    assert len(graph["faces"]) == 3 and len(graph["edges"]) == 8
    assert all(0 in ring and 1 in ring for (ring,) in graph["faces"])
    assert graph["hidden"] == graph["soft"] == graph["curved"] == [7]
    assert data["instances"][0]["object"]["locked"]
    assert not document.history.undo_stack


def test_topology_request_budgets_cover_all_reads_and_discard_staged_changes(document):
    def attempt(spec, count, last):
        query = meshes({"ref": "part"})
        steps = [dict(spec, **{"as": "part"}), *([query] * count)]
        before = document.revision, document.history.state
        reply = apply(document, steps)
        assert not reply["ok"] and reply["error"]["code"] == "limit", reply.get("error")
        assert reply["error"]["step"] == last
        assert not reply["events"] and not reply["results"]
        assert before == (document.revision, document.history.state)
        assert not document.scene.groups

    # Each 768-segment cylinder costs 1536 vertices, 4608 edge indices
    # and 4608 loop indices. Twelve fit, thirteen exceed the shared budget.
    attempt(CYLINDER, 13, 13)
    attempt({"op": "rectangle", "size": [1000, 800]}, 65, 65)
