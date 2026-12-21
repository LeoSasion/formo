# SPDX-License-Identifier: GPL-3.0-or-later
"""Authoritative section graph and neighborhoods, including non-solid inputs."""
import json
import math
import random

import pytest

from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_edges import CYLINDER
from tests.test_formo_model_edit_topology import DIAGONAL, edit, resolve, split
from tests.test_formo_model_linework import EXAMPLES, as_json
from tests.test_formo_model_members import FILE, PAIR, tower  # noqa: F401
from tests.test_formo_model_rays import BOX, P
from tests.test_formo_model_spatial import check, invocation
from tests.test_formo_model_topology import meshes
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import bound_flags
from tests.test_formo_wasm_plugins import modules
from tests.test_formo_workbench import request_workbench  # noqa: F401


EXAMPLE = json.loads((EXAMPLES / "plane-sections.json").read_bytes())
LEVEL = {"origin": [0, 0, 500], "normal": [0, 0, 1]}
FACE = {"kind": "face", "index": 0}
EDGE = {"kind": "edge", "index": 0}
VERTEX = {"kind": "vertex", "index": 0}


def section(targets, *planes, **kw):
    return dict(op="intersect_planes", targets=targets, planes=list(planes), **kw)


def links(target, *elements, **kw):
    return dict(op="adjacency", target=target, elements=list(elements), **kw)


def graphs(result):
    return [item["cuts"][0] for item in result["items"]]


def check_loop(graph, loop):
    path = [graph["segments"][i] for i in loop["segments"]]
    assert all(s["source"]["kind"] == "face" for s in path)
    assert [s["endpoints"][1] for s in path] == [s["endpoints"][0] for s in path[1:] + path[:1]]
    xyz = [graph["points"][s["endpoints"][0]]["point"] for s in path]
    assert loop["length_m"] == pytest.approx(sum(math.dist(p, q) for p, q in zip(xyz, xyz[1:] + xyz[:1])))


def compare_file(doc, path, steps):
    cli, _, inspector = modules()
    expected = check(doc, *steps)
    content = path.read_bytes()
    base = [cli, "run", "--open", path]
    assert execute_cli(base, recipe("query", steps))["results"] == expected
    for step, result in zip(steps, expected, strict=True):
        tool = "formo.inspect." + ("sections" if step["op"] == "intersect_planes" else "adjacency")
        guest = execute_cli([*base, "--plugin", inspector, "--command", tool], invocation(step))
        assert not guest["events"] and guest["results"] == [result]
    reopened = Document(path)
    try:
        assert check(reopened, *steps) == expected
    finally:
        reopened.close()
    assert path.read_bytes() == content
    return expected


def test_scoped_reads_of_atrium_match_the_cli_and_guest_across_fm(document, tmp_path):
    cli, _, _ = modules()
    steps = EXAMPLE["steps"]
    dry = apply(document, steps, action="preview", access=False)
    assert not dry["events"] and not document.scene.groups
    assert execute_cli([cli, "run"], EXAMPLE)["results"] == as_json(dry["results"])
    made = apply(document, steps)
    assert len(made["events"]) == 1 and len(document.history.undo_stack) == 1
    uid, = made["events"][0]["changes"]["created"]
    target = {"id": uid}
    sliced, adj = as_json(made["results"][-2:])
    handle, = sliced["targets"]
    path = tmp_path / "带孔楼板.fm"
    igz.save_scene(document.scene, path)
    queries = [dict(steps[2], targets=[target]), dict(steps[3], target=target, expected=handle)]
    assert compare_file(document, path, queries) == [sliced, adj]
    assert handle == adj["handle"] and handle["path"] == [uid]
    horizontal, vertical, diagonal, cap, oblique = graphs(sliced)
    assert sorted(loop["signed_area_m2"] for loop in horizontal["contours"]) == [-4., 24.]
    for g in (horizontal, vertical, oblique):
        assert len(g["contours"]) == 2
        assert len(g["segments"]) == len(g["points"]) == 8
        for loop in g["contours"]:
            check_loop(g, loop)
    assert cap["coplanar_faces"] == [1] and all(s["source"]["kind"] == "edge" for s in cap["segments"])
    assert "contours" not in cap and "contours" not in diagonal
    uses = adj["items"][0]["uses"]
    assert [(u["ring"], u["corner"]) for u in uses] == [(r, j) for r in range(2) for j in range(4)]


@pytest.mark.parametrize("bound", [False, True])
def test_instance_mirror_and_replay_consistent_across_entries(request, bound):
    _, _, inspector = modules()
    flags, env = bound_flags(request, bound)
    with connect(*flags, "--plugin", inspector, env=env) as call:
        start = call(body=recipe("query"))["revision"]
        made = call(body=recipe("apply", [BOX, {"op": "make_component", "target": P},
                                          {"op": "instance", "target": P, "origin": [0, 0, 0]}], start))
        a, b = made["events"][0]["changes"]["created"]
        selection = {"filter": {"layer": "Layer 0"}, "expected": 2}
        first = section(selection, LEVEL, {"origin": [1500, 0, 0], "normal": [-10, 0, 0]})
        second = links({"id": b}, FACE, VERTEX, EDGE)
        read = [first, second]

        def query(rev):
            direct = call(body=recipe("query", read, rev))
            assert direct["ok"] and not direct["events"], direct.get("error")
            results = direct["results"]
            for name, step, expected in zip(("sections", "adjacency"), read, results, strict=True):
                cmd = "formo.inspect." + name
                args = dict(invocation(step), base=rev)
                guest = call(cmd, args)
                assert guest == dict(direct, results=[expected])
                assert call(cmd, dict(args, action="apply"))["error"]["code"] == "permission"
                assert call(cmd, dict(args, base=start))["error"]["code"] == "conflict"
            h0, h1 = results[0]["targets"]
            assert [h0["path"], h1["path"]] == [[a], [b]]
            assert h0["owner"] == h1["owner"] and h1 == results[1]["handle"]
            for g in results[0]["items"][0]["cuts"]:
                loop, = g["contours"]
                assert loop["signed_area_m2"] == 2.
                check_loop(g, loop)
            return results

        def placed(rev, local, x):
            assert "placement" not in local
            request = dict(second, with_placement=True, expected=local["handle"])
            direct = call(body=recipe("query", [request], rev))
            assert direct["ok"] and not direct["events"]
            guest = call("formo.inspect.adjacency", dict(invocation(request), base=rev))
            assert guest == direct
            expected = {"origin": [0., 0., 0.], "frame": [[x, 0, 0], [0, 1, 0], [0, 0, 1]]}
            assert direct["results"] == [dict(local, placement=expected)]

        before = query(made["revision"])
        placed(made["revision"], before[1], 1)
        flip = {"op": "mirror", "target": {"id": b}, "axis": "x"}
        bad = links({"id": b}, VERTEX, expected=before[0]["targets"][0])
        failed = call(body=recipe("apply", [flip, *read, bad], made["revision"]))
        assert failed["error"]["code"] == "stale" and not failed["events"] and not failed["results"]
        assert query(made["revision"]) == before
        changed = call(body=recipe("apply", [flip, *read], made["revision"]))
        assert len(changed["events"]) == 1
        after = query(changed["revision"])
        assert after == changed["results"][1:] and before[1] == after[1]
        placed(changed["revision"], after[1], -1)
        assert [len(g["points"]) for g in before[0]["items"][1]["cuts"]] == [4, 4]
        assert [len(g["points"]) for g in after[0]["items"][1]["cuts"]] == [4, 0]
        undo = call(body=recipe("undo", base=changed["revision"]))
        assert query(undo["revision"]) == before
        placed(undo["revision"], before[1], 1)
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert query(redo["revision"]) == after
        placed(redo["revision"], after[1], -1)


def test_nested_paths_and_world_frames_are_preserved(tower):
    cut = section(PAIR, dict(LEVEL, origin=[0, 0, 6700]), dict(LEVEL, origin=[0, 0, 400]))
    query = links(PAIR[1], EDGE, FACE)
    result, adj = compare_file(tower, FILE, [cut, query])
    assert [t["path"] for t in result["targets"]] == [[a["root_id"], *a["path"]] for a in PAIR]
    assert adj["handle"] == result["targets"][1]
    assert len(result["items"][0]["cuts"][1]["segments"]) == 4
    for row in result["items"]:
        for graph in row["cuts"]:
            for point in graph["points"]:
                assert point["point"][2] == pytest.approx(row["plane"]["origin"][2])


def test_original_loose_edge_and_three_faces_on_one_edge(document):
    from tests.test_formo_model_build_mesh import NONMANIFOLD
    build = {"op": "build_mesh", "mesh": NONMANIFOLD, "as": "p"}
    through_fan = {"origin": [1000, 0, 0], "normal": [1, 0, 0]}
    neighbor = dict(EDGE, index=1)
    rows = apply(document, [build, meshes(P), links(P, EDGE, neighbor, VERTEX, FACE),
                            section([P], LEVEL, through_fan, dict(LEVEL, origin=[0, 0, 0]))])
    assert rows["ok"], rows.get("error")
    _, mesh, adj, cuts = as_json(rows["results"])
    wire, fan, end, face = adj["items"]
    assert wire["vertices"] == [0, 1] and not wire["faces"] and not wire["uses"]
    assert fan["faces"] == [0, 1, 2] and len(fan["edges"]) == 6
    assert [u["reversed"] for u in fan["uses"]] == [False, True, False]
    assert end["edges"] == [0] and not end["uses"]
    assert face["faces"] == [1, 2] and len(face["edges"]) == len(face["uses"]) == 3
    for item in adj["items"]:
        for u in item["uses"]:
            graph = mesh["definitions"][0]
            ring = graph["faces"][u["face"]][u["ring"]]
            i = u["corner"]
            assert [ring[i], ring[(i+1) % len(ring)]] == graph["edges"][u["edge"]][::-1 if u["reversed"] else 1]
    vertical, sliced, flush = graphs(cuts)
    assert all("contours" not in g for g in (vertical, sliced, flush))
    assert len(sliced["points"]) == 4 and len(sliced["segments"]) == 3
    mid, = [i for i, p in enumerate(sliced["points"]) if p["source"] == neighbor]
    assert all(mid in s["endpoints"] for s in sliced["segments"])
    assert flush["coplanar_faces"] == [0]
    assert [s["source"] for s in flush["segments"]].count(neighbor) == 1
    assert [s["source"] for s in flush["segments"]].count(EDGE) == 1


def test_in_batch_split_then_query_rebind_and_replay(document):
    panel = {"op": "rectangle", "size": [1000, 1000], "as": "p"}
    plane = {"origin": [500, 0, 0], "normal": [1, 0, 0]}
    spec = section([P], plane)
    made = apply(document, [panel, spec, edit(P, DIAGONAL), spec, links(P, FACE)])
    assert made["ok"], made.get("error")
    _, original, _, after, adj = as_json(made["results"])
    assert len(graphs(original)[0]["segments"]) == 1 and len(graphs(after)[0]["segments"]) == 2
    assert adj["items"][0]["faces"] == [1]
    assert len(made["events"]) == len(document.history.undo_stack) == 1
    target = {"id": made["events"][0]["changes"]["created"][0]}
    handle = after["targets"][0]
    read = [dict(spec, targets=[target]), links(target, FACE, expected=handle)]
    assert check(document, *read) == [after, adj]
    edge, = [p["source"] for p in graphs(after)[0]["points"] if p["point"] == [.5, .5, 0.]]
    step = edit(target, split(edge["index"]), handle)
    rev = document.revision
    failed = apply(document, [step, *read])
    assert failed["error"]["code"] == "stale" and failed["error"]["step"] == 2
    assert not failed["results"] and not failed["events"] and rev == document.revision
    assert check(document, *read) == [after, adj]
    changed = apply(document, [step, read[0], resolve(target, handle, ("edge", edge["index"]))])
    assert changed["ok"], changed.get("error")
    _, new, resolution = as_json(changed["results"])
    assert resolution["matches"][0]["state"] == "ambiguous"
    node, = [p for p in graphs(new)[0]["points"] if p["point"] == [.5, .5, 0.]]
    assert node["source"]["kind"] == "vertex"
    assert new["targets"][0] != handle and new["targets"][0] == resolution["handle"]
    assert apply(document, [], action="undo")["ok"]
    assert check(document, *read) == [after, adj]
    assert apply(document, [], action="redo")["ok"]
    assert check(document, read[0]) == [new]


@pytest.mark.parametrize("offset", [0, 4_000_000_000])
def test_oblique_boxes_against_independent_axis_sections(document, offset):
    rng = random.Random(171211)
    created = apply(document, [dict(BOX, origin=[offset, offset, offset])])
    uid, = created["events"][0]["changes"]["created"]
    target = {"id": uid}
    # z = h + a*x + b*y. Each of the four vertical edges has one crossing.
    for _ in range(4):
        planes = []
        expected = []
        for _ in range(16):
            a, b = (rng.uniform(-.12, .12) for _ in range(2))
            h = rng.randrange(400, 600)
            planes.append({"origin": [offset, offset, offset + h], "normal": [-a, -b, 1]})
            expected.append((a, b, h/1000))
        cuts, = check(document, section([target], *planes))
        for g, (a, b, h) in zip(graphs(cuts), expected, strict=True):
            loop, = g["contours"]
            assert len(g["segments"]) == len(g["points"]) == 4
            assert loop["signed_area_m2"] == pytest.approx(2 * math.sqrt(1 + a*a + b*b), abs=1e-11)
            assert loop["length_m"] == pytest.approx(4*math.hypot(1, a)+2*math.hypot(1, b), abs=1e-11)
            for point in g["points"]:
                x, y, z = (v - offset/1000 for v in point["point"])
                assert z == pytest.approx(h + a*x + b*y, abs=1e-9)


def test_tolerance_and_extreme_normals_do_not_snap_original_points(document):
    plane = dict(LEVEL, origin=[0, 0, -.01])
    cuts = section([P], plane, dict(LEVEL, normal=[0, 0, 1e-300]),
                   dict(LEVEL, normal=[0, 0, 1e300]), tolerance=.02)
    rows = apply(document, [BOX, cuts, section([P], plane, tolerance=0)])
    assert rows["ok"], rows.get("error")
    _, band, strict = as_json(rows["results"])
    assert band["tolerance_m"] == .00002 and strict["tolerance_m"] == 0.
    assert not graphs(strict)[0]["points"]
    bottom, tiny, huge = graphs(band)
    assert tiny == huge and len(tiny["segments"]) == 4
    assert len(bottom["coplanar_faces"]) == 1 and len(bottom["points"]) == 4
    assert all(p["point"][2] == 0. for p in bottom["points"])


@pytest.mark.parametrize("step,code,item", [
    (section([P]), "limit", None),
    (section([P], *[LEVEL]*17), "limit", None),
    (section([P], LEVEL, tolerance=-1), "tolerance", None),
    (section([P], LEVEL, dict(LEVEL, normal=[0, 0, 0])), "plane", 1),
    (section([P], dict(LEVEL, origin=[1.1e12, 0, 0])), "plane", 0),
    (section([P, P], LEVEL), "duplicate_target", 1),
    (links(P), "limit", None),
    (links(P, FACE, FACE), "element", 1),
    (links(P, dict(FACE, index=6)), "element", 0),
    (links(P, *[EDGE]*257), "limit", None),
])
def test_failure_publishes_no_partial_read_or_write(document, step, code, item):
    before = document.revision, document.history.state
    reply = apply(document, [BOX, section([P], LEVEL), step])
    error = reply["error"]
    assert (error["step"], error["code"], error.get("item")) == (2, code, item)
    assert not reply["events"] and not reply["results"] and not document.scene.groups
    assert (document.revision, document.history.state) == before


def test_cylinder_and_reply_limits_are_batch_wide(document):
    cylinder = dict(CYLINDER, **{"as": "p"})
    normal = section([P], LEVEL)
    good = apply(document, [cylinder, normal, links(P, FACE)], action="preview")
    assert good["ok"], good.get("error")
    _, answer, adj = as_json(good["results"])
    g, = graphs(answer)
    loop, = g["contours"]
    check_loop(g, loop)
    assert len(g["segments"]) == len(adj["items"][0]["uses"]) == 768
    assert loop["signed_area_m2"] == pytest.approx(768 * .8**2 * math.sin(2*math.pi/768)/2, abs=1e-7)
    for query in [normal, links(P, FACE)]:
        attempt = apply(document, [cylinder, query, query, query])
        assert attempt["error"]["code"] == "limit" and attempt["error"]["step"] == 3
        assert not attempt["results"] and not attempt["events"] and not document.scene.groups
