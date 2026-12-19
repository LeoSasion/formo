# SPDX-License-Identifier: GPL-3.0-or-later
"""A workbench STL must preserve the bytes of building every group mesh."""
import struct

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core import _native
from core.group import Group
from core.mesh import DeferredMesh
from formats import igz, stl
from scripts import formo_workbench as wb


def _tile(i):
    g = Group(name=f"格 {i}", uid=f"g{i}")
    igz._load_mesh(g.mesh, {"faces": [{"vertices": [
        [i, -0., .875], [i+1., 0., .875], [i+1., 1., 1.], [i, 1., .25]]}]})
    assert type(g.mesh) is DeferredMesh
    return g


def _reply(doc):
    h = object.__new__(wb.WorkbenchHandler)
    h.headers = {"X-Formo-Sync": "3", "X-Formo-Geometry": "prototypes-v1"}
    h.path = "/api/session"
    return wb._snapshot_json(h._versioned(doc, h._document_snapshot(doc, "test")))


def _scene(doc, mode):
    if _native.qt_hypot() is None:
        pytest.skip("closed group snapshots need the Qt projection formula")
    groups = [_tile(i) for i in range(21)]
    s = doc.scene
    s.groups = groups
    tri = [V(3, -1, 0), V(6., -1, 0), V(5, 0, 1)]
    s.mesh.add_face(tri)
    plain = Group(uid="simple")
    plain.mesh.add_face(tri)
    if mode == "nested":
        local = Group(uid="nested")
        local.mesh.add_face(tri)
        local.xform = QMatrix4x4()
        local.xform.translate(.125, 2., 0.)
        plain.children.append(local)
    if mode == "mixed":
        plain.xform = QMatrix4x4()
        plain.xform.translate(.5, 2., 0.)
    groups.insert(3, plain)
    groups[5].hidden = True
    return s


@pytest.mark.parametrize("mode", ["local", "mixed", "nested"])
@pytest.mark.parametrize("unit", ["m", "ft", "mm"])
def test_consecutive_snapshots_keep_file_order_and_stay_deferred(tmp_path, mode, unit):
    doc = wb.Document()
    try:
        s = _scene(doc, mode)
        before = _reply(doc)
        mesh = s.groups[1].mesh
        assert type(mesh) is DeferredMesh
        plan = vars(mesh)["_deferred_plan"]
        drawing = plan.extra["workbench_drawing"]
        state = doc.history.state
        path = tmp_path / "panel.stl"
        stl.save_stl(s, path, unit)
        accepted = path.read_bytes()
        assert struct.unpack_from("<I", accepted, 80)[0] == (43 if mode == "nested" else 42)
        assert before == _reply(doc)
        assert doc.history.state == state
        assert type(mesh) is DeferredMesh
        assert plan.extra["workbench_drawing"] is drawing
        # Make an in-place change without advancing a document revision.
        plan.pos[:, 0] += 3.
        stl.save_stl(s, path, unit)
        changed = path.read_bytes()
        assert changed != accepted
        # Invalidated input must be consumed by the real editable builder.
        assert type(mesh) is not DeferredMesh and "_deferred_plan" not in vars(mesh)
        assert plan.extra["workbench_drawing"] is drawing
        assert drawing.bounds()[0][0] == 1.
        # A custom visibility hook requires the live, editable visitor.
        visible = s.entity_visible
        s.entity_visible = lambda e: visible(e)
        stl.save_stl(s, path, unit)
        assert path.read_bytes() == changed
        assert type(mesh) is not DeferredMesh
    finally:
        doc.close()


def test_edit_after_export_and_undo_reopen_the_same_mesh(tmp_path):
    doc = wb.Document()
    try:
        s = _scene(doc, "local")
        g = s.groups[1]
        _reply(doc)
        path = tmp_path / "first.stl"
        stl.save_stl(s, path)
        assert type(g.mesh) is DeferredMesh
        initial = path.read_bytes()
        doc.command({"op": "enter_group", "id": g.uid})
        _reply(doc)
        assert type(g.mesh) is not DeferredMesh
        # Use an independent triangle to change exported geometry.
        doc.command({"op": "line", "start": [14., -6., 2.], "end": [15., -6., 2.]})
        doc.command({"op": "line", "start": [15., -6., 2.], "end": [15., -5., 2.]})
        doc.command({"op": "line", "start": [15., -5., 2.], "end": [14., -6., 2.]})
        stl.save_stl(s, path)
        edited = path.read_bytes()
        assert edited != initial
        doc.command({"op": "undo"})
        stl.save_stl(s, path)
        assert path.read_bytes() == initial
        doc.command({"op": "redo"})
        stl.save_stl(s, path)
        assert path.read_bytes() == edited
    finally:
        doc.close()


@pytest.mark.parametrize("hook", ["placements", "render_faces"])
def test_application_iterators_are_not_replaced(tmp_path, hook):
    doc = wb.Document()
    try:
        s = _scene(doc, "local")
        _reply(doc)
        setattr(s, hook, lambda: iter(()))
        path = tmp_path / "delegate.stl"
        stl.save_stl(s, path)
        n = struct.unpack_from("<I", path.read_bytes(), 80)[0]
        assert n == (1 if hook == "placements" else 0)
    finally:
        doc.close()


@pytest.mark.parametrize("binary", [False, True])
@pytest.mark.parametrize("mode", ["plain", "holes", "hidden", "mutate"])
def test_workbench_stl_matches_full_igz_read_and_reopen(tmp_path, monkeypatch, binary, mode):
    from core.scene import Scene
    from core.mesh import Mesh
    if _native.qt_hypot() is None:
        pytest.skip("need the platform length kernel")
    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0 if binary else 100_000)
    monkeypatch.setattr(igz, "_BULK_MIN", 1)
    scene = Scene()
    for k in range(7):
        m = Mesh()
        x = float(k * 10)
        inner = [[V(x+1, 1, 0), V(x+1, 2, 0), V(x+2, 2, 0),
                  V(x+2, 1, 0)]] if mode == "holes" else []
        f = m.add_face([V(x, 0, 0), V(x+3, 0, 0), V(x+3, 3, 0), V(x, 3, 0)], inner)
        if mode == "hidden" and k % 2:
            f.attrs["hidden"] = True
        m.add_edge(V(x, 4, 0), V(x, 5, 2))
        scene.groups.append(Group(m, name=f"Part {k}"))
    src = tmp_path / "disks.fm"
    igz.save_scene(scene, src)
    doc = wb.Document(src, src.name)
    try:
        first = _reply(doc)
        g = doc.scene.groups[2]
        if mode == "mutate":
            plan = vars(g.mesh)["_deferred_plan"]
            # All x values differ in double but collapse when stored by Qt.
            plan.pos[:, 0] = 2. ** 27 + plan.pos[:, 0] / 32.
        p = tmp_path / "file.stl"
        stl.save_stl(doc.scene, p, "mm")
        body = p.read_bytes()
        if mode in ("holes", "plain"):
            assert type(g.mesh) is DeferredMesh
            assert _reply(doc) == first
        doc.scene.entity_visible = doc.scene.entity_visible
        stl.save_stl(doc.scene, p, "mm")
        assert p.read_bytes() == body
        assert type(g.mesh) is Mesh
        assert stl.parse_stl(p, scale=.001).faces
        count = struct.unpack_from("<I", body, 80)[0]
        assert count == {"plain": 14, "hidden": 14, "holes": 56, "mutate": 12}[mode]
    finally:
        doc.close()


def test_replaced_builder_is_still_called_before_export(tmp_path):
    doc = wb.Document()
    try:
        s = _scene(doc, "local")
        _reply(doc)
        tile = s.groups[1].mesh
        data = vars(tile)
        original = data["_deferred_build_from_plan"]
        calls = []

        def update(mesh, plan):
            calls.append(mesh)
            original(mesh, plan)
            mesh.faces.clear()

        data["_deferred_build_from_plan"] = update
        p = tmp_path / "changed.stl"
        stl.save_stl(s, p)
        assert calls == [tile]
        assert struct.unpack_from("<I", p.read_bytes(), 80)[0] == 40
    finally:
        doc.close()
