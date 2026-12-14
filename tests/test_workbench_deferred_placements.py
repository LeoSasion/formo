# SPDX-License-Identifier: GPL-3.0-or-later
"""A read-only placement can use indexed topology until its first edit."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native, layers
from core.group import Group
from core.mesh import DeferredMesh
from core.scene import Scene
from formats import igz
from scripts import formo_workbench as wb


def _file(tmp_path, monkeypatch, *, binary, style="plain"):
    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0 if binary else 100_000)
    monkeypatch.setattr(igz, "_BULK_MIN", 1)
    scene = Scene()
    active, closed = Group(name="Draw"), Group(name="Courtyard")
    active.mesh.add_face([V(), V(3, 0, 0), V(3, 2, 0), V(0, 2, 0)])
    m = closed.mesh
    slab = m.add_face([V(5, 0, 0), V(5, 5, 0), V(12, 5, 0), V(12, 0, 0)],
                      [[V(6, 1, 0), V(11, 1, 0), V(11, 4, 0), V(6, 4, 0)]])
    # A concave wall, a repeated use of its edge, a warped roof and a loose edge.
    m.add_face([V(5, 5, 0), V(5, 0, 0), V(5, 0, 2), V(5, 2, .5), V(5, 5, 2)])
    m.add_face([V(5, 0, 0), V(5, 5, 0), V(4, 1, 1)])
    m.add_face([V(5, 5, 2), V(5, 0, 2), V(10, 0, 2.5), V(10, 5, 2)])
    edge = m.add_edge(V(-1, -1, 0), V(-2, -1, 0))
    if style == "layer":
        scene.layers.append(layers.Layer("Trim", visible=False))
        edge.layer = "Trim"
    elif style == "hidden":
        slab.attrs["hidden"] = True
    elif style == "soft":
        edge.soft, m.edges[1].hidden = True, True
    elif style == "face":
        slab.attrs.update(back={"color": [.1, .7, .5]}, opacity=.25)
    elif style == "paint":
        closed.material = {"color": [.1, .5, .2], "opacity": .5}
    elif style == "locked":
        closed.locked = True
    scene.groups = [active, closed]
    path = tmp_path / "geometry.fm"
    igz.save_scene(scene, path)
    return path


@pytest.mark.parametrize("binary", [False, True])
@pytest.mark.parametrize("style", ["plain", "layer", "hidden", "soft", "face", "paint", "locked", "cold"])
def test_placement_wire_matches_built_faces_and_edges(tmp_path, monkeypatch, binary, style):
    path = _file(tmp_path, monkeypatch, binary=binary, style=style)
    doc = wb.Document(path, path.name)
    if style == "cold":
        monkeypatch.setattr(_native, "qt_hypot", lambda **kwargs: None)
    calibrated = _native.qt_hypot() is not None
    try:
        group = doc.scene.groups[1]
        assert type(group.mesh) is DeferredMesh
        doc.scene.show_hidden_geometry = True
        before = doc.snapshot("read")
        if calibrated and style == "plain":
            assert type(group.mesh) is DeferredMesh
        assert len(group.mesh.faces) == 4
        after = doc.snapshot("read")
        assert before == after
        assert wb._snapshot_json(before) == wb._compact_json(after).encode()
    finally:
        doc.close()


@pytest.mark.parametrize("binary", [False, True])
@pytest.mark.parametrize("mode, strength", [("fade", 0), ("fade", 63), ("hide", 100)])
def test_readonly_plan_survives_open_edit_undo_and_save(tmp_path, monkeypatch, binary, mode, strength):
    path = _file(tmp_path, monkeypatch, binary=binary)
    calibrated = _native.qt_hypot() is not None
    doc = wb.Document(path, path.name)
    try:
        doc.edit_preferences.update(mode=mode, fade_strength=strength)
        active, closed = doc.scene.groups
        first = doc.snapshot("edit")
        if calibrated:
            assert all(type(g.mesh) is DeferredMesh for g in (active, closed))
        saved = tmp_path / "before.fm"
        saved.write_bytes(doc.download())
        doc.command({"op": "enter_group", "id": active.uid})
        entered = doc.snapshot("edit")
        assert len(entered["objects"]) == 1
        assert any(row.get("outside") for row in entered["mesh"]["edges"]) == (mode != "hide")
        if calibrated:
            assert type(closed.mesh) is DeferredMesh
        # Materializing the other group cannot change faded edges or back faces.
        assert len(closed.mesh.faces) == 4
        assert doc.snapshot("edit") == entered
        doc.command({"op": "line", "start": [0, 0, 0], "end": [3, 2, 0]})
        assert len(doc.scene.mesh.faces) == 2
        doc.command({"op": "undo"})
        assert len(doc.scene.mesh.faces) == 1
        doc.command({"op": "redo"})
        assert len(doc.scene.mesh.faces) == 2
        doc.command({"op": "leave_group"})
        edited = doc.snapshot("edit")
        after = tmp_path / "after.fm"
        after.write_bytes(doc.download())
    finally:
        doc.close()

    for target, state in ((saved, first), (after, edited)):
        restored = wb.Document(target, target.name)
        try:
            for group in restored.scene.groups:
                assert group.mesh.faces
            reopened = restored.snapshot("edit")
            assert reopened["objects"] == state["objects"]
            assert reopened["mesh"] == state["mesh"]
        finally:
            restored.close()


def test_native_display_rows_share_only_the_coordinates():
    import numpy as np

    gather = _native.require().workbench_placement_points
    xyz = np.array([[-0., 2., 3.], [1.25, 1e-10, 1e33], [0., 2., 3.]], dtype="f8")
    triangles = np.array([[0, 1, 2], [2, 0, 1]], dtype="i8")
    lines = np.array([[1, 2], [1, 2]], dtype="i8")
    tri, edges = gather(xyz, triangles, lines)
    assert np.asarray(tri).tobytes() == xyz[triangles].tobytes()
    assert np.asarray(edges).tobytes() == xyz[lines].tobytes()
    assert isinstance(tri[0][1], tuple)
    assert tri[0][1] is edges[0][0] is edges[1][0]
    assert edges[0] is not edges[1]
    assert gather(xyz[:0], triangles[:0], lines[:0]) == ([], [])
    for i in (-1, len(xyz), 2**63 - 1):
        with pytest.raises(ValueError, match="invalid placement vertex"):
            gather(xyz, triangles, np.array([[i, 0]], dtype="i8"))
    with pytest.raises(ValueError, match="expected xyz"):
        gather(xyz, lines, triangles)
    padded = np.frombuffer(bytearray(73), dtype="f8", offset=1).reshape(3, 3)
    for invalid in (xyz[:, ::-1], np.asfortranarray(xyz), padded):
        with pytest.raises(ValueError, match="packed, aligned"):
            gather(invalid, triangles, lines)

    assert tri[0][0] is not tri[0][2]
    for wrong_dtype in (np.float64, np.bool_):
        with pytest.raises(TypeError):
            gather(xyz, triangles.astype(wrong_dtype), lines)


@pytest.mark.parametrize("prepare", [False, True])
def test_cached_binary_plan_cannot_bypass_weld_range_check(monkeypatch, prepare):
    from core import lazy_mesh
    from core.mesh import Mesh

    source = Mesh()
    source.add_edge(V(1e16, 0, 0), V(-1e16, 0, 0))
    blobs = {}
    meta = igz._pack_geometry(source, blobs)
    mesh = Mesh()
    igz._load_geometry(mesh, meta, blobs)
    # Another reader can have cached topology before the Workbench sees it.
    assert lazy_mesh.plan_of(mesh) is not None
    assert lazy_mesh.drawing_source(mesh) is None
    if prepare:
        wb._prepare_placement_mesh(mesh)
    monkeypatch.setattr(_native, "qt_hypot", lambda **kwargs: "msvc")
    assert wb._plain_placement(mesh, calibrate=True) is None


def test_deferred_plan_keeps_indices_only_until_first_edit(tmp_path, monkeypatch):
    path = _file(tmp_path, monkeypatch, binary=True)
    if _native.qt_hypot() is None:
        pytest.skip("retaining display indices requires a calibrated Qt projection")
    doc = wb.Document(path, path.name)
    try:
        closed = doc.scene.groups[1]
        before = doc.snapshot("cache")
        plan = closed.mesh.__dict__["_deferred_plan"]
        native = _native.require()
        calls = []
        triangulate = native.triangulate_faces

        def track(*args, **kwargs):
            calls.append(len(args[0]))
            return triangulate(*args, **kwargs)

        monkeypatch.setattr(native, "triangulate_faces", track)
        # Consumers can change their reply without spoiling the next one.
        first = before["mesh"]["triangles"][0]
        first["points"].clear()
        fresh = doc.snapshot("cache")
        assert len(fresh["mesh"]["triangles"][0]["points"]) == 3
        assert not calls and closed.mesh.__dict__["_deferred_plan"] is plan
        doc.command({"op": "enter_group", "id": closed.uid})
        doc.snapshot("cache")
        assert calls and "_deferred_plan" not in doc.scene.mesh.__dict__
    finally:
        doc.close()

@pytest.mark.parametrize("mode", ["fade", "hide"])
@pytest.mark.parametrize("style", ["plain", "hidden", "layer", "soft", "face", "paint", "locked"])
def test_small_json_groups_keep_edit_history_and_wire(tmp_path, monkeypatch, style, mode):
    """An unstyled sequential JSON block should stay indexed until it is edited."""
    path = _file(tmp_path, monkeypatch, binary=False, style=style)
    monkeypatch.setattr(igz, "_BULK_MIN", 1024)
    doc = wb.Document(path, path.name)
    try:
        active, closed = doc.scene.groups
        doc.edit_preferences.update(mode=mode, fade_strength=55)
        assert closed.mesh.__dict__["_deferred_source"]["sequential"]
        calibrated = _native.qt_hypot() is not None
        first = doc.snapshot("edit")
        if style == "plain" and calibrated:
            assert type(closed.mesh) is DeferredMesh
        assert doc.snapshot("edit") == first
        stored = igz._mesh_json(closed.mesh)
        doc.command({"op": "enter_group", "id": active.uid})
        within = doc.snapshot("edit")
        if style == "plain" and calibrated:
            assert type(closed.mesh) is DeferredMesh
        # Opening another group uses these same indices for the background.
        assert len(closed.mesh.faces) == 4
        assert igz._mesh_json(closed.mesh) == stored
        assert doc.snapshot("edit") == within
        doc.command({"op": "line", "start": [0, 0, 0], "end": [3, 2, 0]})
        assert len(active.mesh.faces) == 2
        doc.command({"op": "undo"})
        assert len(active.mesh.faces) == 1
        doc.command({"op": "redo"})
        assert len(active.mesh.faces) == 2
    finally:
        doc.close()

@pytest.mark.parametrize("hypot", ["msvc", "libstdc++", "libc++"])
def test_indexed_placement_uses_ordered_rings_and_the_export_area(hypot):
    import numpy as np

    native = _native.require()
    xyz = np.array([[0., 0., 0.], [4., 0., 0.], [4., 4., 0.], [0., 4., 0.],
                    [1., 1., 0.], [1., 2., 0.], [2., 2., 0.], [2., 1., 0.],
                    [1., 0., 1.e-9], [0., 1., 0.], [0., 1., 1.e-6], [1., 2., .25]])
    corners = np.array([3, 2, 1, 0, 5, 6, 7, 4, 1, 8, 9, 1, 2, 1, 1, 0, 3, 11, 2], dtype="i8")
    sizes = np.array([4, 4, 0, 3, 3, 5], dtype="i8")
    counts = np.array([2, 1, 1, 1, 1], dtype="i8")
    for area in (0., wb._MIN_TRI_AREA, .5, 1.e12):
        rows = native.placement_triangles(xyz, corners, sizes, counts, hypot, area)
        ref, _, _ = native.triangulate_faces(
            xyz[corners].astype("f4"), [0, *sizes.cumsum().tolist()],
            [0, *counts.cumsum().tolist()], True, hypot, probes=False, min_area=area)
        np.testing.assert_array_equal(rows, corners[ref], strict=True)
        assert rows.flags.c_contiguous
    assert native.placement_triangles(
        xyz[:0], corners[:0], sizes[:0], counts[:0], hypot, 0.).shape == (0, 3)
    assert native.placement_triangles(
        xyz[:0], corners[:0], np.zeros(3, dtype="i8"), np.array([1, 2], dtype="i8"),
        hypot, 0.).shape == (0, 3)


def test_indexed_placement_rejects_malformed_arrays():
    import numpy as np

    draw = _native.require().placement_triangles
    xyz = np.eye(3, dtype="f8")
    corners = np.arange(3, dtype="i8")
    sizes, counts = np.array([3], dtype="i8"), np.array([1], dtype="i8")
    for layout in [([-1, 1, 2], [3], [1]), ([3, 1, 2], [3], [1]), ([0], [1, 0], [1]),
                   ([0], [1], [2]), ([0], [1], [0, 1]), ([0], [-1, 2], [2]),
                   ([0], [2**63-1, 2**63-1, 3], [3]), ([0], [1], [2**63-1, 2**63-1, 3])]:
        with pytest.raises(ValueError, match="invalid placement rings"):
            draw(xyz, *(np.asarray(v, dtype="i8") for v in layout), "msvc", 0.)
    for dtype in (bool, np.uint64, np.int32, float, object):
        with pytest.raises(TypeError):
            draw(xyz, corners.astype(dtype), sizes, counts, "msvc", 0.)
    for invalid in [xyz[:, 1:], xyz.T, np.frombuffer(bytearray(73), dtype="f8", offset=1).reshape(3, 3)]:
        with pytest.raises(ValueError, match="packed, aligned"):
            draw(invalid, corners, sizes, counts, "msvc", 0.)
    with pytest.raises(ValueError, match="packed, aligned"):
        draw(xyz, corners[::-1], sizes, counts, "msvc", 0.)
    with pytest.raises(ValueError, match="unknown hypot"):
        draw(xyz, corners, sizes, counts, "other", 0.)
