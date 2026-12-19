# SPDX-License-Identifier: GPL-3.0-or-later
"""Solid classification and compact plane measures on the original geometry."""
import json
import math
import random

import pytest

from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_build_mesh import NONMANIFOLD, WIRE
from tests.test_formo_model_edges import CYLINDER
from tests.test_formo_model_linework import EXAMPLES, as_json
from tests.test_formo_model_members import FILE, PAIR, tower  # noqa: F401
from tests.test_formo_model_rays import BOX, P
from tests.test_formo_model_sections import EXAMPLE as SECTIONS, LEVEL, section
from tests.test_formo_model_spatial import check, invocation, nearest
from tests.test_formo_model_topology import meshes
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import bound_flags
from tests.test_formo_wasm_plugins import modules
from tests.test_formo_workbench import request_workbench  # noqa: F401


EXAMPLE = json.loads((EXAMPLES / "containment.json").read_bytes())


def classify(targets, *points, **kw):
    return dict(op="classify_points", targets=targets, points=list(points), **kw)


def relations(result, target=0):
    return [row["relations"][target] for row in result["items"]]


def states(result, target=0):
    return [r["state"] for r in relations(result, target)]


def verify_measures(full, small):
    assert small["kind"] == "plane_measures" and full["kind"] == "plane_sections"
    assert full["targets"] == small["targets"] and full["tolerance_m"] == small["tolerance_m"]
    for a, b in zip(full["items"], small["items"], strict=True):
        assert a["plane"] == b["plane"]
        for graph, measures in zip(a["cuts"], b["cuts"], strict=True):
            for key in ("points", "segments", "ambiguous_faces", "coplanar_faces"):
                assert measures[key] == len(graph[key])
            assert ("contours" in graph) == ("contours" in measures)
            for loop, summary in zip(graph.get("contours", []), measures.get("contours", []), strict=True):
                assert summary == dict(loop, segments=len(loop["segments"]))


def compare_cli(path, queries, expected):
    cli, _, wasm = modules()
    command = [cli, "run", "--open", path]
    assert execute_cli(command, recipe("query", queries))["results"] == expected
    for step, result in zip(queries, expected, strict=True):
        name = {"classify_points": "classify", "intersect_planes": "sections"}[step["op"]]
        reply = execute_cli([*command, "--plugin", wasm, "--command", "formo.inspect." + name], invocation(step))
        assert not reply["events"] and reply["results"] == [result]


def test_atrium_classification_survives_fm_and_matches_all_entry_schemas(document, tmp_path):
    cli, _, _ = modules()
    steps = EXAMPLE["steps"]
    dry = apply(document, steps, action="preview", access=False)
    assert dry["ok"] and not document.scene.groups and not dry["events"]
    assert as_json(dry["results"]) == execute_cli([cli, "run"], EXAMPLE)["results"]
    created = apply(document, steps)
    assert created["ok"] and len(created["events"]) == 1 and len(document.history.undo_stack) == 1
    targets = [{"id": i} for i in created["events"][0]["changes"]["created"]]
    queries = [dict(steps[3], targets=targets), dict(steps[4], targets=targets[:1])]
    data = check(document, *queries)
    assert data == as_json(created["results"][3:])
    hits, measurements = data
    assert states(hits) == ["inside", "outside", "boundary", "boundary"]
    assert all(item == {"state": "indeterminate", "reason": "open_shell"} for item in relations(hits, 1))
    mesh, surface = check(document, meshes(*targets), nearest(targets[:1], *steps[3]["points"]))
    assert [i["handle"] for i in mesh["instances"]] == hits["targets"]
    assert measurements["targets"] == hits["targets"][:1]
    assert [r["nearest"] for r in relations(hits)[2:]] == surface["items"][2:]
    path = tmp_path / "带洞平台.fm"
    igz.save_scene(document.scene, path)
    original = path.read_bytes()
    compare_cli(path, queries, data)
    reopened = Document(path)
    try:
        assert check(reopened, *queries) == data
    finally:
        reopened.close()
    assert path.read_bytes() == original


def test_compact_output_matches_each_contour_and_all_degeneracies(document):
    steps = SECTIONS["steps"][:3]
    query = steps[-1]
    steps.append(dict(query, output="measures"))
    result = apply(document, steps, action="preview")
    assert result["ok"]
    verify_measures(*as_json(result["results"][-2:]))
    planes = [LEVEL, dict(LEVEL, origin=[0, 0, -1000])]
    repeated = section([P], *planes)
    fast = dict(repeated, output="measures")
    for spec in [dict(CYLINDER, **{"as": "p"}), {"op": "build_mesh", "as": "p", "mesh": NONMANIFOLD}]:
        result = apply(document, [spec, repeated, fast], action="preview")
        assert result["ok"]
        verify_measures(*as_json(result["results"][-2:]))
    failed = apply(document, [dict(CYLINDER, **{"as": "p"}), fast, fast, fast])
    assert failed["error"]["code"] == "limit" and not failed["events"] and not document.scene.groups


@pytest.mark.parametrize("bound", [False, True])
def test_per_instance_results_grants_and_staged_changes(request, bound):
    _, _, inspector = modules()
    flags, env = bound_flags(request, bound)
    with connect(*flags, "--plugin", inspector, env=env) as call:
        start = call(body=recipe("query"))["revision"]
        created = call(body=recipe("apply", [BOX, {"op": "make_component", "target": P},
                              {"op": "instance", "target": P, "origin": [2000, 0, 0]}], start))
        a, b = created["events"][0]["changes"]["created"]
        selected = {"filter": {"layer": "Layer 0"}, "expected": 2}
        probes = [[1000, 500, 500], [2000, 500, 500], [3000, 500, 500]]
        scan = classify(selected, *probes, with_handles=True)
        measure = section(selected, LEVEL, output="measures")
        read = [scan, measure]

        def inspect(rev):
            expected = call(body=recipe("query", read, rev))
            assert expected["ok"] and not expected["events"]
            for name, query, row in zip(("classify", "sections"), read, expected["results"], strict=True):
                key = "formo.inspect." + name
                args = dict(invocation(query), base=rev)
                assert call(key, args) == dict(expected, results=[row])
                assert call(key, dict(args, base=start))["error"]["code"] == "conflict"
                assert call(key, dict(args, action="apply"))["error"]["code"] == "permission"
            result, metrics = expected["results"]
            assert result["targets"] == metrics["targets"]
            x, y = result["targets"]
            assert x["path"] == [a] and y["path"] == [b] and x["owner"] == y["owner"]
            return expected["results"]

        first = inspect(created["revision"])
        assert states(first[0], 0) == ["inside", "boundary", "outside"]
        assert states(first[0], 1) == ["outside", "boundary", "inside"]
        for i in range(2):
            hit = relations(first[0], i)[1]["nearest"]["hit"]
            assert hit["target"] == i and hit["normal"] == [1 - 2*i, 0, 0]
        mirror = {"op": "mirror", "axis": "x", "target": {"id": b}}
        failed = call(body=recipe("apply", [mirror, *read, dict(scan, tolerance=-1)], created["revision"]))
        assert failed["error"]["code"] == "tolerance" and not failed["events"] and not failed["results"]
        assert inspect(created["revision"]) == first
        done = call(body=recipe("apply", [mirror, *read], created["revision"]))
        assert done["ok"] and len(done["events"]) == 1
        after = inspect(done["revision"])
        assert done["results"][1:] == after
        assert states(after[0], 0) == states(after[0], 1) == ["inside", "boundary", "outside"]
        undo = call(body=recipe("undo", base=done["revision"]))
        assert inspect(undo["revision"]) == first
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert inspect(redo["revision"]) == after


def test_nested_members_use_world_frames_and_full_paths(tower):
    raw = check(tower, meshes(*PAIR))[0]
    points = []
    for placed in raw["instances"]:
        graph = raw["definitions"][placed["definition"]]
        origin = placed["object"]["translation"]
        center = [(min(axis)+max(axis))/2 for axis in zip(*graph["points"])]
        points.append([1000 * (origin[i] + sum(a*b for a, b in zip(row, center)))
                       for i, row in enumerate(placed["axes"])])
    queries = [classify(PAIR, *points, with_handles=True)]
    result, = check(tower, *queries)
    assert [x["handle"] for x in raw["instances"]] == result["targets"]
    assert states(result) == ["inside", "outside"]
    assert states(result, 1) == ["outside", "inside"]
    compare_cli(FILE, queries, [result])


@pytest.mark.parametrize("mesh,reason", [
    (NONMANIFOLD, "loose_edges"),
    (WIRE, "loose_edges"),
    ({"points": NONMANIFOLD["points"][:5], "faces": NONMANIFOLD["faces"]}, "non_manifold"),
    ({"points": [[0, 0, 0], [1000, 0, 0], [0, 1000, 0]], "faces": [[[0, 1, 2]]]}, "open_shell"),
])
def test_non_solids_have_explicit_indeterminate_results(document, mesh, reason):
    spec = {"op": "build_mesh", "mesh": mesh, "as": "other"}
    query = classify([{"ref": "other"}, P], [0, 0, 0], [10, 10, 10], [100000, 0, 0])
    result = apply(document, [BOX, spec, query])
    assert result["ok"], result.get("error")
    row = result["results"][2]
    assert all(r == {"state": "indeterminate", "reason": reason} for r in relations(row))
    assert states(row, 1) == ["boundary", "inside", "outside"]
    assert all("stamp" not in t for t in row["targets"])


def test_shared_definition_change_and_fork_do_not_reuse_a_stale_surface(document):
    setup = [dict(CYLINDER, **{"as": "p"}), {"op": "make_component", "target": P},
             {"op": "instance", "target": P, "origin": [0, 0, 0]}]
    made = apply(document, setup)
    targets = [{"id": uid} for uid in made["events"][0]["changes"]["created"]]
    query = classify(targets, [0, 0, 2500], [0, 0, 3500], [0, 0, 5000], with_handles=True)
    initial, = check(document, query)
    assert states(initial) == states(initial, 1) == ["boundary", "outside", "outside"]
    resize = {"op": "set_component_height", "target": targets[0], "expected": 2, "height": 5000}
    bad = apply(document, [resize, query, {"op": "get", "target": {"id": "missing"}}])
    assert not bad["ok"] and not bad["results"] and not bad["events"]
    assert check(document, query) == [initial]
    updated = apply(document, [resize, query])
    changed, = check(document, query)
    assert changed == as_json(updated["results"][1])
    assert states(changed) == states(changed, 1) == ["inside", "inside", "boundary"]
    own = {"op": "make_unique", "target": targets[1]}
    local = dict(resize, target=targets[1], height=2500, expected=1)
    fork = apply(document, [own, local, query])
    assert fork["ok"] and len(fork["events"]) == 1, fork.get("error")
    independent, = check(document, query)
    assert independent == as_json(fork["results"][2])
    assert states(independent) == states(changed)
    assert states(independent, 1) == states(initial)
    assert independent["targets"][0]["owner"] != independent["targets"][1]["owner"]
    for action, expected in [("undo", changed), ("undo", initial), ("redo", changed), ("redo", independent)]:
        assert apply(document, [], action=action)["ok"]
        assert check(document, query) == [expected]


@pytest.mark.parametrize("offset", [0, 4_000_000_000])
def test_random_concave_prism_positions_with_large_translation(document, offset):
    rng = random.Random(800401)
    polygon = {"op": "polygon", "as": "p", "origin": [offset, offset, offset],
               "vertices": [[0, 0], [6000, 0], [6000, 2000], [2000, 2000], [2000, 6000], [0, 6000]]}
    created = apply(document, [polygon, {"op": "extrude", "target": P, "height": 3000}])
    assert created["ok"], created.get("error")
    targets = [{"id": uid} for uid in created["events"][0]["changes"]["created"]]
    probes = [[rng.randint(-10, 70)*100 for _ in range(2)] + [rng.randint(-5, 35)*100] for _ in range(256)]
    scan = classify(targets, *[[v+offset for v in point] for point in probes])
    result, = check(document, scan)
    for (x, y, z), state in zip(probes, states(result), strict=True):
        if not (0 <= x <= 6000 and 0 <= y <= 6000 and 0 <= z <= 3000 and min(x, y) <= 2000):
            assert state == "outside"
        elif x in (0, 6000) or y in (0, 6000) or z in (0, 3000) or min(x, y) == 2000:
            assert state == "boundary"
        else:
            assert state == "inside"


def test_band_only_changes_boundary_and_includes_equal_distance(document):
    probes = [[1000, 0, 500], [1000, -1, 500], [1000, 1, 500], [1000, 1.5, 500], [1000, -1.5, 500]]
    exact = classify([P], *probes, tolerance=0)
    query = dict(exact, tolerance=1)
    made = apply(document, [BOX, exact, query])
    _, a, b = as_json(made["results"])
    assert states(a) == ["boundary", "outside", "inside", "inside", "outside"]
    assert states(b) == ["boundary"]*3 + ["inside", "outside"]
    assert b["tolerance_m"] == .001
    for r in relations(b)[1:3]:
        assert r["nearest"]["hit"]["distance_m"] == .001


@pytest.mark.parametrize("step,code,item", [
    (classify([P]), "limit", None),
    (classify([P], *[[0, 0, 0]]*257), "limit", None),
    (classify([P], [0, 0, 0], tolerance=-1), "tolerance", None),
    (classify([P], [0, 0, 0], [1.1e12, 0, 0]), "range", 1),
    (classify([P, P], [0, 0, 0]), "duplicate_target", 1),
    (classify({"filter": {"layer": "Layer 0"}, "expected": 2}, [0, 0, 0]), "count_mismatch", None),
])
def test_invalid_inputs_publish_neither_writes_nor_events(document, step, code, item):
    before = document.revision, document.history.state
    reply = apply(document, [BOX, step])
    error = reply["error"]
    assert (error["code"], error["step"], error.get("item")) == (code, 1, item)
    assert (document.revision, document.history.state) == before
    assert not document.scene.groups and not reply["events"] and not reply["results"]


def test_probe_pair_and_triangle_work_limits(document):
    query = classify([P], *[[0, 0, 0]]*256)
    single = nearest([P], [0, 0, 0])
    with_shared_rays = apply(document, [BOX, query, single])
    assert with_shared_rays["error"]["code"] == "limit" and not document.scene.groups
    grid = [dict(BOX, **{"as": str(i)}) for i in range(5)]
    many = dict(query, targets=[{"ref": str(i)} for i in range(5)])
    pairs = apply(document, [*grid, many])
    assert pairs["error"]["code"] == "limit" and not document.scene.groups
    large = dict(CYLINDER, segments=2048, **{"as": "p"})
    work = apply(document, [large, {"op": "make_component", "target": P},
                            {"op": "instance", "target": P, "origin": [2000, 0, 0], "as": "q"},
                            {"op": "instance", "target": P, "origin": [4000, 0, 0], "as": "r"},
                            dict(query, targets=[P, {"ref": "q"}, {"ref": "r"}])])
    assert work["error"]["code"] == "limit" and work["error"]["item"] == 2
    assert not document.scene.groups and not work["results"] and not work["events"]


def octagon(axis, taper):
    # An extra collinear corner on the bottom edge is an authored split.
    ring = [(-500, -1000), (0, -1000), (500, -1000), (1000, -500), (1000, 500),
            (500, 1000), (-500, 1000), (-1000, 500), (-1000, -500)]
    n = len(ring)
    faces = [[list(reversed(range(n)))], [list(range(n, 2*n))]]
    for i in range(n):
        j = (i+1) % n
        face = [i, j, j+n, i+n]
        k = i % 4
        faces.append([face[k:] + face[:k]])
    points = []
    for factor, h in ((1, 0), (taper, 2000)):
        for x, y in ring:
            xyz = [x*factor, y*factor, h]
            points.append(xyz[axis:] + xyz[:axis])
    return {"op": "build_mesh", "as": "p", "mesh": {"points": points, "faces": faces}}


@pytest.mark.parametrize("axis", range(3))
@pytest.mark.parametrize("reflected", [False, True])
@pytest.mark.parametrize("taper", [1, .5])
def test_three_axes_and_taper_match_winding_and_authored_outline(document, axis, reflected, taper):
    rng = random.Random(800471)
    steps = [octagon(axis, taper)]
    if reflected:
        steps.append({"op": "mirror", "target": P, "axis": "x", "at": 0})
    probes, expected = [], []
    for _ in range(128):
        x, y, z = rng.uniform(-1020, 1020), rng.uniform(-1020, 1020), rng.uniform(0.01, 1999.99)
        scale = 1 + (taper-1)*z/2000
        within = max(abs(x), abs(y)) < 1000*scale and abs(x)+abs(y) < 1500*scale
        expected.append("inside" if within else "outside")
        xyz = [x, y, z]
        p = xyz[axis:] + xyz[:axis]
        if reflected:
            p[0] *= -1
        probes.append(p)
    # Zero tolerance forces the general 3D predicate even with right prisms.
    query = classify([P], *probes)
    result = apply(document, [*steps, query, dict(query, tolerance=0)], action="preview")
    assert result["ok"], result.get("error")
    fast, general = result["results"][-2:]
    assert fast["items"] == general["items"]
    assert states(fast) == expected
    assert not result["events"] and not document.scene.groups


@pytest.mark.parametrize("sides", [5, 17, 256, 768, 2048])
def test_regular_prisms_keep_facets_and_nearest_boundary_data(document, sides):
    angle = math.pi/sides
    radius = 800*math.cos(angle)
    points = []
    for i in range(24):
        a = angle * (1+2*((i*83) % sides))
        points.extend([[r*math.cos(a), r*math.sin(a), 1000]
                       for r in [radius-.005, radius+.005, radius]])
    spec = dict(CYLINDER, segments=sides, **{"as": "p"})
    query = classify([P], *points, with_handles=True, tolerance=.0005)
    reply = apply(document, [spec, query, nearest([P], *points[2::3])], action="preview")
    assert reply["ok"], reply.get("error")
    _, data, closest = reply["results"]
    assert states(data) == ["inside", "outside", "boundary"]*24
    assert [row["nearest"] for row in relations(data)[2::3]] == list(closest["items"])


@pytest.mark.parametrize("offset", [0, 4_000_000_000])
def test_partial_and_all_rejected_probe_lists_keep_band_and_input_order(document, offset):
    points = [[-1e5, 0, 0], [1000, 1000.999, 500], [999999, 1000, 500],
              [1000, 1001.001, 500], [1000, 999, 500], [1000, 998.9, 500], [-1., 0, 500]]
    points = [[x+offset, y, z] for x, y, z in points]
    asc = classify([P], *points, tolerance=1)
    desc = classify([P], *reversed(points), tolerance=1)
    far = classify([P], points[0], points[2], tolerance=1)
    result = apply(document, [dict(BOX, origin=[offset, 0, 0]), far, desc, asc,
                              nearest([P], *points, max_distance=1)], action="preview")
    assert result["ok"], result.get("error")
    _, none, reverse, forward, closest = as_json(result["results"])
    assert states(none) == ["outside", "outside"]
    assert relations(reverse) == relations(forward)[::-1]
    assert states(forward)[:4] == ["outside", "boundary", "outside", "outside"]
    assert [r.get("nearest") for r in relations(forward)] == closest["items"]
    assert not result["events"] and not document.scene.groups
