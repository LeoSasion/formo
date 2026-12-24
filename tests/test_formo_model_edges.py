# SPDX-License-Identifier: GPL-3.0-or-later
"""A page of directed FORMO edges is independent of tessellation and transport."""
import math

import pytest

from core import lazy_mesh
from formats import igz
from scripts import workbench_model_api as model
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_linework import WIRE, as_json
from tests.test_formo_wasm_plugins import modules


def read(target, offset=0, limit=100):
    return {"op": "list_edges", "target": target, "offset": offset, "limit": limit}


HOLES = {"op": "polygon", "vertices": [[0, 0], [12000, 0], [12000, 8000], [0, 8000]],
         "holes": [[[1000, 1000], [1000, 7000], [11000, 7000], [11000, 1000]]]}
CYLINDER = {"op": "cylinder", "radius": 800, "height": 2500, "segments": 768}
POLYLINE = {"op": "linework", "points": [[i, 0, i * 1000] for i in range(514)]}


@pytest.mark.parametrize("spec,n,adj", [
    (WIRE[0], 4, 0), (POLYLINE, 513, 0), (HOLES, 8, 1),
    ({"op": "rectangle", "size": [5000, 1000]}, 4, 1),
    ({"op": "box", "size": [5000, 1000, 3333]}, 12, 2),
    (dict(CYLINDER, segments=10), 30, 2), (CYLINDER, 2304, 2),
])
def test_edge_page_order_attributes_and_fm_hosts(document, tmp_path, spec, n, adj):
    cli, _, inspector = modules()
    ref = {"ref": "shape"}
    offsets = [0, 2, max(0, n - 11), n, n + 17]
    steps = [dict(spec, **{"as": "shape"}), *[read(ref, k, 13) for k in offsets]]
    dry = apply(document, steps, action="preview", access=False)
    assert dry["ok"], dry.get("error")
    assert as_json(dry["results"]) == execute_cli([cli, "run"], recipe("preview", steps))["results"]
    created = apply(document, steps)
    assert created["ok"], created.get("error")
    uid, = created["events"][0]["changes"]["created"]
    group, = document.scene.groups
    assert uid == group.uid
    query = [read({"id": uid}, k, 13) for k in offsets]
    expected = as_json(created["results"][1:])
    state = document.revision, len(document.history.undo_stack)
    # Staged Rust, editable workbench, and the deferred plan have to agree.
    cached = lazy_mesh.plan_of(group.mesh)
    found = apply(document, query, action="query", access=False)
    assert found["ok"] and not found["events"], found.get("error")
    assert as_json(found["results"]) == expected
    assert lazy_mesh.plan_of(group.mesh) is cached
    assert (document.revision, len(document.history.undo_stack)) == state
    path = tmp_path / "edges.fm"
    igz.save_scene(document.scene, path)
    assert execute_cli([cli, "run", "--open", path], recipe("query", query))["results"] == expected
    args = {"id": uid, "offset": offsets[2], "limit": 13}
    plugin = execute_cli([cli, "run", "--open", path, "--plugin", inspector,
                          "--command", "formo.inspect.edges"], {"action": "query", "arguments": args})
    assert plugin["results"] == expected[2:3]
    back = Document(path)
    try:
        assert as_json(apply(back, query, action="query", access=False)["results"]) == expected
    finally:
        back.close()
    vertices = {v: i for i, v in enumerate(group.mesh.vertices)}
    for offset, page in zip(offsets, expected, strict=True):
        assert page["kind"] == "edges" and page["id"] == uid
        assert (page["total"], page["offset"]) == (n, offset)
        assert [r["index"] for r in page["items"]] == list(range(offset, min(offset + 13, n)))
        for row in page["items"]:
            edge = group.mesh.edges[row["index"]]
            assert row["vertices"] == [vertices[edge.v0], vertices[edge.v1]]
            assert row["faces"] == len(edge.faces) == adj
            assert row["soft"] == edge.soft and row["hidden"] == edge.hidden
            assert row["curved"] == (edge.curve is not None)
            delta = [x / 1000 for x in spec.get("origin", [0, 0, 0])]
            for key, vertex in [("start", edge.v0), ("end", edge.v1)]:
                pt = [d + x for x, d in zip(vertex.position.toTuple(), delta)]
                assert row[key] == pt
            assert row["length_m"] == pytest.approx(math.dist(row["start"], row["end"]), rel=1e-13)
    assert as_json(apply(document, query, action="query", access=False)["results"]) == expected


def test_edge_pages_follow_changed_definitions_and_resolve_history(document):
    t = {"ref": "sheet"}
    other = {"ref": "other"}
    cmds = [dict(HOLES, **{"as": "sheet"}), read(t), {"op": "extrude", "target": t, "height": 750},
            read(t), {"op": "make_component", "target": t},
            {"op": "instance", "target": t, "origin": [10000, 2000, 3000], "as": "other"},
            {"op": "rotate_z", "target": other, "degrees": 90},
            {"op": "mirror", "target": other, "axis": "x"},
            {"op": "make_unique", "target": other}, read(other)]
    doc = document
    reply = apply(doc, cmds)
    assert reply["ok"], reply.get("error")
    left, right = reply["events"][0]["changes"]["created"]
    rows = reply["results"]
    assert [rows[k]["total"] for k in (1, 3, 9)] == [8, 24, 24]
    assert all(e["faces"] == 1 for e in rows[1]["items"])
    a, b = doc.scene.groups
    assert a.mesh is not b.mesh
    commands = [read({"id": item}) for item in (left, right)]
    for before in (False, True):
        if before:
            assert apply(doc, [], action="undo")["ok"] and not doc.scene.groups
            assert apply(doc, [], action="redo")["ok"]
        assert apply(doc, commands, action="query")["results"] == [rows[3], rows[9]]
        for edge, original in zip(rows[9]["items"], b.mesh.edges, strict=True):
            assert edge["faces"] == 2
            assert tuple(edge["start"]) == b.xform.map(original.v0.position).toTuple()
            assert tuple(edge["end"]) == b.xform.map(original.v1.position).toTuple()


def test_edge_pages_keep_authored_flags_and_nonmanifold_incidence(document):
    from PySide6.QtGui import QVector3D as V
    from core.group import Group

    group = Group(name="Edited")
    document.scene.groups.append(group)
    m = group.mesh
    a, b = V(0, 0, 0), V(3, 4, 0)
    first = m.add_edge(a, b)
    for p in [V(0, 0, 1), V(0, 1, -1), V(0, -1, -1)]:
        m.add_face([a, b, p])
    last = m.add_edge(V(-1, 5, 0), V(2, 5, 0))
    last.soft = last.hidden = True
    last.curve = 44
    group.locked = True
    assert len(first.faces) == 3
    query = [read({"id": group.uid})]
    result = apply(document, query, action="query", access=False)
    assert result["ok"] and not result["events"]
    rows = result["results"][0]["items"]
    assert rows[0]["length_m"] == 5 and rows[0]["faces"] == 3
    assert rows[-1]["faces"] == 0 and rows[-1]["length_m"] == 3
    assert all(rows[-1][k] for k in ("soft", "hidden", "curved"))
    assert not document.history.undo_stack
    group.children.append(Group(name="Child"))
    assert apply(document, query, action="query")["error"]["code"] == "placement"


def test_edge_pages_check_revision_limits_and_existing_profile_rollback(document):
    doc = document
    first = apply(doc, [HOLES])
    uid, = first["events"][0]["changes"]["created"]
    t = {"id": uid}
    before = doc.scene.groups[0].mesh
    state = doc.revision, doc.history.state
    edits = [read(t), {"op": "extrude", "target": t, "height": 1500}, read(t)]
    for bad in [[read(t, limit=0)], [read(t, limit=101)], [read(t, 2**31)], [read(t)] * 9]:
        failed = apply(doc, edits + bad)
        assert failed["error"]["code"] == "limit" and not failed["results"] and not failed["events"]
        assert state == (doc.revision, doc.history.state)
        assert doc.scene.groups[0].mesh is before
    ok = apply(doc, edits)
    assert [ok["results"][k]["total"] for k in (0, 2)] == [8, 24]
    stale = model.execute(doc, recipe("query", [read(t)], state[0]), allow_edit=False)
    assert stale["error"]["code"] == "conflict"
    assert apply(doc, [read(t)], action="query")["results"][0] == ok["results"][2]
    assert apply(doc, [], action="undo")["ok"]
    assert apply(doc, [read(t)], action="query")["results"][0] == ok["results"][0]


@pytest.mark.parametrize("item", [CYLINDER, POLYLINE])
def test_edge_page_repeated_borrow_and_materialization_agree_on_every_row(document, item):
    doc = document
    result = apply(doc, [item])
    uid, = result["events"][0]["changes"]["created"]
    group, = doc.scene.groups
    mesh = group.mesh
    plan = lazy_mesh.plan_of(mesh)
    assert plan is not None
    size = len(plan.edges)
    queries = [read({"id": uid}, i, 97) for i in range(0, size, 97)]
    batches = [queries[i:i + 10] for i in range(0, len(queries), 10)]
    state = doc.revision, doc.history.state

    def collect():
        items = []
        for commands in batches:
            reply = apply(doc, commands, access=False, action="query")
            assert reply["ok"] and not reply["events"], reply.get("error")
            for page in reply["results"]:
                items.extend(page["items"])
        assert [row["index"] for row in items] == list(range(size))
        assert state == (doc.revision, doc.history.state)
        return items

    cached = collect()
    assert lazy_mesh.plan_of(mesh) is plan
    assert len(mesh.edges) == size and lazy_mesh.plan_of(mesh) is None
    assert collect() == cached


def test_edge_page_read_on_an_existing_annotated_file(tmp_path, document):
    path = dict(POLYLINE, points=[[0, 0, i * 1000] for i in range(2049)])
    assert apply(document, [path])["ok"]
    group, = document.scene.groups
    mesh = group.mesh
    mesh.edges[210].hidden = True
    mesh.edges[211].soft = True
    mesh.edges[212].curve = 27
    query = [read({"id": group.uid}, 208, 10)]
    original = apply(document, query, access=False, action="query")["results"]
    assert original[0]["items"][2]["hidden"]
    assert original[0]["items"][3]["soft"]
    assert original[0]["items"][4]["curved"]
    # Real format-3 document using the normal large-model thresholds.
    assert apply(document, [dict(CYLINDER, segments=2048)] * 4)["ok"]
    file = tmp_path / "annotated.fm"
    igz.save_scene(document.scene, file)
    reopened = Document(file)
    try:
        assert lazy_mesh.plan_of(reopened.scene.groups[0].mesh) is not None
        actual = apply(reopened, query, action="query", access=False)
        assert actual["results"] == original
        assert actual["revision"] == reopened.revision
    finally:
        reopened.close()
