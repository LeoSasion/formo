# SPDX-License-Identifier: GPL-3.0-or-later
"""Snap against model edges in world units without triangulating or editing."""
import json
import math

import numpy as np
import pytest

from core import lazy_mesh
from formats import igz
from scripts import workbench_model_api as model
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_edges import CYLINDER, HOLES, POLYLINE, read
from tests.test_formo_model_linework import EXAMPLES, SQUARE, as_json
from tests.test_formo_wasm_plugins import modules

STEPS = json.loads((EXAMPLES / "snap-points.json").read_bytes())["steps"]
TOOL = "formo.inspect.snap"
P = {"ref": "p"}


def snap(*points, targets=None, tolerance=0, **more):
    return {"op": "snap_points", "targets": [P] if targets is None else targets,
            "points": list(points), "tolerance": tolerance, **more}


def query(doc, step):
    state = doc.revision, doc.history.state
    response = apply(doc, [step], action="query", access=False)
    assert response["ok"] and not response["events"], response.get("error")
    assert (doc.revision, doc.history.state) == state
    row, = response["results"]
    assert row["kind"] == "snaps"
    return as_json(row["items"])


def test_snap_points_across_hole_and_independent_crossing(document, tmp_path):
    doc = document
    cli, _, inspector = modules()
    start = doc.revision
    dry = apply(doc, STEPS, action="preview", access=False)
    assert dry["ok"] and not dry["events"], dry.get("error")
    assert apply(doc, STEPS, action="validate", access=False)["ok"] and start == doc.revision
    assert as_json(dry["results"]) == execute_cli([cli, "run"], recipe("preview", STEPS))["results"]
    made = apply(doc, STEPS)
    slab, axes = made["events"][0]["changes"]["created"]
    step = dict(STEPS[-2], targets=[{"id": slab}, {"id": axes}])
    hits = query(doc, step)
    assert hits == as_json(made["results"][-2]["items"])
    a, b, c, d, e = hits
    assert [a["id"], b["id"], c["id"], d, e["id"]] == [slab, slab, slab, None, axes]
    assert a["feature"] == "vertex" and a["point"] == [2, 1, 3.25]
    assert b["feature"] == "midpoint" and b["point"] == [3, 1, 3.25]
    assert c["feature"] == "edge" and c["point"] == pytest.approx([4, 1.35, 3.25])
    assert c["distance_m"] == pytest.approx(.003)
    assert e["feature"] == "midpoint" and e["vertex"] is None and e["edge"] == 0
    assert as_json(made["results"][-1]["items"]) == [None]
    assert model.execute(doc, recipe("query", [step], start), allow_edit=False)["error"]["code"] == "conflict"
    path = tmp_path / "捕捉.fm"
    igz.save_scene(doc.scene, path)
    original = path.read_bytes()
    args = {k: v for k, v in step.items() if k != "op"}
    cmd = [cli, "run", "--open", path]
    direct = execute_cli(cmd, recipe("query", [step]))
    guest = execute_cli(cmd + ["--plugin", inspector, "--command", TOOL],
                        {"action": "query", "arguments": args})
    assert guest["results"] == direct["results"] == [{"kind": "snaps", "items": hits}]
    assert not guest["events"] and original == path.read_bytes()
    back = Document(path)
    try:
        assert query(back, step) == hits
    finally:
        back.close()
    assert doc.history.undo() and not doc.scene.groups
    assert doc.history.redo() and query(doc, step) == hits


def test_snap_reads_current_placement_and_height_in_request(document):
    point = [1000, 0, 2000]
    peer = {"ref": "peer"}
    steps = [{"op": "linework", "points": SQUARE, "as": "p"}, snap(point),
             {"op": "fill_profile", "target": P}, snap([500, 500, 0]),
             {"op": "extrude", "target": P, "height": 1000}, snap(point),
             {"op": "set_height", "target": P, "height": 2000}, snap(point),
             {"op": "make_component", "target": P},
             {"op": "instance", "target": P, "origin": [0, 0, 0], "as": "peer"},
             snap(point, targets=[peer, P]), snap(point, targets=[P, peer]),
             {"op": "make_unique", "target": peer},
             {"op": "rotate", "target": peer, "axis": "x", "degrees": 90},
             {"op": "mirror", "target": peer, "axis": "x"},
             snap([-1000, -2000, 0], point, targets=[peer]),
             snap(point, targets={"filter": {"layer": "Layer 0"}, "expected": 2})]
    result = apply(document, steps)
    assert result["ok"], result.get("error")
    rows = as_json(result["results"])
    a, b = result["events"][0]["changes"]["created"]
    assert rows[1]["items"] == rows[3]["items"] == rows[5]["items"] == [None]
    assert [rows[k]["items"][0]["id"] for k in (7, 10, 11, 15, 16)] == [a, b, a, b, a]
    assert rows[15]["items"][1] is None
    assert query(document, snap(point, targets=[{"id": b}, {"id": a}])) == rows[16]["items"]


def test_hidden_loose_non_manifold_and_locked(document):
    from PySide6.QtGui import QVector3D as V
    from core.group import Group

    group = Group(name="Edited")
    document.scene.groups.append(group)
    graph = group.mesh
    a, b = V(0, 0, 0), V(3, 4, 0)
    first = graph.add_edge(a, b)
    for p in [V(0, 0, 1), V(0, 1, -1), V(0, -1, -1)]:
        graph.add_face([a, b, p])
    last = graph.add_edge(V(-1, 5, 0), V(2, 5, 0))
    last.hidden = last.soft = True
    last.curve = 13
    group.locked = True
    assert len(first.faces) == 3
    q = snap([1500, 2000, 0], [500, 5000, 0], targets=[{"id": group.uid}])
    shared, hidden = query(document, q)
    assert shared["feature"] == "midpoint" and shared["edge"] == 0 and hidden is None
    same, exposed = query(document, dict(q, include_hidden=True))
    assert shared == same
    assert all(exposed[k] for k in ("hidden", "soft", "curved"))
    assert query(document, dict(q, with_handles=True)) == [dict(shared, target=0), None]
    assert query(document, dict(q, with_handles=True, include_hidden=True)) == [
        dict(shared, target=0), dict(exposed, target=0)]
    group.children.append(Group(name="Child"))
    error = apply(document, [q], action="query", access=False)["error"]
    assert (error["code"], error["item"]) == ("placement", 0)


@pytest.mark.parametrize("bad,code,item", [
    (snap(), "limit", None),
    (snap(*([[0, 0, 0]] * 257)), "limit", None),
    (snap([0, 0, 0], tolerance=-.01), "range", None),
    (snap([0, 0, 0], [0, 1e13, 0]), "range", 1),
    (snap([0, 0, 0], targets=[P, P]), "duplicate_target", 1),
    (snap([0, 0, 0], targets={"filter": {"layer": "Layer 0"}, "expected": 2}), "count_mismatch", None),
])
def test_invalid_snap_rolls_back(document, bad, code, item):
    ok = apply(document, [dict(HOLES, **{"as": "p"})])
    assert ok["ok"] and document.history.undo()
    rev = document.revision
    steps = [dict(CYLINDER, **{"as": "p"}), snap([0, 0, 0]), bad]
    aborted = apply(document, steps)
    assert not aborted["ok"] and not aborted["events"] and not aborted["results"]
    error = aborted["error"]
    assert (error["code"], error.get("item"), error["step"]) == (code, item, 2)
    assert not document.scene.groups and document.revision == rev and document.history.redo()
    assert document.scene.groups[0].uid == ok["events"][0]["changes"]["created"][0]


def test_snap_budget_counts_instances_repeated_points_and_probes(document):
    clones = [{"op": "instance", "as": f"peer{i}", "target": P, "origin": [3000*i, 0, 0]}
              for i in range(1, 15)]
    ok = apply(document, [dict(CYLINDER, **{"as": "p"}), {"op": "make_component", "target": P},
                          *clones])
    ids = [{"id": k} for k in ok["events"][0]["changes"]["created"]]
    single = snap([800, 0, 0], targets=ids[:1], tolerance=.1)
    first = dict(single, targets=ids[:14])
    assert query(document, first)[0]["id"] == ids[0]["id"]
    for steps, index in [([dict(first, targets=ids)], 14), ([first, single], 0),
                         ([dict(first, targets=ids, with_handles=True)], 14),
                         ([dict(first, with_handles=True), single], 0),
                         ([dict(single, points=single["points"]*256), single], None)]:
        response = apply(document, steps, action="query", access=False)
        error = response["error"]
        assert (error["code"], error["step"], error.get("item")) == ("limit", len(steps)-1, index)
        assert not response["results"] and not response["events"]


def test_snap_keeps_query_precision_and_honors_units(document):
    line = {"op": "linework", "points": [[0, 0, 0], [1000, 0, 0]], "origin": [1e11, 0, 0]}
    # At 1e8 m a 1 m line collapses at storage precision. Keep that guard,
    # then probe a valid 16 m line only 250 mm from its first endpoint.
    assert apply(document, [line])["error"]["code"] == "precision"
    line["points"][1][0] = 16000
    uid, = apply(document, [line])["events"][0]["changes"]["created"]
    axes = [{"id": uid}]
    probe = [1e11+250, 3, 4]
    q = snap(probe, [1e11+250, 3, 4.01], targets=axes, tolerance=5)
    row, other = query(document, q)
    assert other is None and math.isclose(row["distance_m"], .005)
    assert row["parameter"] == 1/64 and row["point"] == [1e8+.25, 0, 0]
    for unit, scale in [("m", .001), ("cm", .1)]:
        step = dict(q, points=[[x*scale for x in p] for p in q["points"]], tolerance=5*scale)
        result = model.execute(document, dict(recipe("query", [step]), unit=unit), allow_edit=False)
        assert result["ok"], result.get("error")
        assert as_json(result["results"][0]["items"]) == [row, None]


def all_edges(doc, target):
    edges = []
    while True:
        pages = apply(doc, [read(target, len(edges))], action="query", access=False)
        assert pages["ok"], pages.get("error")
        row, = pages["results"]
        edges.extend(as_json(row["items"]))
        if len(edges) == row["total"]:
            return edges


def brute_force(edges, points, feature, radius):
    """Independent exhaustive distances from public edge pages, no spatial pruning."""
    a, b = (np.array([e[key] for e in edges]) for key in ("start", "end"))
    d = b - a
    lengths = (d*d).sum(axis=1)
    mid = (a + b) * .5
    n = len(edges)
    for q in np.asarray(points) * .001:
        candidates = []
        if feature in (None, "vertex"):
            pts = np.stack((a, b), axis=1).reshape((-1, 3))
            diff = pts - q
            dist = np.sqrt((diff*diff).sum(axis=1))
            k = int(dist.argmin())
            candidates.append((dist[k], "vertex", k//2, k % 2, pts[k]))
        if feature in (None, "midpoint"):
            diff = mid - q
            dist = np.sqrt((diff*diff).sum(axis=1))
            i = int(dist.argmin())
            candidates.append((dist[i], "midpoint", i, .5, mid[i]))
        if feature in (None, "edge"):
            t = np.clip(((q-a)*d).sum(axis=1)/lengths, 0, 1)
            pos = np.where(t[:, None] < .5, a + t[:, None]*d, b - (1-t)[:, None]*d)
            pos[t == .5] = mid[t == .5]
            diff = pos - q
            dist = np.sqrt((diff*diff).sum(axis=1))
            i = int(dist.argmin())
            candidates.append((dist[i], "edge", i, t[i], pos[i]))
        distance, kind, i, t, pos = min(candidates, key=lambda v: v[0])
        assert i < n
        if distance > radius * .001:
            yield None
        else:
            yield kind, edges[i], t, pos, distance


@pytest.mark.parametrize("shape", [HOLES, POLYLINE, CYLINDER,
                                   {"op": "box", "size": [1000, 1500, 1750]}])
def test_snap_matches_every_original_edge_with_or_without_deferred_plan(document, shape):
    rng = np.random.default_rng(918471)
    steps = [dict(shape, **{"as": "p"}), {"op": "rotate", "target": P, "axis": "y", "degrees": 90},
             {"op": "mirror", "target": P, "axis": "z"}]
    response = apply(document, steps)
    assert response["ok"], response.get("error")
    uid, = response["events"][0]["changes"]["created"]
    mesh = document.scene.groups[0].mesh
    plan = lazy_mesh.plan_of(mesh)
    target = {"id": uid}
    edges = all_edges(document, target)
    ends = np.array([[e["start"], e["end"]] for e in edges])
    chosen = ends[rng.integers(0, len(edges), 256)]
    pts = chosen[:, 0] + (chosen[:, 1] - chosen[:, 0])*rng.random((256, 1))
    pts[:32] = chosen[:32, 0]
    pts[32:64] = chosen[32:64].mean(axis=1)
    pts[64:] += rng.normal(size=(192, 3)) * .18
    probes = (pts * 1000).tolist()
    calls = []
    for feature in [None, "vertex", "midpoint", "edge"]:
        options = {"feature": feature} if feature else {}
        step = snap(*probes, targets=[target], tolerance=275, **options)
        actual = query(document, step)
        handled = query(document, dict(step, with_handles=True))
        assert handled == [None if hit is None else dict(hit, target=0) for hit in actual]
        calls.append((step, actual))
        for expected, got in zip(brute_force(edges, probes, feature, 275), actual, strict=True):
            if expected is None:
                assert got is None
                continue
            kind, edge, t, p, distance = expected
            assert (got["id"], got["feature"], got["edge"]) == (uid, kind, edge["index"])
            assert got["vertex"] == (edge["vertices"][int(t)] if kind == "vertex" else None)
            assert got["parameter"] == pytest.approx(t, abs=1e-13)
            assert got["point"] == pytest.approx(p, abs=1e-12)
            assert got["distance_m"] == pytest.approx(distance, abs=1e-12)
            assert all(got[k] == edge[k] for k in ("soft", "hidden", "curved"))
    assert lazy_mesh.plan_of(mesh) is plan
    assert len(mesh.edges) == len(edges)
    for step, initial in calls:
        assert query(document, step) == initial


def test_tied_targets_tight_inclusive_limit_and_long_coordinates(document):
    # Force a hierarchy even though all its boxes coincide. Its visitation
    # order must never affect the stable preference for target, edge and end.
    shape = {"op": "box", "size": [16000, 16000, 16000], "as": "p", "origin": [1e11, 0, 0]}
    copies = [{"op": "instance", "target": P, "origin": shape["origin"]}
              for _ in range(31)]
    reply = apply(document, [shape, {"op": "make_component", "target": P}, *copies])
    assert reply["ok"], reply.get("error")
    ids = [{"id": uid} for uid in reply["events"][0]["changes"]["created"]]
    cases = [([1e11, 0, 0], 0), ([1e11, -3, -4], 5), ([0, 0, 0], 1e11),
             ([1e11-1, 0, 0], .99), ([1e11 + 12345, 1, 0], 5)]
    for point, radius in cases:
        for targets in (ids, ids[::-1]):
            single = query(document, snap(point, targets=targets[:1], tolerance=radius))
            bulk = query(document, snap(*([point]*32), targets=targets, tolerance=radius))
            # The same edge on two coincident occurrences is still ambiguous.
            # Changing the number of probes alone cannot change any field.
            tied = query(document, snap(point, targets=targets, tolerance=radius))
            assert tied * 32 == bulk
            if single[0] is not None and single[0]["feature"] == "edge":
                assert tied == [dict(single[0], multiple_edges=True)]
            else:
                assert tied == single
            if radius == .99:
                assert single == [None]
            else:
                assert single[0]["id"] == targets[0]["id"]


def test_snap_nearest_uses_actual_stored_coordinates_at_crossings(document):
    # Horizontal and vertical lines through nominal grid positions are
    # independent. At the first crossing the vertical is slightly closer,
    # at the second both computed 3D distances round to the same value.
    points = [[-3000, -2560, 0], [3000, -2560, 0], [-3000, -2300, 0],
              [3000, -2300, 0], [1200, -3000, 0], [1200, 3000, 0]]
    line = {"op": "linework", "points": points, "edges": [[0, 1], [2, 3], [4, 5]]}
    uid, = apply(document, [line])["events"][0]["changes"]["created"]
    a, b = query(document, snap([1200, -2560, 2], [1200, -2300, 2], targets=[{"id": uid}],
                                tolerance=3, feature="edge"))
    assert (a["edge"], b["edge"]) == (2, 1)
    assert a["vertex"] is b["vertex"] is None
