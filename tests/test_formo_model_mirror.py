# SPDX-License-Identifier: GPL-3.0-or-later
"""Placement-only reflection. Host matrices are independent of the analytic queries."""
import json
from pathlib import Path

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D

from core import lazy_mesh
from core.group import transformed_mesh
from core.history import mirror_matrix
from core.orient import is_closed, signed_volume
from scripts.formo_workbench import Document
from tests.test_formo_model_api import (  # noqa: F401
    _cylinder, _step, _turn, apply, binaries, document, execute_cli, recipe,
)
from tests.test_formo_model_grid import GRID, positions


def mirror(target, axis, at=None):
    return {"op": "mirror", "target": target, "axis": axis, **({"at": at} if at is not None else {})}


@pytest.mark.parametrize("turn", [0, 90, 180, 270])
@pytest.mark.parametrize("axis", ["x", "y"])
def test_mirror_all_headings_match_existing_flip_and_real_outward_world_faces(document, turn, axis):
    doc = document
    target = {"ref": "wall"}
    r = apply(doc, [
        {"op": "box", "as": "wall", "name": "墙", "origin": [1000, 2000, 500], "size": [4000, 250, 3000]},
        {"op": "make_component", "target": target},
        {"op": "define_material", "name": "灰", "rgb": [75, 86, 99]},
        {"op": "paint", "target": target, "material": "灰"},
        _turn(target, turn), {"op": "instance", "target": target, "origin": [20000, 0, 0]},
    ])
    assert r["ok"], r.get("error")
    g, peer = doc.scene.groups
    mesh, old, other, mat = g.mesh, g.xform, peer.xform, g.material
    local = mesh.capture_state()
    normal = QVector3D(1, 0, 0) if axis == "x" else QVector3D(0, 1, 0)
    expected = mirror_matrix(QVector3D(3, 3, 0), normal) * old
    t = {"id": g.uid}
    steps = [mirror(t, axis, 3000), {"op": "measure", "target": t},
             {"op": "select_faces", "by": "max_x", "target": t}, {"op": "inspect", "target": t}]
    preview = apply(doc, steps, action="preview", access=False)
    assert preview["ok"] and g.xform is old
    result = apply(doc, steps)
    assert result["ok"] and result["results"] == preview["results"]
    assert result["events"][0]["changes"]["updated"] == [g.uid]
    placed, measure, chosen, solid = result["results"]
    assert placed["object"]["mirrored"] and placed["object"]["material"] == "灰"
    assert placed["object"]["prototype_id"] == g.uid
    assert list(g.xform.data()) == list(expected.data())
    world = transformed_mesh(mesh, g.xform)
    assert is_closed(world) and signed_volume(world) == pytest.approx(3.)
    points = [(v.position.x(), v.position.y(), v.position.z()) for v in world.vertices]
    bounds = [[f(p[i] for p in points) for i in range(3)] for f in (min, max)]
    assert [list(p) for p in measure["geometry"]["bounds"]] == bounds
    assert chosen["items"][0]["center"][0] == bounds[1][0]
    assert list(chosen["items"][0]["normal"]) == [1., 0., 0.]
    assert solid["topology"]["volume_m3"] == pytest.approx(3.)
    assert g.mesh is mesh is peer.mesh and g.material is mat and peer.xform is other
    assert mesh.capture_state() == local
    reflected = g.xform
    assert apply(doc, [], action="undo")["ok"] and g.xform is old
    assert apply(doc, [], action="redo")["ok"] and g.xform is reflected
    restored = apply(doc, [mirror(t, axis, 3000)])
    assert "mirrored" not in restored["results"][0]["object"]
    assert list(g.xform.data()) == list(old.data()) and g.mesh is mesh is peer.mesh


@pytest.mark.parametrize("axis,turn", [("x", 0), ("y", 90), ("x", 270), ("y", 180)])
def test_reflected_analytic_cylinder_keeps_segments_and_rejects_damaged_source(document, axis, turn):
    doc = document
    ref = {"ref": "round"}
    add = apply(doc, [_cylinder(769), _turn(ref, turn), mirror(ref, axis, 500),
                      {"op": "measure", "target": ref}, _step(ref, "analytic_cylinder")])
    assert add["ok"], add.get("error")
    group, = doc.scene.groups
    t = {"id": group.uid}
    saved = group.xform
    plan = lazy_mesh.plan_of(group.mesh)
    assert plan is not None and plan.nfaces == 771
    reread = apply(doc, [{"op": "measure", "target": t}, _step(t, "analytic_cylinder")],
                   action="query", access=False)
    assert reread["ok"] and reread["results"] == add["results"][-2:]
    assert reread["results"][1]["faces"] == 3 and lazy_mesh.plan_of(group.mesh) is plan
    group.ext["formo.cylinder.v1"]["height"] = .1
    rev = doc.revision
    bad = apply(doc, [mirror(t, axis), _step(t, "analytic_cylinder")])
    assert bad["error"]["code"] == "surface_source"
    assert group.xform is saved and doc.revision == rev and not bad["events"]


def test_reflected_cut_preserves_opening_face_material_and_signed_volume(document):
    from core import solids
    from tests.test_solid_tools import BLUE, RED, _box

    wall = _box(0, 0, 0, 10, .2, 3, RED, "wall")
    opening = _box(3, -1, 1, 5, 1, 2, BLUE, "window")
    cut, = solids.run(solids.SUBTRACT, [opening, wall])[1]
    cut.xform = QMatrix4x4()
    document.scene.groups.append(cut)
    old = cut.mesh.capture_state()
    t = {"id": cut.uid}
    result = apply(document, [mirror(t, "y", 1000), {"op": "section", "target": t, "z": 1500},
                              {"op": "select_faces", "target": t, "by": "max_y"},
                              {"op": "inspect", "target": t}])
    assert result["ok"], result.get("error")
    _, section, faces, check = result["results"]
    assert section["loops"] == 2 and section["area_m2"] == pytest.approx(1.6)
    front, = faces["items"]
    assert front["holes"] == 1 and front["area_m2"] == pytest.approx(28.)
    assert list(front["normal"]) == pytest.approx([0., 1., 0.])
    assert list(front["center"]) == pytest.approx([5., 2., 1.5])
    assert check["topology"]["volume_m3"] == pytest.approx(5.6)
    assert signed_volume(transformed_mesh(cut.mesh, cut.xform)) == pytest.approx(5.6)
    assert cut.mesh.capture_state() == old
    assert apply(document, [], action="undo")["ok"] and cut.xform.isIdentity()


def test_uniform_reflected_array_and_mixed_batch_never_collapse_different_orientations(document):
    group = {"ref": "unit"}
    create = [{"op": "box", "as": "unit", "size": [200, 350, 2700]},
              {"op": "make_component", "target": group}]
    made = apply(document, create)
    source_id, = made["events"][0]["changes"]["created"]
    t = {"id": source_id}
    original, = document.scene.groups
    assert apply(document, [mirror(t, "y")])["ok"]
    part = {"op": "place_instances", "target": t, "origins": positions()[:250]}
    assert apply(document, [part])["ok"]
    assert all(list(g.xform.data())[:12] == list(original.xform.data())[:12]
               and g.mesh is original.mesh for g in document.scene.groups)
    assert apply(document, [], action="undo")["ok"]
    odd = apply(document, [part, mirror(t, "y"), {**part, "origins": positions()[250:500]}])
    assert odd["ok"], odd.get("error")
    a, *all_parts = document.scene.groups
    assert a.xform.determinant() == 1.
    assert all(g.mesh is a.mesh and g.xform.determinant() == (-1. if i < 250 else 1.)
               for i, g in enumerate(all_parts))
    assert apply(document, [], action="undo")["ok"] and a.xform.determinant() == -1.
    assert apply(document, [], action="redo")["ok"]
    assert all(a is b for a, b in zip(all_parts, document.scene.groups[1:], strict=True))


def test_batch_mirror_rolls_back_late_unsupported_transform_including_resources(document):
    doc = document
    assert apply(doc, [{"op": "box", "as": "p", "size": [200, 400, 3000]},
                       {"op": "make_component", "target": {"ref": "p"}},
                       {"op": "instance", "target": {"ref": "p"}, "origin": [2000, 0, 0]}])["ok"]
    first, last = doc.scene.groups
    last.xform.scale(-1., 2., 1.)
    tx = first.xform, last.xform
    version = doc.history.state, doc.revision
    edit = {"op": "edit_objects", "targets": [{"id": g.uid} for g in doc.scene.groups],
            "edit": {"op": "mirror", "axis": "x", "at": 300}}
    for action in ("validate", "preview", "apply"):
        r = apply(doc, [{"op": "define_layer", "name": "temporary"}, edit], action=action)
        assert (r["error"]["code"], r["error"]["step"], r["error"]["item"]) == ("placement", 1, 1)
        assert not r["results"] and not r["events"] and not doc.scene.layer("temporary")
        assert (doc.history.state, doc.revision) == version
        assert first.xform is tx[0] and last.xform is tx[1]


def test_column_reflection_native_and_wasm_files_match_every_placement_and_workbench(tmp_path):
    cli, guest = binaries()
    root = Path(__file__).resolve().parents[1] / "examples/model"
    source = tmp_path / "grid.fm"
    native = tmp_path / "direct.fm"
    wasm = tmp_path / "guest.fm"
    made = execute_cli([cli, "run", "--output", source],
                       json.loads((root / "column-grid.json").read_text("utf8")))
    ids = made["events"][0]["changes"]["created"]
    batch = json.loads((root / "mirror-columns.json").read_text("utf8"))
    base = [cli, "run", "--open", source]
    args = {"targets": batch["steps"][0]["targets"], "axis": "x", "at_mm": 1000}
    tool = [*base, "--plugin", guest, "--command", "formo.example.mirror_instances"]
    preview = execute_cli(tool, {"action": "preview", "arguments": args})
    a = execute_cli([*base, "--output", native], batch)
    b = execute_cli([*tool, "--output", wasm], {"action": "apply", "arguments": args})
    assert a["results"] == preview["results"] == b["results"]
    assert not preview["events"] and a["events"][0]["changes"] == b["events"][0]["changes"]
    assert a["events"][0]["changes"]["updated"] == ids[1001:1501]
    assert native.read_bytes() == wasm.read_bytes()
    doc = Document(source)
    try:
        before = [g.xform for g in doc.scene.groups]
        changes = apply(doc, batch["steps"])
        assert changes["events"][0]["changes"] == a["events"][0]["changes"]
        mesh = doc.scene.groups[0].mesh
        plan = lazy_mesh.plan_of(mesh)
        assert plan is not None and plan.nfaces == 770
        for i, (g, p) in enumerate(zip(doc.scene.groups, [[0, 0, 0], *positions()], strict=True)):
            affected = 1001 <= i <= 1500
            if affected:
                p[0] = 2000-p[0]
            else:
                assert g.xform is before[i]
            assert g.mesh is mesh and g.uid == ids[i] and g.layer == ("东区" if i else None)
            assert list(g.xform.data()[12:15]) == [n/1000 for n in p]
            assert g.xform.determinant() == (-1. if affected else 1.)
        expected = [list(g.xform.data()) for g in doc.scene.groups]
        assert apply(doc, [], action="undo")["ok"]
        assert all(g.xform is t for g, t in zip(doc.scene.groups, before, strict=True))
        assert apply(doc, [], action="redo")["ok"]
        assert [list(g.xform.data()) for g in doc.scene.groups] == expected
        assert lazy_mesh.plan_of(mesh) is plan
    finally:
        doc.close()
    opened = Document(wasm)
    try:
        assert [list(g.xform.data()) for g in opened.scene.groups] == expected
        assert all(g.mesh is opened.scene.groups[0].mesh for g in opened.scene.groups)
        sample = {"id": ids[1139]}
        query = [{"op": "get", "target": sample}, {"op": "measure", "target": sample},
                 {"op": "inspect", "target": sample}, _step(sample, "analytic_cylinder")]
        r = apply(opened, query, action="query", access=False)
        native_read = execute_cli([cli, "run", "--open", native], recipe("query", query))
        assert r["ok"], r.get("error")
        # STEP adds export metadata. Verify the analytic geometry independently.
        assert json.loads(json.dumps(r["results"][:2])) == native_read["results"][:2]
        for rows in (native_read["results"], r["results"]):
            assert rows[2]["topology"]["watertight"] and rows[2]["topology"]["volume_m3"] > 0.
            assert rows[3]["faces"] == 3 and rows[3]["text"].count("CYLINDRICAL_SURFACE(") == 1
    finally:
        opened.close()


@pytest.mark.parametrize("phase", ["commit", "undo", "redo"])
def test_failed_mirror_publication_preserves_transform_identities_and_history(document, monkeypatch, phase):
    doc = document
    t = {"ref": "post"}
    done = apply(doc, [{"op": "box", "size": [500, 750, 3100], "as": "post"},
                       {"op": "make_component", "target": t},
                       {"op": "place_instances", "target": t, "origins": positions()[:128]}])
    assert done["ok"]
    groups = doc.scene.groups
    edit = [{"op": "edit_objects", "targets": [{"id": g.uid} for g in groups],
             "edit": {"op": "mirror", "axis": "y", "at": 1400}}]
    if phase != "commit":
        assert apply(doc, edit)["ok"]
    if phase == "redo":
        assert apply(doc, [], action="undo")["ok"]
    matrices = [g.xform for g in groups]
    old = (doc.revision, doc.scene.version, doc.history.state, doc.history.undo_stack[:],
           doc.history.redo_stack[:])
    signs = []

    def reject():
        signs.append({g.xform.determinant() for g in groups})
        raise RuntimeError("fail after all transforms were published")

    with monkeypatch.context() as m:
        m.setattr(doc.history, "_rebind_dimensions", reject)
        failure = apply(doc, edit) if phase == "commit" else apply(doc, [], action=phase)
        assert failure["error"]["code"] == ("commit" if phase == "commit" else "document")
    assert signs == [{1. if phase == "undo" else -1.}]
    assert old == (doc.revision, doc.scene.version, doc.history.state, doc.history.undo_stack,
                   doc.history.redo_stack)
    assert all(g.xform is matrix for g, matrix in zip(groups, matrices, strict=True))
    assert not failure["results"] and not failure["events"]
    retried = apply(doc, edit) if phase == "commit" else apply(doc, [], action=phase)
    assert retried["ok"] and {g.xform.determinant() for g in groups} == signs[0]
