# SPDX-License-Identifier: GPL-3.0-or-later
"""Workbench Follow Me uses Qt paths with no speculative geometry edits."""
import pytest
from PySide6.QtGui import QVector3D as V

from core.group import Group
from core.orient import is_closed
from scripts.formo_workbench import Document
from scripts.workbench_followme import preview


def _scene():
    doc = Document()
    mesh = doc.scene.mesh
    face = mesh.add_face([V(0,0,0), V(1,0,0), V(1,0,1), V(0,0,1)])
    a = mesh.add_edge(V(0,0,0), V(0,4,0))
    b = mesh.add_edge(V(0,4,0), V(4,4,0))
    doc.snapshot("test")
    return doc, doc.face_ids[face], doc.edge_ids[a], doc.edge_ids[b]


@pytest.mark.parametrize("manual", [True, False])
def test_follow_me_preview_and_single_undo_step(manual):
    doc, face, a, b = _scene()
    args = {"op": "follow_me", "id": face, "path": [a, b], "manual": manual}
    state = doc.history.state
    wire = preview(doc, args)
    assert not wire["closed"]
    assert len(wire["loops"]) == 9
    assert doc.history.state == state and len(doc.scene.mesh.faces) == 1
    doc.command(args)
    assert is_closed(doc.scene.mesh)
    doc.command({"op": "undo"})
    assert doc.history.state == state and len(doc.scene.mesh.faces) == 1
    doc.command({"op": "redo"})
    assert is_closed(doc.scene.mesh)


def test_closed_perimeter_and_backtracking():
    doc, face, a, b = _scene()
    wire = preview(doc, {"id": face, "path": [a, b, a], "manual": True})
    assert len(wire["path"]) == 2
    ring = doc.scene.mesh.add_face([V(0,0,0), V(0,4,0), V(4,4,0), V(4,0,0)])
    doc.snapshot("test")
    args = {"op": "follow_me", "id": face, "path": [doc.face_ids[ring]]}
    wire = preview(doc, args)
    assert wire["closed"] and len(wire["path"]) == 4
    doc.command(args)
    assert len(doc.scene.mesh.faces) > 4


def test_invalid_or_hidden_path_is_never_consumed():
    doc, face, a, b = _scene()
    state = doc.history.state
    edge = next(obj for obj, key in doc.edge_ids.items() if key == b)
    edge.hidden = True
    for path in ([], [face], [a, b], ["missing"], [a]*1025):
        args = {"op": "follow_me", "id": face, "path": path}
        with pytest.raises(ValueError):
            preview(doc, args)
        with pytest.raises(ValueError):
            doc.command(args)
    assert doc.history.state == state and len(doc.scene.mesh.faces) == 1


def test_follow_me_is_scoped_to_open_group_and_rejects_other_contexts():
    doc = Document()
    group = Group(name="Trim")
    group.mesh.add_face([V(0, 0, 0), V(1, 0, 0), V(1, 0, 1), V(0, 0, 1)])
    group.mesh.add_edge(V(0, 0, 0), V(0, 3, 0))
    doc.scene.groups.append(group)
    outside = doc.scene.mesh.add_edge(V(10, 0, 0), V(10, 3, 0))
    doc.snapshot("test")
    outer_id = doc.edge_ids[outside]
    doc.command({"op": "enter_group", "id": group.uid})
    doc.snapshot("test")
    profile = next(iter(doc.face_ids.values()))
    path = next(key for e, key in doc.edge_ids.items() if abs(e.a.y() - e.b.y()) > 1)
    with pytest.raises(ValueError):
        preview(doc, {"id": profile, "path": [outer_id]})
    args = {"op": "follow_me", "id": profile, "path": [path]}
    assert len(preview(doc, args)["loops"]) == 5
    doc.command(args)
    assert is_closed(doc.scene.mesh)
    doc.command({"op": "undo"})
    assert len(doc.scene.mesh.faces) == 1


def test_follow_me_batch_error_restores_profile_and_path(monkeypatch):
    doc, face, a, b = _scene()
    try:
        mesh = doc.scene.mesh
        before = (mesh.faces[:], mesh.vertices[:], mesh.edges[:])
        state = doc.history.state
        original = mesh.add_regions

        def interrupted(regions, **kwargs):
            assert kwargs.get("strict") is True
            original(regions, **kwargs)
            assert len(mesh.faces) > 1
            raise RuntimeError("interrupted sweep")

        monkeypatch.setattr(mesh, "add_regions", interrupted)
        with pytest.raises(ValueError, match="interrupted sweep"):
            doc.command({"op": "follow_me", "id": face, "path": [a, b]})
        assert (mesh.faces, mesh.vertices, mesh.edges) == before
        assert doc.history.state == state
        assert not doc.history.undo_stack
    finally:
        doc.close()
