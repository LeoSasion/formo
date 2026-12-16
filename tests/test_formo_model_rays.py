# SPDX-License-Identifier: GPL-3.0-or-later
"""Geometry queries are independent of cameras, viewers and rendering backends."""
import json
import math
import random

import numpy as np
import pytest

from core import _native
from formats import igz
from scripts import workbench_model_api as model
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_linework import EXAMPLES, SQUARE, as_json
from tests.test_formo_wasm_plugins import modules

STEPS = json.loads((EXAMPLES / "cast-rays.json").read_bytes())["steps"]
TOOL = "formo.inspect.rays"
BOX = {"op": "box", "size": [2000, 1000, 1000], "as": "p"}
P = {"ref": "p"}


def ray(x, y, z=3000, d=(0, 0, -1), **extra):
    return {"origin": [x, y, z], "direction": list(d), **extra}


def cast(*rays, targets=None):
    return {"op": "cast_rays", "targets": [P] if targets is None else targets, "rays": list(rays)}


def items(doc, step):
    state = doc.revision, doc.history.state
    reply = apply(doc, [step], action="query", access=False)
    assert reply["ok"] and not reply["events"], reply.get("error")
    assert state == (doc.revision, doc.history.state)
    assert reply["results"][0]["kind"] == "ray_hits"
    return as_json(reply["results"][0]["items"])


def test_rays_through_atrium_read_same_faces_on_fm_and_plugin(document, tmp_path):
    doc = document
    cli, _, inspector = modules()
    start = doc.revision
    preview = apply(doc, STEPS, action="preview", access=False)
    native = execute_cli([cli, "run"], recipe("preview", STEPS))
    assert as_json(preview["results"]) == native["results"]
    assert apply(doc, STEPS, action="validate", access=False)["ok"] and start == doc.revision
    made = apply(doc, STEPS)
    slab, ground = made["events"][0]["changes"]["created"]
    query = dict(STEPS[-1], targets=[{"id": ground}, {"id": slab}])
    expect = as_json(made["results"][-1]["items"])
    assert items(doc, query) == expect
    top, floor, clipped, inner = expect
    assert top == {"id": slab, "face": 1, "normal": [0, 0, 1], "point": [1, 2, 3.25],
                   "distance_m": 1.75, "front": True}
    assert floor["id"] == ground and floor["distance_m"] == 5 and clipped is None
    assert inner["normal"] == [-1, 0, 0] and inner["point"] == [4, 2, 3.125]
    assert inner["id"] == slab and inner["front"] and inner["face"] == 8
    stale = model.execute(doc, recipe("query", [query], start), allow_edit=False)
    assert stale["error"]["code"] == "conflict"
    path = tmp_path / "楼板.fm"
    igz.save_scene(doc.scene, path)
    original = path.read_bytes()
    args = {k: v for k, v in query.items() if k != "op"}
    cmd = [cli, "run", "--open", path]
    direct = execute_cli(cmd, recipe("query", [query]))
    guest = execute_cli(cmd + ["--plugin", inspector, "--command", TOOL],
                        {"action": "query", "arguments": args})
    assert guest["results"] == direct["results"] == [{"kind": "ray_hits", "items": expect}]
    assert not guest["events"] and original == path.read_bytes()
    back = Document(path)
    try:
        assert items(back, query) == expect
    finally:
        back.close()
    assert doc.history.undo() and not doc.scene.groups
    assert doc.history.redo() and items(doc, query) == expect


def test_rays_invalidate_projection_on_fill_extrude_and_instance_transform(document):
    peer = {"ref": "peer"}
    downward = ray(250, 500)
    side = ray(2000, 500, 500, (-1, 0, 0))
    check = cast(downward, side)
    result = apply(document, [
        {"op": "linework", "points": SQUARE, "as": "p"}, check,
        {"op": "fill_profile", "target": P}, check,
        {"op": "extrude", "target": P, "height": 1000}, check,
        {"op": "make_component", "target": P},
        {"op": "instance", "target": P, "origin": [0, 0, 0], "as": "peer"},
        cast(downward, targets=[peer, P]), cast(downward, targets=[P, peer]),
        {"op": "mirror", "target": peer, "axis": "x"},
        cast(side, targets=[peer]),
        {"op": "rotate_z", "target": peer, "degrees": 90},
        cast(ray(-500, -2000, 500, (0, 1, 0)), side, targets=[peer]),
        cast(side),
    ])
    assert result["ok"], result.get("error")
    rows = as_json(result["results"])
    a, b = result["events"][0]["changes"]["created"]
    assert rows[1]["items"] == [None, None]
    assert rows[3]["items"][0]["point"] == [.25, .5, 0.] and rows[3]["items"][1] is None
    assert rows[5]["items"][0]["point"] == [.25, .5, 1.]
    assert [rows[i]["items"][0]["id"] for i in (8, 9)] == [b, a]
    reflected, = rows[11]["items"]
    assert reflected["id"] == b and reflected["normal"] == [1, 0, 0] and reflected["front"]
    assert reflected["point"] == [0, .5, .5]
    turned, miss = rows[13]["items"]
    assert turned["id"] == b and turned["point"] == [-.5, -1, .5] and miss is None
    assert turned["normal"] == [0, -1, 0] and turned["front"]
    assert rows[14]["items"][0] == rows[5]["items"][1]
    assert items(document, cast(side, targets=[{"id": b}, {"id": a}])) == rows[14]["items"]
    assert document.scene.groups[0].mesh is document.scene.groups[1].mesh


@pytest.mark.parametrize("step,code,index", [
    (cast(), "limit", None),
    (cast(*([ray(0, 0)] * 257)), "limit", None),
    (cast(ray(0, 0), targets=[]), "limit", None),
    (cast(ray(0, 0), targets=[P] * 65), "limit", None),
    (cast(ray(0, 0), targets=[P, P]), "duplicate_target", 1),
    (cast(ray(0, 0), targets={"filter": {"layer": "Layer 0"}, "expected": 2}), "count_mismatch", None),
    (cast(ray(0, 0), ray(0, 0, d=(0, 0, 0))), "ray", 1),
    (cast(ray(0, 0, max_distance=0)), "ray", 0),
    (cast(ray(0, 0, max_distance=-1)), "ray", 0),
    (cast(ray(0, 2e12)), "ray", 0),
])
def test_invalid_queries_abort_geometry_and_resources(document, step, code, index):
    doc = document
    rev = doc.revision
    bad = apply(doc, [BOX, {"op": "define_material", "name": "a", "rgb": [0, 1, 2]}, step])
    assert not bad["ok"] and not bad["events"] and not bad["results"]
    assert bad["error"]["code"] == code and bad["error"]["step"] == 2
    assert bad["error"].get("item") == index and not doc.history.undo_stack
    assert not doc.scene.groups and not doc.scene.materials and doc.revision == rev


def test_joint_ray_budget_and_face_ties(document):
    down = ray(500, 500)
    query = cast(*([down] * 128))
    bad = apply(document, [BOX, query, query, cast(down)])
    assert bad["error"]["code"] == "limit" and bad["error"]["step"] == 3
    assert not document.scene.groups
    good = apply(document, [BOX, query, query])
    assert good["ok"] and good["results"][1] == good["results"][2]
    targets = {"filter": {"layer": "Layer 0"}, "expected": 1}
    near = ray(500, 500, max_distance=2000)
    rows = items(document, cast(
        near, dict(near, max_distance=1999.999), ray(500, 500, d=(0, 0, -1e-301)),
        ray(500, 500, d=(0, 0, -1e307)), ray(500, 500, 0, (0, 0, 1)),
        ray(500, 500, 1000.0001), ray(500, 500, 1000.002),
        ray(3000, 2000, 2000, (-1, -1, -1)), targets=targets))
    assert rows[0] == rows[2] == rows[3] and rows[0]["front"] and rows[1] is None
    assert not rows[4]["front"] and rows[4]["distance_m"] == 1
    assert not rows[5]["front"] and rows[5]["point"][2] == pytest.approx(0, abs=1e-15)
    assert rows[6]["front"] and rows[6]["distance_m"] == pytest.approx(2e-6)
    assert rows[7]["point"] == pytest.approx([2, 1, 1])
    assert rows[7]["face"] == rows[0]["face"] == 0  # Box top precedes its two adjacent walls.


def test_rays_preserve_concave_split_and_tiny_open_faces(document):
    shape = {"op": "polygon", "as": "p", "vertices": [
        [0, 0], [500, 0], [2000, 0], [2000, 500], [500, 500], [500, 1500], [0, 1500]]}
    tiny = {"op": "rectangle", "size": [.5, .5], "as": "small", "origin": [1000, 1000, 0]}
    mixed = cast(ray(200, 1200), ray(1800, 250), ray(1250, 1100), ray(1000.1, 1000.1),
                 ray(200, 1200, -5, (0, 0, 1)), targets=[P, {"ref": "small"}])
    result = apply(document, [shape, tiny, mixed])
    assert result["ok"], result.get("error")
    a, b = result["events"][0]["changes"]["created"]
    rows = as_json(result["results"][2]["items"])
    assert [v and v["id"] for v in rows] == [a, a, None, b, a]
    assert all(v["face"] == 0 for v in rows if v)
    assert not rows[-1]["front"] and rows[3]["front"]
    assert items(document, dict(mixed, targets=[{"id": a}, {"id": b}])) == rows


def test_native_ray_batch_agrees_with_independent_box_and_array_predicate(document):
    uid, = apply(document, [BOX])["events"][0]["changes"]["created"]
    # Independent triangulation. The diagonals and triangle order need not match.
    tris = []
    for i in range(3):
        for end in [0., 1.]:
            ring = [np.roll([end, y, z], i) * [2., 1., 1.] for y, z in
                    [(0., 0.), (1., 0.), (1., 1.), (0., 1.)]]
            for a, b, c in [(0, 1, 3), (1, 2, 3)]:
                tris.append([ring[a], ring[b] - ring[a], ring[c] - ring[a]])
    arrays = [np.ascontiguousarray(r) for r in zip(*tris, strict=True)]
    rng = random.Random(3277)
    cases = [ray(*(rng.uniform(-4000, 4000) for _ in range(3)),
                 d=[rng.uniform(-1, 1) for _ in range(3)]) for _ in range(256)]
    for row in cases[::2]:
        row["direction"] = [rng.uniform(1, width - 1) - x for x, width in
                            zip(row["origin"], [2000, 1000, 1000], strict=True)]
    results = items(document, cast(*cases, targets=[{"id": uid}]))
    assert 128 <= sum(bool(r) for r in results) < len(results)
    for row, hit in zip(cases, results, strict=True):
        o = [v / 1000 for v in row["origin"]]
        d = [v / math.hypot(*row["direction"]) for v in row["direction"]]
        t, ok = _native.native.ray_tris(tuple(o), tuple(d), *arrays, (0, 0, 0, 0, 0))
        if not ok.any():
            assert hit is None
            continue
        dist = float(t[ok].min())
        assert hit["id"] == uid and abs(hit["distance_m"] - dist) < 5e-14
        assert math.dist(hit["point"], np.array(o) + dist * np.array(d)) < 5e-14
        assert hit["front"] == (np.dot(hit["normal"], d) < 0)
