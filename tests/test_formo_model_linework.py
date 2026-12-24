# SPDX-License-Identifier: GPL-3.0-or-later
"""Native and workbench wire groups retain explicit connectivity in both FM directions."""
import json
from pathlib import Path
import subprocess

import pytest

from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_data import guest

TOOL = "formo.levels.grid_lines"
EXAMPLES = Path(__file__).resolve().parents[1] / "examples" / "model"
WIRE = json.loads((EXAMPLES / "linework.json").read_bytes())["steps"]
GRID = json.loads((EXAMPLES / "grid-lines.json").read_bytes())
SQUARE = [[0, 0, 0], [1000, 0, 0], [1000, 1000, 0], [0, 1000, 0], [0, 0, 0]]


def as_json(value):
    # PyO3 returns tuple vectors. Compare both entries on their common wire format.
    return json.loads(json.dumps(value))


def examine(uid):
    return [{"op": op, "target": {"id": uid}} for op in ("measure", "inspect")]


def endpoints(mesh):
    return [(e.v0.position.toTuple(), e.v1.position.toTuple()) for e in mesh.edges]


def wire_shape(rows, nv, ne):
    geometry = rows[0]["geometry"]
    assert (geometry["vertices"], geometry["edges"], geometry["faces"]) == (nv, ne, 0)
    t = rows[1]["topology"]
    assert t["loose_edges"] == ne and t["boundary_edges"] == t["area_m2"] == 0
    assert not t["watertight"] and t["volume_m3"] is None


def test_linework_branches_crossings_and_instances_survive_both_hosts(document, tmp_path):
    cli, _ = binaries()
    doc = document
    start = doc.revision
    assert apply(doc, WIRE, access=False)["error"]["code"] == "permission"
    dry = apply(doc, WIRE, action="preview", access=False)
    assert dry["ok"] and not dry["events"] and doc.revision == start
    assert as_json(dry["results"]) == execute_cli([cli, "run"], recipe("preview", WIRE))["results"]
    wire_shape(dry["results"][1:], 6, 4)
    assert not doc.history.undo_stack and not doc.scene.groups
    ref = {"ref": "pipes"}
    steps = [*WIRE, {"op": "make_component", "target": ref},
             {"op": "instance", "target": ref, "origin": [2000, 3000, 5000]}]
    created = apply(doc, steps)
    assert created["ok"], created.get("error")
    ids = created["events"][0]["changes"]["created"]
    a, b = doc.scene.groups
    assert [a.uid, b.uid] == ids and a.mesh is b.mesh
    positions = WIRE[0]["points"]
    pairs = [tuple(tuple(x / 1000 for x in positions[i]) for i in edge) for edge in WIRE[0]["edges"]]
    assert endpoints(a.mesh) == pairs
    assert apply(doc, [], action="undo")["ok"] and not doc.scene.groups
    assert apply(doc, [], action="redo")["events"][0]["changes"]["created"] == ids
    assert doc.scene.groups == [a, b] and a.mesh is b.mesh
    base, other = tmp_path / "workbench.fm", tmp_path / "native.fm"
    igz.save_scene(doc.scene, base)
    query = examine(ids[0]) + examine(ids[1])
    live = apply(doc, query, action="query", access=False)["results"]
    assert live[:2] == created["results"][1:3]
    wire_shape(live[2:], 6, 4)
    assert execute_cli([cli, "run", "--open", base], recipe("query", query))["results"] == as_json(live)
    move = [{"op": "translate", "target": {"id": ids[1]}, "delta": [0, 0, 1000]}]
    changed = execute_cli([cli, "run", "--open", base, "--output", other], recipe("apply", move + query))
    back = Document(other)
    try:
        left, right = back.scene.groups
        assert left.mesh is right.mesh and endpoints(left.mesh) == pairs
        rows = apply(back, query, action="query", access=False)["results"]
        assert as_json(rows) == changed["results"][1:]
        assert rows[:2] == live[:2] and rows[2]["geometry"]["bounds"][0][2] == 6
    finally:
        back.close()


@pytest.mark.parametrize("count", [2, 127, 128, 513, 8192])
def test_linework_vertical_path_and_large_indexed_reload(document, tmp_path, count):
    cli, _ = binaries()
    path = tmp_path / "vertical.fm"
    result = apply(document, [{"op": "linework", "points": [[0, 0, 1000 * i] for i in range(count)]}])
    assert result["ok"], result.get("error")
    group, = document.scene.groups
    read = examine(group.uid)
    rows = apply(document, read, action="query", access=False)["results"]
    wire_shape(rows, count, count - 1)
    assert list(rows[0]["geometry"]["bounds"][1]) == [0, 0, count - 1]
    igz.save_scene(document.scene, path)
    assert execute_cli([cli, "run", "--open", path], recipe("query", read))["results"] == as_json(rows)
    back = Document(path)
    try:
        assert apply(back, read, action="query")["results"] == rows
        mesh = back.scene.groups[0].mesh
        assert endpoints(mesh) == [((0, 0, i), (0, 0, i + 1)) for i in range(count - 1)]
    finally:
        back.close()


def test_linework_closed_path_never_extrudes_or_creates_a_face(document):
    doc = document
    init = {"op": "linework", "points": SQUARE, "as": "loop"}
    raise_it = {"op": "extrude", "height": 10, "target": {"ref": "loop"}}
    assert apply(doc, [init, raise_it])["error"]["code"] == "not_rectangle"
    assert not doc.scene.groups
    uid, = apply(doc, [init])["events"][0]["changes"]["created"]
    group, = doc.scene.groups
    before = doc.revision, doc.history.state, endpoints(group.mesh)
    query = examine(uid)
    wire_shape(apply(doc, query, action="query")["results"], 4, 4)
    target = {"id": uid}
    for bad, code in [(dict(raise_it, target=target), "not_rectangle"),
                      ({"op": "section", "target": target, "z": 0}, "solid_required")]:
        fail = apply(doc, [{"op": "rename", "target": target, "name": "undo me"}, bad])
        assert fail["error"]["code"] == code and not fail["events"] and not fail["results"]
        assert (doc.revision, doc.history.state, endpoints(group.mesh)) == before
        assert group.name == "Linework" and not group.mesh.faces


@pytest.mark.parametrize("data,code,index", [
    ({"points": []}, "linework", None), ({"edges": []}, "linework", None),
    ({"edges": [[0, 1], [0, 1]]}, "edge", 1), ({"edges": [[1, 0], [0, 1]]}, "edge", 1),
    ({"edges": [[0, 6]]}, "edge", 0), ({"edges": [[0, 0]]}, "edge", 0),
    ({"edges": [[0, 1]]}, "linework", None),
    ({"points": [[0, 0, 0], [0, 0, 0.099]], "edges": [[1, 0]]}, "size", None),
    ({"points": [[-.045] * 3, [.045] * 3], "edges": [[1, 0]]}, "size", None),
    ({"points": [[50000000, 0, 0], [50000000.1, 0, 0]], "edges": [[1, 0]]}, "size", None),
])
def test_linework_diagnostics_roll_back_all_resources(document, data, code, index):
    doc = document
    rev = doc.revision
    steps = [{"op": "define_material", "name": "steel", "rgb": [132, 16, 96]},
             {"op": "box", "size": [1000] * 3}, dict(WIRE[0], **data)]
    result = apply(doc, steps)
    assert not result["ok"] and result["revision"] == rev
    err = result["error"]
    assert (err["code"], err["step"], err.get("item")) == (code, 2, index)
    assert not doc.scene.groups and not doc.scene.materials and not doc.history.undo_stack


def test_linework_plugin_grid_matches_manual_pairs_and_declines_invalid_stations(tmp_path):
    cli, _ = binaries()
    path = tmp_path / "轴线.fm"
    plugin = [cli, "run", "--plugin", guest(), "--command", TOOL]
    made = execute_cli([*plugin, "--output", path], GRID)
    uid, = made["events"][0]["changes"]["created"]
    query = examine(uid)
    back = Document(path)
    try:
        group, = back.scene.groups
        assert group.uid == uid and group.name == "一层轴线"
        rows = apply(back, query, action="query")["results"]
        wire_shape(rows, 10, 7)
        assert as_json(rows[0]) == made["results"][1]
        pairs = endpoints(group.mesh)
        assert len(pairs) == 7
        assert pairs[0] == ((0, 0, 0), pytest.approx((0, 8.1, 0)))
        assert pairs[5] == ((0, 3, 0), (12, 3, 0))
    finally:
        back.close()
    assert execute_cli([cli, "run", "--open", path], recipe("query", query))["results"] == as_json(rows)
    for x, code in [
        ([], "limit"), ([1], "limit"), (list(range(513)), "limit"),
        ([2, 1], "grid"), ([0, 0], "grid"), ([0, .001], "size"),
    ]:
        output = tmp_path / "rejected.fm"
        body = dict(GRID, arguments=dict(GRID["arguments"], x_mm=x))
        run = subprocess.run([*plugin, "--output", output], input=json.dumps(body).encode(),
                             timeout=25, capture_output=True)
        assert run.returncode == 1 and not output.exists()
        rejected = json.loads(run.stdout)
        assert not rejected["ok"] and rejected["error"]["code"] == code
        assert not rejected["events"] and not rejected["results"]


@pytest.mark.parametrize("seed", range(4))
def test_linework_checked_plan_matches_normal_weld_and_edit_order(document, seed):
    import random
    import numpy as np

    from core import lazy_mesh
    from tests.test_lazy_mesh_plan import _compare

    rng = random.Random(seed)
    points = [[i // 5 * 5.1, i % 5 * 7.5, (-1) ** i * i / 113] for i in range(521)]
    edges = [[i, rng.randrange(i)] for i in range(1, len(points))]
    rng.shuffle(edges)
    made = apply(document, [{"op": "linework", "points": points, "edges": edges}])
    assert made["ok"], made.get("error")
    group, = document.scene.groups
    mesh = group.mesh
    cached = lazy_mesh.plan_of(mesh)
    source = mesh.__dict__["_deferred_source"]
    fresh = lazy_mesh.plan(source["pos"], source["edges"], source["flags"], source["curves"],
                           source["layers"], [], source["rings"], source["sizes"], source["counts"],
                           sequential=True)
    for key, value in vars(fresh).items():
        actual = getattr(cached, key)
        if isinstance(value, np.ndarray):
            np.testing.assert_array_equal(actual, value, strict=True)
        else:
            assert actual == value
    _compare(cached, mesh)
    old = endpoints(mesh)
    assert apply(document, [], action="undo")["ok"]
    assert apply(document, [], action="redo")["ok"]
    assert document.scene.groups[0].mesh is mesh and endpoints(mesh) == old


@pytest.mark.parametrize("decoration", ["soft", "hidden", "curve"])
def test_linework_open_rejects_unrepresentable_edge_flags(document, tmp_path, decoration):
    cli, _ = binaries()
    path = tmp_path / "decorated.fm"
    assert apply(document, WIRE)["ok"]
    edge = document.scene.groups[0].mesh.edges[-1]
    setattr(edge, decoration, 3 if decoration == "curve" else True)
    igz.save_scene(document.scene, path)
    saved = path.read_bytes()
    assert decoration.encode() in saved
    result = subprocess.run([cli, "run", "--open", path], input=json.dumps(recipe("query")).encode(),
                            timeout=25, capture_output=True)
    assert result.returncode == 2 and not result.stdout
    assert b"Unsupported or damaged FORMO file" in result.stderr
    assert path.read_bytes() == saved
