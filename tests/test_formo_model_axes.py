# SPDX-License-Identifier: GPL-3.0-or-later
"""Axis-aligned frames preserve a single definition and its original local mesh."""
import itertools
import json
import math

import numpy as np
import pytest

from core import lazy_mesh
from core.group import transformed_mesh
from core.orient import is_closed, signed_volume
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import _cylinder, _step, apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_edges import read
from tests.test_formo_model_linework import EXAMPLES, as_json
from tests.test_formo_model_mirror import mirror
from tests.test_formo_model_rays import cast, items, ray

STEPS = json.loads((EXAMPLES / "turn-axes.json").read_bytes())["steps"]
TOOL = "formo.example.rotate_instances"
P = {"ref": "p"}
TILTS = [("x", 0), ("x", 90), ("x", 180), ("x", 270), ("y", 90), ("y", -90)]


def rotate(t, axis, degrees, pivot=None):
    cmd = {"op": "rotate", "target": t, "axis": axis, "degrees": degrees}
    if pivot is not None:
        cmd["pivot"] = pivot
    return cmd


def basis(axis, degrees):
    # Independent rotation about a coordinate axis using a cyclic plane.
    i = "xyz".index(axis)
    j, k = (i + 1) % 3, (i + 2) % 3
    matrix = np.eye(3, dtype=int)
    c, s = round(math.cos(math.radians(degrees))), round(math.sin(math.radians(degrees)))
    matrix[j, j] = matrix[k, k] = c
    matrix[j, k], matrix[k, j] = -s, s
    return matrix


def pose(group):
    return np.array(group.xform.data()).reshape((4, 4), order="F")


def assert_frame(obj, frame):
    assert obj.get("mirrored", False) == (np.linalg.det(frame) < 0)
    if np.array_equal(frame[2], [0, 0, 1]):
        assert "frame" not in obj
        reflected = np.diag([1, -1 if obj.get("mirrored") else 1, 1])
        np.testing.assert_array_equal(basis("z", obj.get("rotation_z", 0)) @ reflected, frame)
    else:
        assert "rotation_z" not in obj
        np.testing.assert_array_equal(obj["frame"], frame)


@pytest.mark.parametrize("axis,degrees", TILTS)
def test_all_signed_frames_in_one_shared_family(document, tmp_path, axis, degrees):
    cli, _ = binaries()
    first = {"op": "box", "as": "p", "size": [1000, 2000, 3000]}
    make = [first, {"op": "make_component", "target": P}]
    aim = basis(axis, degrees)
    frames = []
    for j, (heading, flipped) in enumerate(itertools.product(range(0, 360, 90), (False, True))):
        target = {"ref": "n" + str(j)}
        make.extend([{"op": "instance", "target": P, "as": target["ref"], "origin": [j*8000, 0, 0]},
                     rotate(target, "z", heading), rotate(target, axis, degrees)])
        if flipped:
            make.append(mirror(target, "x"))
        frames.append(np.diag([-1 if flipped else 1, 1, 1]) @ aim @ basis("z", heading))
        make.append({"op": "inspect", "target": target})
    made = apply(document, make)
    assert made["ok"], made.get("error")
    seed, *family = document.scene.groups
    assert len(family) == 8 and len(document.history.undo_stack) == 1
    operations = []
    for g in family:
        target = {"id": g.uid}
        operations.extend([{"op": op, "target": target} for op in ("get", "measure", "inspect")])
        operations.extend([read(target, limit=12), {"op": "select_faces", "target": target, "by": "top", "limit": 1}])
    live = apply(document, operations, access=False, action="query")
    assert live["ok"], live.get("error")
    rows = as_json(live["results"])
    for j, (g, frame) in enumerate(zip(family, frames, strict=True)):
        obj, dims, report, edges, top = rows[j*5:j*5+5]
        assert_frame(obj["object"], frame)
        assert obj["object"]["prototype_id"] == seed.uid and g.mesh is seed.mesh
        np.testing.assert_array_equal(pose(g)[:3, :3], frame)
        assert report["topology"]["volume_m3"] == 6 and report["topology"]["watertight"]
        world = transformed_mesh(g.mesh, g.xform)
        assert is_closed(world) and signed_volume(world) == pytest.approx(6)
        points = np.array([v.position.toTuple() for v in world.vertices])
        bounds = np.stack((points.min(0), points.max(0)))
        np.testing.assert_array_equal(dims["geometry"]["bounds"], bounds)
        assert top["items"][0]["center"][2] == bounds[1, 2]
        assert top["items"][0]["normal"] == [0, 0, 1]
        # The mirror's face-first weld may reorder vertices on the deep copy.
        # Edge indices always refer to the original definition.
        placed = [g.xform.map(v.position).toTuple() for v in seed.mesh.vertices]
        vertices = {v: i for i, v in enumerate(seed.mesh.vertices)}
        assert len(edges["items"]) == 12
        for edge in edges["items"]:
            src = seed.mesh.edges[edge["index"]]
            a, b = edge["vertices"]
            assert [a, b] == [vertices[src.v0], vertices[src.v1]]
            np.testing.assert_array_equal(edge["start"], placed[a])
            np.testing.assert_array_equal(edge["end"], placed[b])
    path = tmp_path / "frame.fm"
    igz.save_scene(document.scene, path)
    assert execute_cli([cli, "run", "--open", path], recipe("query", operations))["results"] == rows
    assert document.history.undo() and not document.scene.groups
    assert document.history.redo() and document.scene.groups[0] is seed
    assert all(g.mesh is seed.mesh for g in document.scene.groups)


def test_tilted_window_mirrors_and_cylinder_reopen_in_both_hosts(document, tmp_path):
    cli, _ = binaries()
    preview = apply(document, STEPS, action="preview", access=False)
    assert preview["ok"], preview.get("error")
    assert as_json(preview["results"]) == execute_cli([cli, "run"], recipe("preview", STEPS))["results"]
    path = tmp_path / "panel.fm"
    out = tmp_path / "workbench.fm"
    made = execute_cli([cli, "run", "--output", path], recipe("apply", STEPS))
    ids = made["events"][0]["changes"]["created"]
    query = dict(STEPS[-1], targets=[{"id": uid} for uid in ids[:2]])
    expected = made["results"][-1]["items"]
    assert [v and v["distance_m"] for v in expected] == [1.75, None, 2.75]
    assert [v and v["id"] for v in expected] == [ids[0], None, ids[1]]
    back = Document(path)
    try:
        a, b, rail = back.scene.groups
        assert a.mesh is b.mesh and len(a.mesh.faces[0].hole_loops) == 1
        assert items(back, query) == expected
        assert a.xform.determinant() == 1. and b.xform.determinant() == -1.
        assert rail.ext["formo.cylinder.v1"]["segments"] == 64
        igz.save_scene(back.scene, out)
    finally:
        back.close()
    reopened = execute_cli([cli, "run", "--open", out], recipe("query", [query]))
    assert reopened["results"][0]["items"] == expected


@pytest.mark.parametrize("axis,degrees", [("x", 90), ("y", -90), ("z", 450)])
def test_rotate_plugin_batch_world_pivot_reopen_and_replay(document, tmp_path, axis, degrees):
    cli, wall = binaries()
    doc = document
    groups = [
        {"op": "define_material", "name": "青", "rgb": [21, 98, 78]},
        {"op": "box", "as": "p", "size": [1000, 2000, 3000], "origin": [2000, 1000, 3000]},
        {"op": "paint", "target": P, "material": "青"},
        rotate(P, "x", -90), {"op": "make_component", "target": P},
        {"op": "place_instances", "target": P,
         "grid": {"origin": [1000, 0, 1000], "spacing": [3000, 0, 0], "counts": [40, 1, 1]}},
    ]
    r = apply(doc, groups)
    assert r["ok"], r.get("error")
    ids = r["events"][0]["changes"]["created"]
    originals = [g.xform for g in doc.scene.groups]
    assert len(originals) == len(ids) == 41
    mesh = doc.scene.groups[0].mesh
    paint = doc.scene.groups[0].material
    assert all(g.mesh is mesh and np.array_equal(pose(g)[:3, :3], basis("x", -90))
               for g in doc.scene.groups)
    src, out, rebuilt = [tmp_path / (s + ".fm") for s in ("earlier", "native", "after")]
    igz.save_scene(doc.scene, src)
    center = [250, -500, 1250]
    pivot = np.array(center)/1000
    targets = {"filter": {"layer": "Layer 0"}, "expected": len(ids)}
    edit = {"op": "rotate", "axis": axis, "degrees": degrees, "pivot": center}
    cmd = {"op": "edit_objects", "targets": targets, "edit": edit}
    args = {"targets": targets, "axis": axis, "degrees": degrees, "pivot_mm": center}
    transformed = basis(axis, degrees)
    preview = apply(doc, [cmd], action="preview", access=False)
    assert preview["ok"] and [g.xform for g in doc.scene.groups] == originals
    assert apply(doc, [cmd], access=False)["error"]["code"] == "permission"
    native = execute_cli([cli, "run", "--open", src, "--output", out,
                          "--plugin", wall, "--command", TOOL], {"action": "apply", "arguments": args})
    changed = apply(doc, [cmd])
    assert changed["results"] == preview["results"] == native["results"]
    assert changed["events"][0]["changes"] == native["events"][0]["changes"]
    assert changed["events"][0]["changes"]["updated"] == ids
    for g, m in zip(doc.scene.groups, originals, strict=True):
        assert g.mesh is mesh
        old = np.array(m.data()).reshape((4, 4), order="F")
        np.testing.assert_array_equal(pose(g)[:3, :3], transformed @ old[:3, :3])
        np.testing.assert_array_equal(pose(g)[:3, 3], pivot + transformed @ (old[:3, 3]-pivot))
    assert doc.scene.groups[0].material is paint
    igz.save_scene(doc.scene, rebuilt)
    assert json.loads(out.read_bytes()) == json.loads(rebuilt.read_bytes())
    after = [g.xform for g in doc.scene.groups]
    assert doc.history.undo() and all(g.xform is old for g, old in zip(doc.scene.groups, originals))
    assert doc.history.redo() and all(g.xform is new for g, new in zip(doc.scene.groups, after))
    assert all(g.mesh is mesh for g in doc.scene.groups)


@pytest.mark.parametrize("axis,degrees", TILTS)
def test_tilt_cylinder_retains_facets_and_analytic_source(document, axis, degrees):
    ref = {"ref": "round"}
    batch = [_cylinder(768), rotate(ref, axis, degrees), mirror(ref, "z"),
             {"op": "measure", "target": ref}, _step(ref, "analytic_cylinder")]
    result = apply(document, batch)
    assert result["ok"], result.get("error")
    out = result["results"][-1]
    assert out["faces"] == 3 and out["text"].count("CYLINDRICAL_SURFACE") == 1
    g, = document.scene.groups
    t = {"id": g.uid}
    plan = lazy_mesh.plan_of(g.mesh)
    assert plan is not None and plan.nfaces == 770
    echo = apply(document, [_step(t, "analytic_cylinder")], action="query", access=False)
    assert echo["results"] == [out] and lazy_mesh.plan_of(g.mesh) is plan
    assert apply(document, [_step(t)], action="query", access=False)["results"][0]["faces"] == 770
    old = g.xform
    g.ext["formo.cylinder.v1"]["radius"] += .001
    refused = apply(document, [rotate(t, "y", 90), _step(t, "analytic_cylinder")])
    assert refused["error"]["code"] == "surface_source" and g.xform is old


def test_tilt_before_extrusion_and_after_mirror_reuses_the_correct_family(document):
    profile = dict(STEPS[0], **{"as": "p"})
    q = cast(ray(250, -1000, 1000, (0, 1, 0)), ray(2000, -1000, 1500, (0, 1, 0)))
    r = apply(document, [profile, rotate(P, "x", 90), q])
    assert r["ok"] and r["results"][-1]["items"][1] is None
    g, = document.scene.groups
    uid = {"id": g.uid}
    old = g.mesh
    query = dict(q, targets=[uid])
    changed = apply(document, [query, {"op": "extrude", "height": 250, "target": uid}, query,
                               mirror(uid, "y"), query, rotate(uid, "z", 180), query])
    assert changed["ok"], changed.get("error")
    replies = changed["results"]
    assert [replies[i]["items"][0]["distance_m"] for i in (0, 2, 4)] == [1, .75, 1]
    assert all(replies[i]["items"][1] is None for i in (0, 2, 4, 6))
    assert replies[6]["items"][0] is None
    assert items(document, query) == [None, None] and g.mesh is not old
    assert document.history.undo() and g.mesh is old
    assert items(document, query) == as_json(r["results"][-1]["items"])


@pytest.mark.parametrize("bad", ["degrees", "scaled", "off_axis", "range", "precision"])
def test_invalid_last_placement_rolls_back_layers_motion_and_history(document, bad):
    a, b = apply(document, [{"op": "box", "size": [500, 250, 1000]},
                             {"op": "box", "size": [250, 1000, 500]}])["events"][0]["changes"]["created"]
    first, last = document.scene.groups
    targets = [{"id": a}, {"id": b}]
    edit = {"op": "rotate", "axis": "y", "degrees": 90}
    code = "placement"
    if bad == "scaled":
        last.xform.scale(1., 1., 1.0001)
    elif bad == "off_axis":
        last.xform.rotate(89.99, 1., 0., 0.)
    elif bad == "degrees":
        edit["degrees"] = 91
        code = "rotation"
    elif bad == "range":
        edit["pivot"] = [2e12, 0, 0]
        code = "range"
    else:
        edit["pivot"] = [5e11, 0, 0]
        code = "precision"
    left, right = first.xform, last.xform
    before = document.history.state, document.revision
    result = apply(document, [{"op": "define_layer", "name": "tmp"},
                              rotate(targets[0], "x", 90),
                              {"op": "edit_objects", "targets": targets, "edit": edit}])
    assert result["error"]["code"] == code and result["error"]["step"] == 2
    assert result["error"]["item"] == int(bad in ("scaled", "off_axis"))
    assert first.xform is left and last.xform is right
    assert (document.history.state, document.revision) == before
    assert not document.scene.layer("tmp") and not result["events"] and not result["results"]
