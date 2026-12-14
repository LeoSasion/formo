# SPDX-License-Identifier: GPL-3.0-or-later
"""Drawing and editability share layer decisions only within one snapshot."""
from itertools import product

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D

from core.group import Group
from core.layers import Layer
from scripts import formo_workbench as wb


def test_display_state_matches_both_scene_queries_without_selecting_ghosts():
    doc = wb.Document()
    scene = doc.scene
    layer = Layer("object layer")
    scene.layers.append(layer)
    group = Group(name="Locked owner")
    group.layer = layer.name
    scene.groups.append(group)
    face = scene.mesh.add_face([QVector3D(*p) for p in [(0, 0, 0), (2, 0, 0), (1, 1, 0)]])
    face.attrs["layer"] = layer.name
    edge = scene.mesh.edges[0]
    edge.layer = layer.name
    try:
        for visible, locked, hidden, show, group_lock in product((True, False), repeat=5):
            layer.visible, layer.locked = visible, locked
            group.locked, group.hidden = group_lock, hidden
            face.attrs["hidden"] = hidden
            edge.hidden = hidden
            scene.show_hidden_objects = scene.show_hidden_geometry = show
            for entity in (group, face, edge):
                drawn = scene.entity_visible(entity)
                selectable = scene.entity_selectable(entity)
                assert scene.entity_display_state(entity) == (drawn, drawn and selectable)
            if hidden and show and visible and not locked and not group_lock:
                assert scene.entity_selectable(group) and not scene.entity_visible(group)
                assert scene.entity_selectable(face) and not scene.entity_visible(face)
            state = doc.snapshot("layers")
            rows = {row["id"]: row for row in state["objects"]}
            assert rows[group.uid]["hidden"] is hidden
            assert rows[doc.face_ids[face]]["hidden"] is hidden
            assert rows[group.uid]["editable"] == (visible and not hidden and not locked and not group_lock)
            assert rows[doc.face_ids[face]]["editable"] == (visible and not hidden and not locked)
            assert (edge in doc.edge_ids) == (visible and not hidden and not locked)
            assert bool(state["mesh"].get("restore_edges")) == (visible and not locked and hidden)
    finally:
        doc.close()


def test_edit_context_inherits_the_container_layer_and_keeps_soft_seams_separate():
    doc = wb.Document()
    scene = doc.scene
    group = Group(name="Panel")
    layer = Layer("Panel layer")
    scene.layers.append(layer)
    group.layer = layer.name
    scene.groups.append(group)
    group.mesh.add_face([QVector3D(*p) for p in [(0, 0, 0), (3, 0, 0), (0, 2, 0)]])
    scene.begin_group_edit(group)
    scene.layer("Layer 0").visible = False
    try:
        face = scene.mesh.faces[0]
        seam = scene.mesh.edges[0]
        seam.soft = True
        for visible, locked in [(True, False), (True, True), (False, False), (True, False)]:
            layer.visible, layer.locked = visible, locked
            state = doc.snapshot("layers")
            editable = visible and not locked
            assert scene.entity_display_state(face) == (visible, editable)
            assert scene.entity_display_state(seam) == (visible, editable)
            assert not wb.editable_edge(scene, seam)
            assert bool(state["mesh"].get("restore_edges")) == editable
            assert bool(state["mesh"]["face_outlines"]) == editable
            assert len(doc.edge_ids) == (2 if editable else 0)
            assert bool(state["mesh"]["triangles"]) == visible
    finally:
        scene.end_group_edit()
        doc.close()


def test_hidden_similar_instance_does_not_get_editable_prototype_geometry():
    doc = wb.Document()
    scene = doc.scene
    first = Group(name="Window")
    first.mesh.add_face([QVector3D(*p) for p in [(0, 0, 0), (2, 0, 0), (0, 2, 0)]])
    second = Group(mesh=first.mesh, name="Copy")
    for group in (first, second):
        group.component = True
        group.xform = QMatrix4x4()
        scene.groups.append(group)
    second.xform.translate(4, 0, 0)
    try:
        assert set(doc._prototype_candidates()) == {first, second}
        scene.begin_group_edit(first)
        scene.hide_similar_components = True
        assert scene.entity_display_state(second) == (False, False)
        assert second not in doc._prototype_candidates()
        scene.hide_similar_components = False
        assert scene.entity_display_state(second) == (True, True)
    finally:
        if scene.edit_group is not None:
            scene.end_group_edit()
        doc.close()


def test_mesh_target_lookup_keeps_order_and_checks_only_requested_edges(monkeypatch):
    doc = wb.Document()
    scene = doc.scene
    group = Group(name="Panel")
    scene.groups.append(group)
    face = scene.mesh.add_face([QVector3D(), QVector3D(2, 0, 0), QVector3D(1, 1, 0)])
    edge = scene.mesh.edges[0]
    layer = Layer("Detail")
    scene.layers.append(layer)
    edge.layer = layer.name
    try:
        doc.snapshot("s")
        fid, eid = doc.face_ids[face], doc.edge_ids[edge]
        checked = []
        check = wb.editable_edge

        def record(s, e):
            checked.append(e)
            return check(s, e)

        monkeypatch.setattr(wb, "editable_edge", record)
        args = {"ids": [eid, group.uid, eid, fid, group.uid]}
        assert doc._targets(args) == ([edge, group, face], [group])
        assert checked == [edge]
        doc.snapshot("s", metadata_only=True)
        assert doc._entity(fid) is face
        with pytest.raises(ValueError):
            doc._entity(eid)
        with pytest.raises(ValueError):
            doc._entity([])
        for key in ("soft", "hidden"):
            setattr(edge, key, True)
            with pytest.raises(ValueError):
                doc._targets(args, allow_hidden=True, allow_locked=True)
            setattr(edge, key, False)
        layer.locked = True
        with pytest.raises(ValueError):
            doc._targets({"id": eid}, allow_locked=True)
        face.attrs["layer"] = layer.name
        with pytest.raises(ValueError):
            doc._entity(fid)
        assert doc._targets({"id": fid}, allow_locked=True) == ([face], [])
        layer.locked = False
        group.hidden = True
        assert doc._targets(args, allow_hidden=True) == ([edge, group, face], [group])
        with pytest.raises(ValueError):
            doc._targets(args)
        group.hidden = False
        # Group IDs come from the file. Preserve the old resolution order
        # even if one happens to match a generated ID.
        group.uid = fid
        assert doc._entity(fid) is group
        assert doc._targets({"id": fid}) == ([face], [])
        group.uid = eid
        assert doc._targets({"id": eid}) == ([edge], [])
        edge.hidden = True
        assert doc._targets({"id": eid}) == ([group], [group])
    finally:
        doc.close()


def test_mesh_target_lookup_drops_unpublished_ids_across_context_and_undo():
    doc = wb.Document()
    group = Group(name="Panel")
    doc.scene.groups.append(group)
    for mesh in (doc.scene.mesh, group.mesh):
        mesh.add_face([QVector3D(), QVector3D(2, 0, 0), QVector3D(1, 1, 0)])
    try:
        expired = []
        for command in (None, {"op": "enter_group", "id": group.uid},
                        {"op": "leave_group"}):
            if command:
                doc.command(command)
            doc.snapshot("s")
            for old in expired:
                with pytest.raises(ValueError):
                    doc._targets({"id": old})
                with pytest.raises(ValueError):
                    doc._entity(old)
            face, edge = doc.scene.mesh.faces[0], doc.scene.mesh.edges[0]
            fid, eid = doc.face_ids[face], doc.edge_ids[edge]
            assert doc._targets({"ids": [fid, eid]}) == ([face, edge], [])
            expired.extend([fid, eid])
        doc.command({"op": "line", "start": [4, 0, 0], "end": [5, 0, 0]})
        doc.snapshot("s")
        extra = doc.edge_ids[doc.scene.mesh.edges[-1]]
        assert doc._targets({"id": extra})[0] == [doc.scene.mesh.edges[-1]]
        doc.command({"op": "undo"})
        doc.snapshot("s")
        with pytest.raises(ValueError):
            doc._targets({"id": extra})
        doc.command({"op": "redo"})
        doc.snapshot("s")
        new = doc.edge_ids[doc.scene.mesh.edges[-1]]
        assert doc._targets({"id": new})[0] == [doc.scene.mesh.edges[-1]]
        with pytest.raises(ValueError):
            doc._targets({"id": extra})
    finally:
        doc.close()
