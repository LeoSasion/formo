# SPDX-License-Identifier: GPL-3.0-or-later
"""Qt eraser strokes retain their mode, topology and single undo boundary."""
import pytest

from scripts.formo_workbench import DEMO, Document


def _mesh(doc):
    return doc.snapshot("test")["mesh"]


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
    from PySide6.QtGui import QVector3D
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
