# SPDX-License-Identifier: GPL-3.0-or-later
"""Edge, guide and face queries on original occurrences across public entries."""
import json
import math
import random

import pytest

from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_build_mesh import NONMANIFOLD
from tests.test_formo_model_edges import CYLINDER
from tests.test_formo_model_edit_topology import DIAGONAL, edit, resolve
from tests.test_formo_model_linework import EXAMPLES, as_json
from tests.test_formo_model_members import FILE, PAIR, tower  # noqa: F401
from tests.test_formo_model_rays import BOX, P
from tests.test_formo_model_spatial import check, invocation
from tests.test_formo_model_topology import meshes
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import bound_flags
from tests.test_formo_wasm_plugins import modules
from tests.test_formo_workbench import request_workbench  # noqa: F401


EXAMPLE = json.loads((EXAMPLES / "intersections.json").read_bytes())
TOOL = "formo.inspect.intersections"


def face(target=0, index=0):
    return {"kind": "face", "target": target, "index": index}


def edge(target=0, index=0):
    return {"kind": "edge", "target": target, "index": index}


def guide(a, b, kind="line"):
    return {"kind": kind, "points": [a, b]}


def query(*pairs, **kw):
    return dict(op="intersect_elements", pairs=list(pairs), **kw)


def compare(path, doc, step):
    cli, _, inspector = modules()
    content = path.read_bytes()
    before, = check(doc, step)
    cmd = [cli, "run", "--open", path]
    native = execute_cli(cmd, recipe("query", [step]))
    plugin = execute_cli([*cmd, "--plugin", inspector, "--command", TOOL], invocation(step))
    assert not native["events"] and not plugin["events"]
    assert plugin["results"] == native["results"] == [before]
    assert path.read_bytes() == content
    return before


def test_atrium_example_keeps_open_surfaces_holes_loose_edges_and_file(document, tmp_path):
    cli, _, _ = modules()
    steps = EXAMPLE["steps"]
    dry = apply(document, steps, action="preview", access=False)
    assert not dry["events"] and not document.scene.groups
    assert execute_cli([cli, "run"], EXAMPLE)["results"] == as_json(dry["results"])
    made = apply(document, steps)
    assert len(made["events"]) == len(document.history.undo_stack) == 1
    targets = [{"id": uid} for uid in made["events"][0]["changes"]["created"]]
    path = tmp_path / "中庭交线与共面洞口.fm"
    igz.save_scene(document.scene, path)
    answer = as_json(made["results"][-1])
    step = dict(steps[-1], targets=targets, expected=answer["targets"])
    assert compare(path, document, step) == answer
    reopened = Document(path)
    try:
        assert check(reopened, step) == [answer]
    finally:
        reopened.close()
    rows = answer["items"]
    assert rows[0]["segments"] == [[[3, 0, 3], [3, 1, 3]], [[3, 3, 3], [3, 4, 3]]]
    assert rows[1]["points"] == [[1, 2, 3]]
    assert rows[2]["area_m2"] == 12 and len(rows[2]["regions"][0]) == 2
    assert 0 < rows[2]["grid_m"] < 1e-12 and rows[2]["projection_axis"] == 2
    assert rows[3] == {"state": "disjoint"}
    assert rows[4]["segments"] == [[[0, 0, 3], [3, 0, 3]]]


@pytest.mark.parametrize("bound", [False, True])
def test_guest_session_handles_permissions_mirror_and_history(request, bound):
    _, _, inspector = modules()
    flags, env = bound_flags(request, bound)
    with connect(*flags, "--plugin", inspector, env=env) as call:
        start = call(body=recipe("query"))["revision"]
        made = call(body=recipe("apply", [BOX, {"op": "make_component", "target": P},
                                         {"op": "instance", "target": P, "origin": [0, 0, 0]}], start))
        a, b = made["events"][0]["changes"]["created"]
        selection = {"filter": {"layer": "Layer 0"}, "expected": 2}
        step = query([face(), face(1)], [face(1), guide([1000, 500, -5], [1000, 500, -2])],
                     [edge(), face(1)], targets=selection)

        def read(rev):
            direct = call(body=recipe("query", [step], rev))
            assert direct["ok"] and not direct["events"], direct.get("error")
            result, = direct["results"]
            handles = result["targets"]
            args = dict(invocation(dict(step, expected=handles)), base=rev)
            assert call(TOOL, args) == direct
            assert call(TOOL, dict(args, action="apply"))["error"]["code"] == "permission"
            assert call(TOOL, dict(args, base=start))["error"]["code"] == "conflict"
            assert [h["path"] for h in handles] == [[a], [b]]
            assert handles[0]["owner"] == handles[1]["owner"]
            return result

        # Bound the guest during schema validation. The native batch still
        # accepts 256 pairs and does not require a target for guide geometry.
        ab = [guide([0, 0, 0], [1000, 0, 0]), guide([1, -10, 0], [1, 10, 0])]
        many = query(*[ab]*128)
        rev = made["revision"]
        native = call(body=recipe("query", [many], rev))
        assert native["ok"] and len(native["results"][0]["items"]) == 128
        assert call(TOOL, dict(invocation(many), base=rev)) == native
        larger = query(*[ab]*256)
        rejected = call(TOOL, dict(invocation(larger), base=rev))
        assert rejected["error"]["code"] == "limit" and not rejected["events"]
        assert len(call(body=recipe("query", [larger], rev))["results"][0]["items"]) == 256

        before = read(made["revision"])
        assert before["items"][0]["area_m2"] == 2
        # The box starts with its top face. A cylinder starts with its bottom cap.
        assert before["items"][1]["points"] == [[1, .5, 1]]
        flip = {"op": "mirror", "target": {"id": b}, "axis": "x"}
        failed = call(body=recipe("apply", [flip, step, dict(step, expected=before["targets"][::-1])],
                                  made["revision"]))
        assert failed["error"]["code"] == "stale" and not failed["events"] and not failed["results"]
        assert read(made["revision"]) == before
        changed = call(body=recipe("apply", [flip, step], made["revision"]))
        assert len(changed["events"]) == 1
        after = read(changed["revision"])
        assert after == changed["results"][1]
        assert after["items"][0]["segments"] == [[[0, 0, 1], [0, 1, 1]]]
        assert after["items"][1]["state"] == "disjoint"
        undo = call(body=recipe("undo", base=changed["revision"]))
        assert read(undo["revision"]) == before
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert read(redo["revision"]) == after


def test_nested_occurrences_match_checked_graph_and_cli(tower):
    graph, = check(tower, meshes(*PAIR))
    handles = [i["handle"] for i in graph["instances"]]
    step = query([face(), face(1)], [edge(), edge()], [edge(1), edge(1)], targets=PAIR, expected=handles)
    answer = compare(FILE, tower, step)
    assert [h["path"] for h in answer["targets"]] == [[t["root_id"], *t["path"]] for t in PAIR]
    assert answer["items"][0]["state"] == "disjoint"
    for instance, row in zip(graph["instances"], answer["items"][1:], strict=True):
        mesh = graph["definitions"][instance["definition"]]
        offset = instance["object"].get("translation", [0, 0, 0])
        xyz = mesh["points"]
        ends = [[sum(a*b for a, b in zip(axis, xyz[v])) + t for axis, t in zip(instance["axes"], offset)]
                for v in mesh["edges"][0]]
        assert sorted(row["segments"][0]) == sorted(ends)


def test_nonmanifold_three_incident_faces_keep_the_original_loose_edge(document):
    build = {"op": "build_mesh", "mesh": NONMANIFOLD, "as": "p"}
    step = query(*[[face(0, i), face(0, (i+1) % 3)] for i in range(3)],
                 [edge(), edge(0, 1)], [edge(), face()], targets=[P])
    result = apply(document, [build, step, meshes(P)])
    _, answer, graph = as_json(result["results"])
    assert answer["targets"] == [graph["instances"][0]["handle"]]
    for row in answer["items"][:3]:
        assert row["segments"] == [[[0, 0, 0], [2, 0, 0]]]
    assert answer["items"][3]["points"] == [[.5, 0, 0]]
    a, b = answer["items"][4]["segments"][0]
    assert a == [.5, 0, 0] and b == pytest.approx([.5, .225, 0])
    assert len(graph["definitions"][0]["faces"]) == 3


def test_stale_split_aborts_whole_edit_rebind_then_undo_redo(document):
    panel = {"op": "rectangle", "size": [1000, 1000], "as": "p"}
    cut = guide([0, 500, 0], [1000, 500, 0])
    first = query([face(), cut], targets=[P])
    made = apply(document, [panel, first])
    uid, = made["events"][0]["changes"]["created"]
    original = as_json(made["results"][-1])
    handle, = original["targets"]
    target = {"id": uid}
    old = dict(first, targets=[target], expected=[handle])
    prep = edit(target, DIAGONAL, handle)
    rev = document.revision
    failed = apply(document, [prep, old])
    assert failed["error"]["code"] == "stale" and failed["error"]["step"] == 1
    assert not failed["results"] and not failed["events"] and rev == document.revision
    assert check(document, old) == [original]
    both = query([face(), cut], [face(0, 1), cut], [face(), face(0, 1)], targets=[target])
    changed = apply(document, [prep, both, resolve(target, handle, ("face", 0))])
    assert len(changed["events"]) == 1
    _, current, matches = as_json(changed["results"])
    assert matches["matches"][0]["state"] == "ambiguous" and current["targets"] != [handle]
    assert sorted(row["segments"][0] for row in current["items"][:2]) == [
        [[0, .5, 0], [.5, .5, 0]], [[.5, .5, 0], [1, .5, 0]]]
    assert current["items"][2]["segments"] == [[[0, 0, 0], [1, 1, 0]]]
    assert apply(document, [], action="undo")["ok"] and check(document, old) == [original]
    assert apply(document, [], action="redo")["ok"] and check(document, both) == [current]


@pytest.mark.parametrize("offset", [0, 4_000_000_000])
def test_closed_interval_arithmetic_with_finite_segments_and_large_translations(document, offset):
    p = dict(EXAMPLE["steps"][0], origin=[offset, offset, 3000])
    rng = random.Random(71005)
    pairs, answers = [], []
    for _ in range(190):
        x, u = sorted(rng.sample(range(-2000, 8100, 25), 2))
        y = rng.choice([0, 500, 1000, 1010, 1500, 2500, 3000, 3500, 4000])
        intervals = [(0, 2000), (4000, 6000)] if 1000 < y < 3000 else [(0, 6000)]
        a = [offset+x, offset+y, 3000]
        b = [offset+u, offset+y, 3000]
        pairs.append([guide(*(rng.choice([(a, b), (b, a)])), "segment"), face()])
        points, spans = [], []
        for lo, hi in intervals:
            left, right = max(x, lo), min(u, hi)
            if left < right:
                spans.append([[offset+left, offset+y, 3000], [offset+right, offset+y, 3000]])
            elif left == right:
                points.append([offset+left, offset+y, 3000])
        answers.append((points, spans))
    step = query(*pairs, targets=[{"ref": "slab"}])
    answer = apply(document, [p, step], action="preview", access=False)
    assert answer["ok"], answer.get("error")
    for expected, result in zip(answers, as_json(answer["results"][-1])["items"], strict=True):
        assert result["state"] == ("linear" if any(expected) else "disjoint")
        for key, arr in zip(("points", "segments"), expected, strict=True):
            actual = result.get(key, [])
            if key == "segments":
                actual = [p for span in actual for p in span]
                arr = [p for span in arr for p in span]
            for p, q in zip(actual, arr, strict=True):
                assert math.dist(p, [x/1000 for x in q]) < 1e-9


def test_guides_do_not_weld_close_offsets_or_skip_ill_conditioned_pairs(document):
    e = guide([0, 0, 0], [1, 0, 0])
    q = query([e, guide([0, 0.0000001, 0], [1, 0.0000001, 0])],
              [e, guide([0, 1, 0], [1, 1.000000000000001, 0])],
              [e, guide([0, 0, 0], [1, 1e-15, 0])],
              [e, guide([0, 0, 0], [1e-16, 0, 0])],
              [e, guide([0, 1e-200, 0], [1, 1e-200, 0])])
    result, = check(document, q)
    assert result["targets"] == []
    a, b, c, d, f = result["items"]
    assert a["state"] == "disjoint"
    assert b == d == f == {"state": "indeterminate", "reason": "precision"}
    assert c["points"] == [[0, 0, 0]]


@pytest.mark.parametrize("step,code,item", [
    (query(), "limit", None),
    (query(*[[face(), face()]] * 257, targets=[P]), "limit", None),
    (query([edge(), edge()]), "element", 0),
    (query([face(), edge()], [face(1), edge()], targets=[P]), "element", 1),
    (query([face(), edge(0, 1200)], targets=[P]), "element", 0),
    (query([face(), face()], targets=[P, P]), "duplicate_target", 1),
    (query([face(), face()], targets=[P], expected=[]), "stale", None),
    (query([face(), guide([1, 2, 3], [1, 2, 3])], targets=[P]), "line", 0),
])
def test_failure_is_structured_and_rolls_back_every_step(document, step, code, item):
    before = document.revision, document.history.state
    reply = apply(document, [BOX, step])
    error = reply["error"]
    assert (error["step"], error["code"], error.get("item")) == (1, code, item)
    assert not reply["events"] and not reply["results"] and not document.scene.groups
    assert (document.revision, document.history.state) == before


def test_full_caps_use_original_768_edges_and_budget_is_recipe_wide(document):
    cylinder = dict(CYLINDER, **{"as": "p"})
    q = query([face(), face()], targets=[P])
    answer = apply(document, [cylinder, q], action="preview", access=False)
    assert answer["ok"], answer.get("error")
    hit, = as_json(answer["results"][-1])["items"]
    assert hit["state"] == "planar_overlap" and len(hit["regions"][0][0]) == 768
    assert hit["area_m2"] == pytest.approx(384*.8**2*math.sin(2*math.pi/768), abs=1e-7)
    bad = query(*q["pairs"]*6, targets=[P])
    failed = apply(document, [cylinder, bad])
    assert failed["error"]["code"] == "limit" and failed["error"]["item"] == 5
    assert not failed["results"] and not failed["events"] and not document.scene.groups
    guide_pair = [guide([0, 0, 0], [1, 0, 0]), guide([0, 0, 0], [0, 1, 0])]
    failed = apply(document, [BOX, query(*[guide_pair]*256), query(guide_pair)])
    assert failed["error"]["code"] == "limit" and failed["error"]["step"] == 2
    assert not failed["results"] and not failed["events"] and not document.scene.groups
