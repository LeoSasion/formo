# SPDX-License-Identifier: GPL-3.0-or-later
"""Scoped face hits in original geometry through both hosts and the public Rust plugin."""
import json
import math
import random

import pytest

from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_edges import CYLINDER
from tests.test_formo_model_edit_topology import DIAGONAL, edit as change, matches, resolve
from tests.test_formo_model_linework import EXAMPLES, as_json
from tests.test_formo_model_members import FILE, PAIR, tower  # noqa: F401
from tests.test_formo_model_rays import BOX, P, STEPS, cast, ray
from tests.test_formo_model_snap import snap
from tests.test_formo_model_topology import meshes
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import bound_flags
from tests.test_formo_wasm_plugins import modules
from tests.test_formo_workbench import request_workbench  # noqa: F401


def trace(targets, *rays, **kw):
    return dict(op="trace_rays", targets=targets, rays=list(rays), **kw)


def scoped(targets, *rays):
    return dict(cast(*rays, targets=targets), with_handles=True)


def assert_first(hits, stacks):
    assert hits["targets"] == stacks["targets"]
    for hit, stack in zip(hits["items"], stacks["items"], strict=True):
        if not stack["hits"]:
            assert hit is None
            continue
        first = stack["hits"][0]
        handle = hits["targets"][first["target"]]
        assert hit == dict(first, id=handle["path"][-1])
        assert handle["stamp"] and handle["owner"]


def nearest(targets, *points, **kw):
    return dict(op="nearest_surfaces", targets=targets, points=list(points), **kw)


def check(doc, *steps):
    before = doc.revision, doc.history.state
    reply = apply(doc, list(steps), action="query", access=False)
    assert reply["ok"] and not reply["events"], reply.get("error")
    assert (doc.revision, doc.history.state) == before
    return as_json(reply["results"])


def invocation(query):
    return {"action": "query", "arguments": {k: v for k, v in query.items() if k != "op"}}


def test_projection_sees_the_atrium_and_returns_topology_handles_across_fm(document, tmp_path):
    cli, _, wasm = modules()
    steps = STEPS[:-1]
    down = STEPS[-1]["rays"]
    points = [[3000, 2000, 3125], [3000, 2000, 50], [1000, 2000, 3500]]
    made = apply(document, steps)
    slab, ground = made["events"][0]["changes"]["created"]
    targets = [{"id": ground}, {"id": slab}]
    queries = [trace(targets, *down, with_handles=True), nearest(targets, *points, with_handles=True),
               scoped(targets, *down)]
    rays, near, picked, references = check(document, *queries, meshes(*targets))
    assert_first(picked, rays)
    plain, = check(document, cast(*down, targets=targets))
    assert "targets" not in plain
    assert plain["items"] == [None if h is None else {k: v for k, v in h.items() if k != "target"}
                             for h in picked["items"]]
    assert rays["targets"] == near["targets"] == [t["handle"] for t in references["instances"]]
    assert [s["total"] for s in rays["items"]] == [3, 1, 0, 2]
    assert [hit["target"] for hit in rays["items"][0]["hits"]] == [1, 1, 0]
    assert [hit["face"] for hit in rays["items"][0]["hits"]] == [1, 0, 0]
    assert [hit["front"] for hit in rays["items"][0]["hits"]] == [True, False, True]
    assert [s["ties"] for s in near["items"]] == [4, 1, 1]
    assert [s["hit"]["distance_m"] for s in near["items"]] == [1., .05, .25]
    assert all("front" not in s["hit"] for s in near["items"])
    path = tmp_path / "中庭楼板.fm"
    igz.save_scene(document.scene, path)
    content = path.read_bytes()
    command = [cli, "run", "--open", path]
    native = execute_cli(command, recipe("query", queries))
    assert native["results"] == [rays, near, picked]
    for op, query, expected in zip(["trace", "nearest", "rays"], queries, [rays, near, picked], strict=True):
        reply = execute_cli([*command, "--plugin", wasm, "--command", "formo.inspect." + op], invocation(query))
        assert reply["results"] == [expected] and not reply["events"]
    reopened = Document(path)
    try:
        assert check(reopened, *queries) == [rays, near, picked]
    finally:
        reopened.close()
    assert path.read_bytes() == content


@pytest.mark.parametrize("bound", [False, True])
def test_first_hit_is_a_checked_edit_reference_and_a_split_has_two_successors(request, bound):
    flags, env = bound_flags(request, bound)
    with connect(*flags, env=env) as call:
        start = call(body=recipe("query"))["revision"]
        panel = {"op": "rectangle", "size": [1000, 1000]}
        made = call(body=recipe("apply", [panel], start))
        uid, = made["events"][0]["changes"]["created"]
        target = {"id": uid}
        base = made["revision"]
        pick = scoped([target], ray(200, 700), ray(800, 200))
        before, = call(body=recipe("query", [pick], base))["results"]
        hit = before["items"][0]
        handle = before["targets"][hit["target"]]
        assert hit["face"] == before["items"][1]["face"] == 0
        old = {"op": "adjacency", "target": target, "expected": handle,
               "elements": [{"kind": "face", "index": hit["face"]}]}
        split = change(target, dict(DIAGONAL, face=hit["face"]), handle)
        lineage = resolve(target, handle, ("face", hit["face"]))

        failed = call(body=recipe("apply", [split, pick, old], base))
        assert failed["error"]["code"] == "stale" and failed["error"]["step"] == 2
        assert failed["revision"] == base and not failed["events"] and not failed["results"]
        original = call(body=recipe("query", [pick, old], base))["results"]
        assert original[0] == before and original[1]["handle"] == handle
        steps = [split, pick, lineage]
        preview = call(body=recipe("preview", steps, base))
        assert preview["ok"] and not preview["events"]
        changed = call(body=recipe("apply", steps, base))
        assert changed["results"] == preview["results"] and len(changed["events"]) == 1
        edited, after, resolved = changed["results"]
        assert edited["handle"] == after["targets"][0] == resolved["handle"] != handle
        assert {item["face"] for item in after["items"]} == {0, 1}
        assert matches(resolved) == [("ambiguous", [0, 1])]
        undo = call(body=recipe("undo", base=changed["revision"]))
        assert call(body=recipe("query", [pick, old], undo["revision"]))["results"] == original
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert call(body=recipe("query", [pick, lineage], redo["revision"]))["results"] == [after, resolved]


@pytest.mark.parametrize("bound", [False, True])
def test_mirrored_definition_replay_and_stale_request_are_identical_for_plugin_and_host(request, bound):
    cli, _, wasm = modules()
    flags, env = bound_flags(request, bound)
    with connect(*flags, "--plugin", wasm, env=env) as call:
        start = call(body=recipe("query"))["revision"]
        made = call(body=recipe("apply", [BOX, {"op": "make_component", "target": P},
            {"op": "instance", "target": P, "as": "peer", "origin": [0, 0, 0]}], start))
        a, b = made["events"][0]["changes"]["created"]
        selected = {"filter": {"layer": "Layer 0"}, "expected": 2}
        probes = [trace(selected, ray(500, 500), ray(-500, 500), with_handles=True),
                  nearest(selected, [500, 500, 2000], [-500, 500, 1000], with_handles=True),
                  scoped(selected, ray(500, 500), ray(-500, 500))]

        def inspect(rev):
            result = []
            for name, step in zip(("trace", "nearest", "rays"), probes, strict=True):
                direct = call(body=recipe("query", [step], rev))
                command = "formo.inspect." + name
                assert direct["ok"] and not direct["events"], direct.get("error")
                args = dict(invocation(step), base=rev)
                assert call(command, args) == direct
                assert call(command, dict(args, action="apply"))["error"]["code"] == "permission"
                assert call(command, dict(args, base=start))["error"]["code"] == "conflict"
                result.append(direct["results"][0])
            assert_first(result[2], result[0])
            return result

        first = inspect(made["revision"])
        assert [h["total"] for h in first[0]["items"]] == [4, 0]
        assert first[1]["items"][0]["ties"] == 2
        flip = {"op": "mirror", "target": {"id": b}, "axis": "x"}
        failed = call(body=recipe("apply", [flip, *probes, {"op": "get", "target": {"id": "missing"}}],
                                  made["revision"]))
        assert not failed["ok"] and not failed["results"] and not failed["events"]
        assert inspect(made["revision"]) == first
        changed = call(body=recipe("apply", [flip, *probes], made["revision"]))
        assert len(changed["events"]) == 1
        second = inspect(changed["revision"])
        assert changed["results"][1:] == second and second[0]["targets"] == first[0]["targets"]
        assert [item["total"] for item in second[0]["items"]] == [2, 2]
        assert [t["path"] for t in second[0]["targets"]] == [[a], [b]]
        assert second[0]["targets"][0]["owner"] == second[0]["targets"][1]["owner"]
        assert all(row["hits"][0]["normal"] == [0, 0, 1] for row in second[0]["items"])
        undo = call(body=recipe("undo", base=changed["revision"]))
        assert inspect(undo["revision"]) == first
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert inspect(redo["revision"]) == second


def test_nested_snap_reuses_readable_original_graph_handles(tower):
    cli, _, inspector = modules()
    edges = check(tower, *[{"op": "list_edges", "target": t, "limit": 1} for t in PAIR])
    probes = [[v * 1000 for v in e["items"][0]["start"]] for e in edges]
    step = snap(*probes, [1e6, 1e6, 0], targets=PAIR, tolerance=1e-6, with_handles=True)
    result, refs = check(tower, step, meshes(*PAIR))
    assert result["targets"] == [i["handle"] for i in refs["instances"]]
    assert len(refs["definitions"]) == 1
    assert result["items"][-1] is None
    for i, (hit, t) in enumerate(zip(result["items"][:-1], PAIR, strict=True)):
        assert hit["target"] == i and hit["id"] == t["path"][-1]
        assert result["targets"][i]["path"] == [t["root_id"], *t["path"]]
        assert hit["vertex"] == edges[i]["items"][0]["vertices"][0]
        element = {"kind": "vertex", "index": hit["vertex"]}
        adj, = check(tower, {"op": "adjacency", "target": t, "expected": result["targets"][i],
                             "elements": [element]})
        assert adj["handle"] == result["targets"][i]
    run = [cli, "run", "--open", FILE]
    assert execute_cli(run, recipe("query", [step]))["results"] == [result]
    arguments = invocation(step)
    assert execute_cli([*run, "--plugin", inspector, "--command", "formo.inspect.snap"],
                       arguments)["results"] == [result]


@pytest.mark.parametrize("bound", [False, True])
def test_snap_filter_and_mirrored_shared_edge_through_mcp(request, bound):
    _, _, inspector = modules()
    flags, env = bound_flags(request, bound)
    with connect(*flags, "--plugin", inspector, env=env) as call:
        base = call(body=recipe("query"))["revision"]
        made = call(body=recipe("apply", [BOX, {"op": "make_component", "target": P},
                    {"op": "instance", "target": P, "origin": [6000, 0, 0], "as": "peer"},
                    {"op": "mirror", "target": {"ref": "peer"}, "axis": "x"}], base))
        a, b = made["events"][0]["changes"]["created"]
        scope = {"filter": {"layer": "Layer 0"}, "expected": 2}
        step = snap([0, 0, 0], [5000, 0, 0], targets=scope, with_handles=True)
        rev = made["revision"]
        direct = call(body=recipe("query", [step], rev))
        plugin = call("formo.inspect.snap", dict(invocation(step), base=rev))
        assert direct["ok"] and plugin["ok"] and not plugin["events"]
        assert direct["results"] == plugin["results"] and plugin["revision"] == rev
        row, = direct["results"]
        h0, h1 = row["targets"]
        assert h0["owner"] == h1["owner"] and h0["stamp"] == h1["stamp"]
        assert {h0["path"][0], h1["path"][0]} == {a, b}
        for hit, uid in zip(row["items"], (a, b), strict=True):
            assert hit["id"] == uid and row["targets"][hit["target"]]["path"] == [uid]
        assert row["items"][1]["feature"] == "midpoint"
        assert call("formo.inspect.snap", dict(invocation(step), base=base))["error"]["code"] == "conflict"


def test_nested_placements_preserve_full_paths_and_reject_duplicate_uids(tower):
    cli, _, inspector = modules()
    rays = [ray(11000, 15000, 15000), ray(10000, 14000, 15000)]
    points = [[11000, 15000, 6800], [8000, 13000, 8000]]
    queries = [trace(PAIR, *rays, with_handles=True), nearest(PAIR, *points, with_handles=True),
               scoped(PAIR, *rays), meshes(*PAIR)]
    before = check(tower, *queries)
    assert_first(before[2], before[0])
    assert before[0]["targets"] == before[1]["targets"] == [item["handle"] for item in before[3]["instances"]]
    assert [t["path"] for t in before[0]["targets"]] == [[addr["root_id"], *addr["path"]] for addr in PAIR]
    assert execute_cli([cli, "run", "--open", FILE], recipe("query", queries))["results"] == before
    for step, tool, expected in zip(queries[:3], ["trace", "nearest", "rays"], before[:3], strict=True):
        reply = execute_cli([cli, "run", "--open", FILE, "--plugin", inspector,
                             "--command", "formo.inspect." + tool], invocation(step))
        assert reply["results"] == [expected]

    root, = tower.scene.groups
    first = root.children[0].children[0]
    last = root.children[-1].children[-1]
    last.uid = first.uid
    pair = [PAIR[0], {"root_id": root.uid, "path": [root.children[-1].uid, last.uid]}]
    # Corrupting a document UID cannot create a supported second placement.
    for s in queries:
        ambiguous = apply(tower, [dict(s, targets=pair)], action="query")
        assert ambiguous["error"]["code"] == "definition_conflict"
        assert not ambiguous["results"] and not ambiguous["events"]
        failed = apply(tower, [dict(s, targets=pair[:1]*2)], action="query")
        assert failed["error"]["code"] == "duplicate_target"
    old = apply(tower, [cast(*rays, targets=pair)], action="query")
    assert old["error"]["code"] == "definition_conflict"


def test_wire_orphan_edges_and_nonmanifold_radial_faces(document):
    spec = {"op": "build_mesh", "as": "p",
            "mesh": {"points": [[0, 0, 0], [2000, 0, 0], [0, 1000, 0], [0, -1000, 0], [0, 0, 1000],
                                [5000, 0, 0], [5500, 0, 0]],
                     "edges": [[0, 1], [1, 2], [2, 0], [0, 3], [3, 1], [1, 4], [4, 0], [5, 6]],
                     "faces": [[[0, 1, 2]], [[1, 0, 3]], [[0, 1, 4]]]}}
    queries = [trace([P], ray(1000, 0), ray(5200, 0), with_handles=True),
               nearest([P], [1000, 0, 0], [5200, 0, 0], max_distance=0, with_handles=True),
               scoped([P], ray(1000, 0), ray(5200, 0))]
    made = apply(document, [spec, *queries])
    assert made["ok"], made.get("error")
    _, seen, near, picked = as_json(made["results"])
    assert_first(picked, seen)
    assert [s["total"] for s in seen["items"]] == [2, 0]
    assert near["items"][0]["ties"] == 3 and near["items"][1] is None
    uid, = made["events"][0]["changes"]["created"]
    assert check(document, *(dict(step, targets=[{"id": uid}]) for step in queries)) == [seen, near, picked]
    line = {"op": "linework", "points": [[0, 0, 0], [5000, 0, 0]], "as": "p"}
    free = apply(document, [line, *queries])
    assert free["ok"] and free["results"][-1]["items"] == [None, None]
    assert free["results"][-2]["items"] == [None, None]
    assert_first(free["results"][-1], free["results"][1])
    assert all(item == {"total": 0, "hits": []} for item in free["results"][1]["items"])


def test_original_diagonals_and_tiny_geometry_survive_in_both_directions(document):
    tiny = {"op": "rectangle", "size": [.5, .5], "as": "p", "origin": [1000, 1000, 0]}
    down = ray(1000.25, 1000.25, 1000)
    row = apply(document, [tiny, trace([P], down, dict(down, direction=[0, 0, -1e-300]),
                                        dict(down, direction=[0, 0, -1e302]), dict(down, max_distance=999.999)),
                           nearest([P], [1000.25, 1000.25, 10], [1000.25, 1000.25, 0], [1001, 1001, 0])])
    assert row["ok"], row.get("error")
    _, traced, near = as_json(row["results"])
    assert [s["total"] for s in traced["items"]] == [1, 1, 1, 0]
    assert traced["items"][:3] == [traced["items"][0]] * 3
    assert [i["ties"] for i in near["items"]] == [1, 1, 1]
    assert near["items"][0]["hit"]["distance_m"] == pytest.approx(.01)
    assert near["items"][1]["hit"]["distance_m"] == 0
    assert near["items"][2]["hit"]["distance_m"] == pytest.approx(math.sqrt(2) * .0005)


@pytest.mark.parametrize(("step", "code", "item"), [
    (trace([P], ray(1, 2), limit=0), "limit", None),
    (trace([P], ray(1, 2), limit=65), "limit", None),
    (trace([P], *[ray(1, 2)]*17, limit=64), "limit", None),
    (trace([P], ray(1, 2), ray(1, 2, d=(0, 0, 0))), "ray", 1),
    (trace([P], ray(1, 2, max_distance=-1)), "ray", 0),
    (trace([P, P], ray(1, 2)), "duplicate_target", 1),
    (nearest([P], [1, 2, 3], max_distance=-1), "range", None),
    (nearest([P], [1, 2, 3], [1.01e12, 0, 0]), "range", 1),
    (nearest([P]), "limit", None),
    (nearest([P], *[[1, 2, 3]]*257), "limit", None),
    (nearest([P, P], [1, 2, 3]), "duplicate_target", 1),
    (nearest({"filter": {}, "expected": 2}, [1, 2, 3]), "invalid_filter", None),
    (nearest({"filter": {"layer": "Layer 0"}, "expected": 2}, [1, 2, 3]), "count_mismatch", None),
])
def test_invalid_probes_publish_neither_objects_nor_notifications(document, step, code, item):
    state = document.revision, document.history.state
    reply = apply(document, [BOX, {"op": "define_layer", "name": "probe"}, step])
    error = reply["error"]
    assert (error["step"], error["code"], error.get("item")) == (2, code, item)
    assert not reply["events"] and not reply["results"]
    assert state == (document.revision, document.history.state)
    assert not document.scene.groups and document.scene.layer("probe") is None


def test_queries_share_work_limits_without_charging_dry_runs(document):
    states = document.revision, document.history.state
    selection = [P]
    single = nearest(selection, [0, 1, 2])
    rays = [ray(500, 500)]*128
    for a, b in [(cast(*rays), trace(selection, *rays)),
                 (trace(selection, *rays, limit=8), single)]:
        result = apply(document, [BOX, a, b, single], action="preview")
        assert result["error"]["code"] == "limit"
        assert not result["events"] and not result["results"]
    ok = apply(document, [BOX, trace(selection, *rays), nearest(selection, *([[2000, 0, 500]]*128))],
               action="preview", access=False)
    assert ok["ok"] and len(ok["results"][-1]["items"]) == 128
    assert states == (document.revision, document.history.state)


def test_precision_failure_does_not_create_an_unqueryable_object(document):
    # At 123,456,789 m an f32 placement can no longer represent the box width.
    before = (document.revision, document.history.state)
    failed = apply(document, [dict(BOX, origin=[123456789000, 0, 0]), nearest([P], [0, 0, 0])])
    assert failed["error"]["code"] == "precision" and failed["error"]["step"] == 0
    assert not failed["events"] and not failed["results"] and not document.scene.groups
    assert (document.revision, document.history.state) == before


@pytest.mark.parametrize("offset", [0, 4_000_000_000])
def test_random_nearest_points_agree_with_independent_box_projection(document, offset):
    rng = random.Random(1712)
    probes = [[rng.randint(-3000, 4000) for _ in range(3)] for _ in range(256)]
    world = [[x + offset, y, z] for x, y, z in probes]
    made = apply(document, [dict(BOX, origin=[offset, 0, 0]), nearest([P], *world)])
    assert made["ok"], made.get("error")
    results = made["results"][-1]["items"]
    bounds = [2000, 1000, 1000]
    for point, selection in zip(probes, results, strict=True):
        hit = selection["hit"]
        clamped = [min(b, max(0, x)) for x, b in zip(point, bounds, strict=True)]
        if clamped != point:
            expected = math.dist(point, clamped)
            actual = [hit["point"][0]*1000-offset, *[v*1000 for v in hit["point"][1:]]]
            assert actual == pytest.approx(clamped, abs=4e-5)
        else:
            expected = min(min(x, b-x) for x, b in zip(point, bounds, strict=True))
        assert hit["distance_m"] == pytest.approx(expected / 1000, abs=3e-8)


def test_bvh_and_linear_paths_agree_at_cap_seams_after_mirroring(document):
    shape = dict(CYLINDER, **{"as": "p"})
    spec = [shape, {"op": "mirror", "target": P, "axis": "x"}]
    points = [[1000, 0, 2500], [800, 0, 2500], [0, 0, 3000], [-600, -400, 900], [200, 200, -1]]
    rays = [ray(*p) for p in points] + [ray(5000, 0, 1250, d=(-1, 0, 0))]
    # A fresh request uses the direct loop below 32 probes. A shared index
    # accelerates the larger batch and is reused across both operations.
    made = apply(document, spec)
    uid, = made["events"][0]["changes"]["created"]
    targets = [{"id": uid}]
    small = check(document, nearest(targets, *points), trace(targets, *rays, with_handles=True),
                  scoped(targets, *rays))
    large = check(document, nearest(targets, *(points*16)), trace(targets, *(rays*16), with_handles=True))
    large += check(document, scoped(targets, *(rays*16)))
    assert_first(small[-1], small[1])
    assert_first(large[-1], large[1])
    for a, b in zip(small, large, strict=True):
        assert a["items"]*16 == b["items"]
    assert small[0]["items"][0]["hit"]["distance_m"] == pytest.approx(.2)
    assert small[0]["items"][2]["hit"]["distance_m"] == pytest.approx(.5)
    assert small[1]["items"][2]["total"] == 2


def test_live_scoped_queries_sample_one_graph_per_request(document, monkeypatch):
    from scripts import workbench_model_api as model

    apply(document, [BOX])
    group, = document.scene.groups
    assert len(group.mesh.faces) == 6  # materialize during setup
    targets = [{"id": group.uid}]
    first = scoped(targets, ray(100, 100))
    stack = trace(targets, ray(100, 100), with_handles=True)
    closest = nearest(targets, [100, 100, 3000], with_handles=True)
    calls = []

    def observe(owner, key):
        method = getattr(owner, key)

        def counted(*args, **kwargs):
            calls.append(key)
            return method(*args, **kwargs)

        monkeypatch.setattr(owner, key, counted)

    for owner, key in [(model._LiveScene, "surface"), (model, "_face_indices"), (model, "_local_points")]:
        observe(owner, key)

    for steps in [(first,), (stack, first, closest), (closest, stack, first)]:
        calls.clear()
        reports = check(document, *steps)
        assert all(row["targets"] == reports[0]["targets"] for row in reports)
        assert reports[steps.index(first)]["items"][0]["distance_m"] == 2
        assert sorted(calls) == ["_face_indices", "_local_points", "surface"]


def test_reused_scoped_hits_still_pay_for_each_checked_definition(document):
    apply(document, [CYLINDER])
    group, = document.scene.groups
    read = scoped([{"id": group.uid}], ray(10, 30))
    before = document.revision, document.history.state
    assert len(check(document, *[read] * 12)) == 12
    failed = apply(document, [read] * 13, action="query", access=False)
    assert failed["error"]["code"] == "limit" and not failed["events"]
    assert "mesh definitions" in failed["error"]["message"]
    assert (document.revision, document.history.state) == before
    assert check(document, read)[0]["items"][0]["distance_m"] == pytest.approx(.5)


def test_live_projections_recheck_unchanged_revision_after_in_place_edits(document):
    from core import lazy_mesh

    made = apply(document, [CYLINDER])
    uid, = made["events"][0]["changes"]["created"]
    target = [{"id": uid}]
    probes = [nearest(target, *([[50, 20, 4000]]*40), with_handles=True),
              trace(target, ray(50, 20, 4000), with_handles=True)]
    original = check(document, *probes)
    assert original[0]["items"][0]["hit"]["distance_m"] == pytest.approx(1.5)
    group, = document.scene.groups
    plan = lazy_mesh.plan_of(group.mesh)
    assert plan is not None
    # The host's deferred buffers can change without a new Recipe revision.
    # Reuse must check positions, ring layout, indices and the analytic source.
    rev = document.revision
    old = plan.pos.copy()
    plan.pos[plan.pos[:, 2] > 0, 2] = 3.5
    shifted = check(document, *probes)
    assert shifted[0]["items"][0]["hit"]["distance_m"] == pytest.approx(.5)
    assert shifted[1]["items"][0]["hits"][0]["distance_m"] == pytest.approx(.5)
    assert shifted[1]["items"][0]["hits"][1]["distance_m"] == pytest.approx(4.)
    plan.pos[:] = old
    assert check(document, *probes) == original
    for array, bad in [(plan.corners, plan.corners[1]), (plan.ring_sizes, 0), (plan.ring_counts, -1)]:
        backup = array[0]
        array[0] = bad
        refused = apply(document, probes, action="query")
        assert refused["error"]["code"] == "geometry"
        assert not refused["events"] and not refused["results"]
        array[0] = backup
        assert check(document, *probes) == original
    export = {"op": "export_step", "target": target[0], "representation": "analytic_cylinder"}
    assert check(document, export)
    group.ext["formo.cylinder.v1"]["radius"] += .01
    assert apply(document, [export], action="query")["error"]["code"] == "surface_source"
    assert document.revision == rev and lazy_mesh.plan_of(group.mesh) is plan


@pytest.mark.parametrize("bound", [False, True])
def test_dense_history_is_local_to_one_definition_and_its_current_placements(request, bound):
    flags, env = bound_flags(request, bound)
    with connect(*flags, env=env) as call:
        head = call(body=recipe("query"))["revision"]

        def edit(*steps, action="apply"):
            nonlocal head
            reply = call(body=recipe(action, list(steps), head))
            assert reply["ok"] and len(reply["events"]) == 1, reply.get("error")
            head = reply["revision"]
            return reply

        made = edit(dict(CYLINDER, **{"as": "p"}), {"op": "make_component", "target": P},
                    {"op": "instance", "target": P, "origin": [2500, 0, 0]},
                    dict(CYLINDER, origin=[5000, 0, 0]))
        ids = made["events"][0]["changes"]["created"]
        targets = [{"id": i} for i in ids]
        points = [[x+30, 70, 5000] for x in [0, 2500, 5000]]
        probes = [nearest(targets, *(points*16)), trace(targets, *(ray(*p) for p in points))]

        def verify(heights):
            reply = call(body=recipe("query", probes, head))
            assert reply["ok"] and reply["revision"] == head and not reply["events"]
            close, line = reply["results"]
            assert close["targets"] == line["targets"]
            for i, z in enumerate(heights):
                hit = close["items"][i]["hit"]
                # The neighboring cylinder can get closer than the face
                # directly below a probe after raising one definition.
                choices = [(math.hypot(max(0., math.hypot(points[i][0]/1000-j*2.5, .07)-.8), 5.-h), j)
                           for j, h in enumerate(heights)]
                distance, expected = min(choices)
                assert hit["target"] == expected
                # Sagitta of the 768-sided inscribed section is below 7 µm.
                assert hit["distance_m"] == pytest.approx(distance, abs=7e-6)
                first = line["items"][i]["hits"][0]
                assert first["target"] == i and first["distance_m"] == pytest.approx(5.-z)
            return reply["results"]

        before = verify([2.5]*3)
        change = {"op": "set_component_height", "target": targets[1], "height": 3200, "expected": 2}
        move = {"op": "translate", "target": targets[1], "delta": [0, 0, 100]}
        bad = call(body=recipe("apply", [change, *probes, {"op": "get", "target": {"id": "missing"}}], head))
        assert not bad["ok"] and not bad["events"] and not bad["results"]
        assert verify([2.5]*3) == before
        committed = edit(change, move, *probes)
        after = verify([3.2, 3.3, 2.5])
        assert after == committed["results"][2:]
        assert after[0]["items"][2]["ties"] == 2
        assert after[0]["items"][2]["hit"]["face"] == 1
        edit(action="undo")
        assert verify([2.5]*3) == before
        edit(action="redo")
        assert verify([3.2, 3.3, 2.5]) == after
        detached = edit({"op": "make_unique", "target": targets[1]},
                        dict(change, height=3900, expected=1), *probes)
        separated = verify([3.2, 4., 2.5])
        assert separated == detached["results"][2:]
        assert len({entry["owner"] for entry in separated[0]["targets"]}) == 3
        edit(action="undo")
        assert verify([3.2, 3.3, 2.5]) == after


def test_example_counts_the_faces_under_an_atrium_without_creating_geometry(document):
    steps = json.loads((EXAMPLES / "surface-probes.json").read_bytes())["steps"]
    preview = apply(document, steps, action="preview", access=False)
    assert preview["ok"] and not preview["events"] and not document.scene.groups
    trace_row, closest = as_json(preview["results"][-2:])
    assert trace_row["targets"] == closest["targets"]
    assert [item["total"] for item in trace_row["items"]] == [3, 1]
    assert [len(item["hits"]) for item in trace_row["items"]] == [2, 1]
    middle, slab, far = closest["items"]
    assert middle["ties"] == 4 and middle["hit"]["distance_m"] == 1.
    assert slab["ties"] == 1 and slab["hit"]["distance_m"] == .25
    assert far is None
