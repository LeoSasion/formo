# SPDX-License-Identifier: GPL-3.0-or-later
"""Qt eraser strokes retain their mode, topology and single undo boundary."""
import pytest
from PySide6.QtGui import QVector3D

from core.group import Group
from core.layers import Layer
from scripts.formo_workbench import DEMO, Document


def _mesh(doc):
    return doc.snapshot("test")["mesh"]


def _segments(doc, curve_ids):
    result = []
    for i, curve in enumerate(curve_ids):
        edge = doc.scene.mesh.add_edge(QVector3D(i, 0, 0), QVector3D(i + 1, 0, 0))
        edge.curve = curve
        result.append(edge)
    _mesh(doc)
    return result


def test_eraser_checks_only_requested_edges_and_rechecks_after_layer_lock(monkeypatch):
    doc = Document()
    try:
        scene = doc.scene
        layer = Layer("Frame")
        scene.layers.append(layer)
        edges = _segments(doc, [None] * 128)
        edges[-1].layer = layer.name
        ids = [doc.edge_ids[edges[i]] for i in (100, -1, 100)]
        checked = []
        display_state = scene.entity_display_state

        def spy(edge):
            checked.append(edge)
            return display_state(edge)

        monkeypatch.setattr(scene, "entity_display_state", spy)
        layer.locked = True
        with pytest.raises(ValueError):
            doc.command(dict(op="erase", mode="hide", ids=ids))
        assert not any(e.hidden for e in edges)
        assert not doc.history.undo_stack
        assert set(checked) == {edges[100], edges[-1]}
        checked.clear()
        layer.locked = False
        doc.command(dict(op="erase", mode="hide", ids=ids))
        assert len(checked) == 2
        assert doc.history.undo_stack[-1].entities == [edges[100], edges[-1]]
    finally:
        doc.close()


def test_eraser_expands_each_curve_at_first_hit_and_preserves_segment_order(monkeypatch):
    doc = Document()
    try:
        edges = _segments(doc, [0, 1, None, 0, 1, 1, 0])
        ids = [doc.edge_ids[edges[i]] for i in (4, 2, 3, 5, 0, 4)]
        locked = Layer("Fixed")
        doc.scene.layers.append(locked)
        locked.locked = True
        edges[1].layer = locked.name
        monkeypatch.setattr(doc.scene.mesh, "curve_edges", lambda _: pytest.fail("per-hit curve scan"))
        doc.command(dict(op="erase", mode="soften", ids=ids))
        assert doc.history.undo_stack[-1].edges == [edges[i] for i in (4, 5, 2, 0, 3, 6)]
        assert not edges[1].soft
        doc.command(dict(op="undo"))
        assert not any(e.soft for e in edges)
        # A topology erasure acts on the whole curve, including its
        # non-pickable members, as long as the requested segment is editable.
        doc.command(dict(op="erase", ids=ids[:1]))
        assert doc.scene.mesh.edges == [edges[i] for i in (0, 2, 3, 6)]
        doc.command(dict(op="undo"))
        assert doc.scene.mesh.edges == edges
    finally:
        doc.close()


def test_eraser_keeps_edge_priority_and_rejects_stale_restore_ids():
    doc = Document()
    try:
        edge, other = _segments(doc, [None, None])
        key = doc.edge_ids[edge]
        group = Group(name="Duplicate")
        group.uid = key
        doc.scene.groups.append(group)
        doc.command(dict(op="erase", mode="hide", ids=[key]))
        assert edge.hidden and not group.hidden
        _mesh(doc)
        seam = doc.restore_edge_ids[edge]
        doc.command(dict(op="erase", mode="restore", ids=[seam]))
        assert not edge.hidden
        other.soft = True
        _mesh(doc)
        assert doc.restore_edge_ids[edge] == seam
        with pytest.raises(ValueError):
            doc.command(dict(op="erase", mode="restore", ids=[doc.restore_edge_ids[other], seam]))
        assert other.soft and len(doc.history.undo_stack) == 2
        doc.command(dict(op="undo"))
        assert edge.hidden and other.soft
    finally:
        doc.close()


@pytest.mark.parametrize("mode,flag", [("hide", "hidden"), ("soften", "soft")])
def test_eraser_modifiers_preserve_curves_and_restore_hidden_seams(mode, flag):
    doc = Document()
    doc.command(dict(op="circle", center=[0, 0, 0], rim=[1, 0, 0], normal=[0, 0, 1]))
    drawing = _mesh(doc)
    doc.command(dict(op="erase", mode=mode, ids=[drawing["edges"][0]["id"]]))
    invisible = _mesh(doc)
    assert not invisible["edges"] and invisible["triangles"]
    assert len(invisible["restore_edges"]) == len(drawing["edges"])
    assert all(getattr(e, flag) for e in doc.scene.mesh.edges)
    assert not doc.edge_ids
    target = invisible["restore_edges"][0]["id"]
    with pytest.raises(ValueError):
        doc.command(dict(op="erase", ids=[target]))
    doc.command(dict(op="erase", mode="restore", ids=[target]))
    assert len(_mesh(doc)["edges"]) == len(drawing["edges"])
    doc.command({"op": "undo"})
    assert not _mesh(doc)["edges"]
    doc.command({"op": "undo"})
    assert len(_mesh(doc)["edges"]) == len(drawing["edges"])
    assert all(not e.soft and not e.hidden for e in doc.scene.mesh.edges)


def test_eraser_hide_stroke_spanning_group_and_loose_edges_is_atomic():
    doc = Document(DEMO)
    doc.command(dict(op="line", start=[100, 0, 0], end=[101, 0, 0]))
    mesh = _mesh(doc)
    edge, = [e["id"] for e in mesh["edges"] if "id" in e]
    group = doc.scene.groups[0]
    for invalid in ("soften", "restore", "unknown"):
        with pytest.raises(ValueError):
            doc.command(dict(op="erase", mode=invalid, ids=[edge, group.uid]))
    assert not group.hidden and not doc.scene.mesh.edges[0].soft
    doc.command(dict(op="erase", mode="hide", ids=[group.uid, edge, edge]))
    assert group.hidden and doc.scene.mesh.edges[0].hidden
    doc.command({"op": "undo"})
    assert not group.hidden and not doc.scene.mesh.edges[0].hidden
    assert len(_mesh(doc)["groups"]) == len(mesh["groups"])


def test_eraser_restore_in_edit_scope_excludes_locked_layers():
    doc = Document(DEMO)
    doc.command(dict(op="enter_group", id=doc.scene.groups[0].uid))
    drawing = _mesh(doc)
    edge = next(e["id"] for e in drawing["edges"] if "id" in e)
    doc.command(dict(op="erase", mode="hide", ids=[edge]))
    seam = _mesh(doc)["restore_edges"][0]
    doc.scene.layers[0].locked = True
    with pytest.raises(ValueError):
        doc.command(dict(op="erase", mode="restore", ids=[seam["id"]]))
    assert not _mesh(doc).get("restore_edges")


def test_eraser_deletes_annotations_only_on_plain_strokes_and_undo_restores_both():
    doc = Document()
    doc.command(dict(op="dimension_add", a=[0, 0, 0], b=[1, 0, 0], at=[0, 1, 0]))
    doc.command(dict(op="label_add", anchor=[0, 0, 0], at=[1, 1, 0], text="Test"))
    drawing = _mesh(doc)
    ids = [drawing[k][0]["id"] for k in ("dimensions", "text_labels")]
    for mode in ("hide", "soften", "restore"):
        with pytest.raises(ValueError):
            doc.command(dict(op="erase", mode=mode, ids=ids))
    doc.command(dict(op="erase", ids=ids))
    assert not doc.scene.dimensions and not doc.scene.text_labels
    doc.command({"op": "undo"})
    assert doc.scene.dimensions and doc.scene.text_labels
    for layer in doc.scene.layers:
        layer.locked = True
    with pytest.raises(ValueError):
        doc.command(dict(op="erase", ids=ids))


def test_eraser_geo_paths_skip_profiles_and_keep_the_same_target_through_undo():
    from georef.geopath import GeoPath

    doc = Document()
    profile = GeoPath([QVector3D(), QVector3D(10, 0, 0)], terrain_uid="terrain")
    doc.scene.geo_paths.append(profile)
    for closed in (True, False):
        points = [{"mode": "local", "values": p} for p in ([0, 0, 0], [2, 0, 0], [2, 3, 0])]
        doc.command(dict(op="site_path", points=points, closed=closed))
    doc.command(dict(op="line", start=[0, 4, 0], end=[4, 4, 0]))
    original = list(doc.scene.geo_paths)
    snapshot = doc.snapshot("test")
    path_a, path_b = snapshot["site"]["eraser_ids"]
    edge = snapshot["mesh"]["edges"][0]["id"]
    for mode in ("hide", "soften", "restore"):
        with pytest.raises(ValueError):
            doc.command(dict(op="erase", mode=mode, ids=[path_a]))
    doc.command(dict(op="erase", ids=[path_a, edge, path_a]))
    assert doc.scene.geo_paths == [profile, original[2]]
    assert not doc.scene.mesh.edges
    assert doc.snapshot("test")["site"]["eraser_ids"] == [path_b]
    with pytest.raises(ValueError):
        doc.command(dict(op="erase", ids=[path_b, path_a]))
    assert doc.scene.geo_paths == [profile, original[2]]
    doc.command(dict(op="undo"))
    assert doc.scene.geo_paths == original and len(doc.scene.mesh.edges) == 1
    doc.command(dict(op="redo"))
    assert doc.scene.geo_paths == [profile, original[2]] and not doc.scene.mesh.edges


def test_eraser_geo_paths_ignore_locked_layers_and_group_edit_scopes():
    doc = Document(DEMO)
    points = [{"mode": "local", "values": p} for p in ([0, 0, 0], [2, 0, 0])]
    doc.command(dict(op="site_path", points=points))
    key, = doc.snapshot("test")["site"]["eraser_ids"]
    doc.scene.layers[0].locked = True
    assert doc.snapshot("test")["site"]["eraser_ids"] == [None]
    with pytest.raises(ValueError):
        doc.command(dict(op="erase", ids=[key]))
    doc.scene.layers[0].locked = False
    doc.command(dict(op="enter_group", id=doc.scene.groups[0].uid))
    assert not doc.snapshot("test")["site"].get("eraser_ids")
    with pytest.raises(ValueError):
        doc.command(dict(op="erase", ids=[key]))
    assert len(doc.scene.geo_paths) == 1
