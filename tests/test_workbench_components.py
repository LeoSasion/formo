# SPDX-License-Identifier: GPL-3.0-or-later
"""Native component definitions are placed through the shared workbench API."""
from urllib.error import HTTPError
from urllib.parse import urlencode

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D

from core.group import Group
from core.layers import Layer
from core.materials import Material
from core.scene import Scene
from formats import igz
from scripts import workbench_components
from scripts.formo_workbench import DEMO, Document
from tests.test_formo_workbench import request_workbench  # noqa: F401

PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"


def test_workbench_make_replace_and_make_unique_keep_geometry_and_history(tmp_path):
    doc = Document()
    first, second = Group(name="Frame"), Group(name="Door")
    for group, width in [(first, 2), (second, 4)]:
        group.mesh.add_face([QVector3D(x, y, 0) for x, y in [
            (0, 0), (width, 0), (width, 1), (0, 1),
        ]])
    doc.scene.groups = [first, second]
    doc.snapshot("test")
    original_mesh = first.mesh
    for group in (first, second):
        doc.command({"op": "component_make", "ids": [group.uid], "name": group.name})
        assert group.is_component()
    assert first.mesh is original_mesh
    matrix = QMatrix4x4()
    matrix.translate(2, 3, 1)
    first.xform = matrix
    before = doc.history.state
    doc.command({"op": "component_replace", "ids": [first.uid], "definition": second.uid, "keep": True})
    assert first.mesh is second.mesh and first.xform == matrix and first.name == "Door"
    assert [group.name for group in doc.scene.kept_components] == ["Frame"]
    assert {first.uid, second.uid} == set(next(
        entry["instances"] for entry in workbench_components.catalog(doc.scene)["document"]
        if entry["name"] == "Door"
    ))
    doc.command({"op": "undo"})
    assert first.mesh is original_mesh and first.name == "Frame"
    assert not doc.scene.kept_components and doc.history.state == before
    doc.command({"op": "redo"})
    assert first.mesh is second.mesh and first.xform == matrix
    saved = tmp_path / "Replaced.igz"
    saved.write_bytes(doc.recovery_download())
    reopened = Document(saved, embedded_only=True).scene
    assert reopened.groups[0].mesh is reopened.groups[1].mesh
    assert [group.name for group in reopened.kept_components] == ["Frame"]
    doc.command({"op": "component_unique", "ids": [first.uid]})
    assert first.mesh is not second.mesh and first.is_component() and first.name == "Door #2"
    doc.command({"op": "undo"})
    assert first.mesh is second.mesh and first.is_component() and first.xform == matrix


def test_workbench_splits_parts_and_uses_shared_cut_list(tmp_path):
    from tests.test_parts import _box

    doc = Document()
    group = Group(name="Twin beams")
    for offset in (0, 3):
        piece = _box(2.4, 0.06, 0.045, at=(offset, 0, 0))
        for face in piece.faces:
            group.mesh.add_face(face.vertices)
    doc.scene.groups.append(group)
    doc.snapshot("test")
    doc.command({"op": "component_split", "ids": [group.uid]})
    report = workbench_components.parts(doc.scene, group.uid)
    assert len(report["rows"]) == 2
    assert report["rows"][0]["size"] == pytest.approx([2.4, 0.06, 0.045])
    assert report["cut"][0]["qty"] == 2
    assert "\n2\t" in report["text_en"] and report["text_zh"].startswith("数量\t零件\t材质")
    first, second = group.children
    doc.command({"op": "outliner_pick_group", "id": first.uid})
    assert doc.scene.edit_group is group and doc.scene.selection == {first}
    doc.command({"op": "component_parts_visible", "id": group.uid, "visible": False})
    assert first.hidden and second.hidden
    doc.command({"op": "undo"})
    assert not first.hidden and not second.hidden
    doc.command({"op": "leave_group"})
    saved = tmp_path / "Cut list.igz"
    saved.write_bytes(doc.recovery_download())
    scene = Document(saved, embedded_only=True).scene
    assert workbench_components.parts(scene, group.uid)["cut"][0]["qty"] == 2
    doc.command({"op": "undo"})
    assert not group.children


def test_pavilion_bench_placement_cancellation_history_and_reopen(request_workbench, tmp_path):
    request = request_workbench
    source = tmp_path / "Courtyard Pavilion copy.igz"
    source.write_bytes(DEMO.read_bytes())
    first = request("/api/session/open?name=Pavilion%20copy.igz", source.read_bytes(),
                    "application/octet-stream")
    route = f"/api/session/{first['session']}"

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    initial = request(route + "/components")
    bench = next(row for row in initial["builtin"] if row["id"] == "banco")
    assert bench == {"id": "banco", "name": "Bench", "name_zh": "长椅",
                     "category": "Outdoor", "category_zh": "户外", "thumbnail": True}
    assert initial["document"] == []
    options = "?source=builtin&id=banco"
    assert request(route + "/component-thumbnail" + options).startswith(PNG_SIGNATURE)
    preview = request(route + "/component-preview" + options)
    assert len(preview["triangles"]) > 1000
    positions = [point for tri in preview["triangles"] for point in tri["points"]]
    for axis in (0, 1):
        coordinates = [pos[axis] for pos in positions]
        assert min(coordinates) == pytest.approx(-max(coordinates), abs=1e-6)
    assert min(p[2] for p in positions) == pytest.approx(0, abs=1e-6)
    # Cancelling a prepared placement needs no write request or history entry.
    assert request(route) == first
    assert not command("undo")["can_redo"]

    with pytest.raises(HTTPError) as invalid:
        command("component_place", source="builtin", id="../banco", point=[1, 1, 0])
    assert invalid.value.code == 400
    invalid.value.close()
    assert request(route) == first

    near = command("component_place", source="builtin", id="banco", point=[2, -4, 0])
    near_id = near["selected"]
    far = command("component_place", source="builtin", id="banco", point=[5, -4, 1])
    far_id = far["selected"]
    assert near_id != far_id and far["can_undo"]
    assert command("undo")["objects"] == near["objects"]
    assert command("redo")["objects"] == far["objects"]

    definitions = request(route + "/components")["document"]
    assert [row["name"] for row in definitions] == ["Bench"]
    doc_options = urlencode({"source": "document", "id": definitions[0]["id"]})
    assert request(route + "/component-thumbnail?" + doc_options).startswith(PNG_SIGNATURE)

    saved = tmp_path / "Pavilion with benches.igz"
    saved.write_bytes(request(route + "/download"))
    model = Scene()
    igz.load_into(model, saved)
    placed = [group for group in model.groups if group.name == "Bench"]
    assert [group.uid for group in placed] == [near_id, far_id]
    assert placed[0].is_component() and placed[0].mesh is placed[1].mesh
    assert len(placed[0].mesh.faces) == 1053
    assert [obj["bounds"][0][2] for obj in far["objects"] if obj["name"] == "Bench"] == [0, 1]

    reopened = request("/api/session/open?name=Benches.igz", saved.read_bytes(),
                       "application/octet-stream")
    route = f"/api/session/{reopened['session']}"
    definition = request(route + "/components")["document"][0]
    command("component_place", source="document", id=definition["id"], point=[8, -4, 0])
    command("component_place", source="builtin", id="banco", point=[11, -4, 0])
    saved.write_bytes(request(route + "/download"))
    model = Scene()
    igz.load_into(model, saved)
    assert len([group for group in model.groups if group.name == "Bench"]) == 4
    assert len({group.mesh for group in model.groups if group.name == "Bench"}) == 1


def test_placing_kept_nested_definition_preserves_the_context_and_edit_history():
    doc = Document()
    scene = doc.scene
    destination = Group(name="Open group")
    parent = Group(name="Saved fixture")
    child = Group(name="Nested panel")
    parent.adopt([child])
    face = child.mesh.add_face([QVector3D(0, 0, 0), QVector3D(2, 0, 0), QVector3D(0, 1, 0)])
    scene.groups.append(destination)
    scene.kept_components.append(parent)
    doc.command({"op": "enter_group", "id": destination.uid})
    doc.component_preview("session", "document", parent.uid)
    assert child.xform is None
    assert not doc.history.undo_stack

    doc.command({"op": "component_place", "source": "document", "id": parent.uid,
                 "point": [3, 4, 1]})
    inserted, = destination.children
    assert scene.edit_group is destination
    assert scene.selection == {inserted}
    assert inserted.is_component()
    assert inserted.mesh is parent.mesh
    assert inserted.children[0].mesh.faces == [face]
    assert child.xform.isIdentity()
    assert len(doc.history.undo_stack) == 1
    assert doc.history.undo() and child.xform is None and not destination.children
    assert doc.history.redo() and destination.children == [inserted] and child.xform.isIdentity()


def test_component_source_assets_are_added_and_reverted_with_insertion(monkeypatch):
    doc = Document()
    group = Group(name="Fixture")
    group.xform = QMatrix4x4()
    material = Material("Inserted finish", (0.4, 0.8, 0.5))
    group.mesh.add_face([QVector3D(0, 0, 0), QVector3D(1, 0, 0), QVector3D(1, 1, 0)])
    group.mesh.faces[0].attrs.update(material.face_attrs(), layer="Inserted layer")
    doc.scene.layers.append(Layer("Existing layer"))
    monkeypatch.setattr(workbench_components, "_definition",
                        lambda *_args: (group, {material.name: material}))
    doc.command({"op": "component_place", "source": "builtin", "id": "fixture",
                 "point": [-3, 4, 1]})
    assert doc.scene.groups == [group]
    assert doc.scene.materials[material.name] is material
    assert [layer.name for layer in doc.scene.layers] == ["Layer 0", "Existing layer", "Inserted layer"]
    assert doc.history.undo()
    assert not doc.scene.groups and not doc.scene.materials
    assert [layer.name for layer in doc.scene.layers] == ["Layer 0", "Existing layer"]
    assert doc.history.redo()
    assert doc.scene.groups == [group]
    assert doc.scene.materials[material.name] is material


def test_confirmed_instance_placements_match_authoritative_geometry_and_history(request_workbench):
    import numpy as np

    request = request_workbench
    state = request("/api/session?sync=2", {"kind": "new"})
    route = "/api/session/" + state["session"]

    def command(op, **args):
        return request(route + "/command?base=" + state["revision"], {"op": op, **args},
                       **{"X-Formo-Sync": "2"})

    def transformed(changed, op, **args):
        nonlocal state
        old = state
        ack = command(op, **args)
        assert ack["placement_only"] and "group_splices" not in ack
        assert ack["mesh"]["triangles"] == ack["mesh"]["edges"] == []
        assert set(ack["mesh"]["instance_placements"]) == set(ack["mesh"]["frames"]) == set(changed)
        assert {obj["id"] for obj in ack["objects"]} == set(changed)
        state = request(route + "?sync=2")
        assert state["revision"] == ack["revision"]
        registry = {obj["id"]: obj for obj in state["objects"]}
        assert all(obj == registry[obj["id"]] for obj in ack["objects"])
        for ident, placement in old["mesh"]["instance_placements"].items():
            absolute = state["mesh"]["instance_placements"][ident]
            if ident not in changed:
                assert placement == absolute
                continue
            assert ack["mesh"]["instance_placements"][ident] == absolute
            matrix = np.reshape(absolute, (4, 4), order="F")
            previous = np.reshape(placement, (4, 4), order="F")
            delta = matrix @ np.linalg.inv(previous)
            for key in ("triangles", "edges"):
                before = [row["points"] for row in old["mesh"][key] if row["object"] == ident]
                actual = [row["points"] for row in state["mesh"][key] if row["object"] == ident]
                expected = np.asarray(before) @ delta[:3, :3].T + delta[:3, 3]
                if key == "triangles" and np.linalg.det(delta[:3, :3]) < 0:
                    expected = expected[:, [0, 2, 1]]
                np.testing.assert_allclose(actual, expected, rtol=1e-5, atol=3e-6)

    state = command("component_place", source="builtin", id="banco", point=[2, -4, 0])
    a = state["selected"]
    assert len(state["mesh"]["triangles"]) > 1000
    assert set(state["mesh"]["instance_placements"]) == {a}
    transformed([a], "move", id=a, delta=[2, -1, 3])
    transformed([a], "undo")
    transformed([a], "redo")
    state = command("component_place", source="builtin", id="banco", point=[7, 2, 0])
    b = state["selected"]
    transformed([a], "rotate", id=a, center=[1, 1, 0], axis=[0, 0, 1], angle_deg=37)
    transformed([b], "scale", id=b, center=[4, 0, 0], factor=[-1.5, 0.5, 1])
    transformed([a, b], "move", ids=[a, b], delta=[-1, 2, 0])
    transformed([a, b], "undo")
    transformed([a, b], "redo")

    v1 = request(route + "/command?base=" + state["revision"], {"op": "undo"})
    assert "placement_only" not in v1 and "instance_placements" not in v1["mesh"]
    assert v1["mesh"]["triangles"] and "instance_placements" not in request(route)["mesh"]
    saved = request(route + "/download")
    state = request(route + "?sync=2")
    empty = command("new")
    assert not empty["mesh"]["instance_placements"]
    reopened = request(route + "/open?name=Benches.igz&sync=2", saved, "application/octet-stream")
    assert reopened["mesh"]["instance_placements"] == state["mesh"]["instance_placements"]
    state = reopened
    state = command("section_place", point=[4, 0, 0], normal=[1, 0, 0])
    clipped = command("move", id=a, delta=[1, 0, 0])
    assert "placement_only" not in clipped and clipped == request(route + "?sync=2")


def test_opening_followers_require_geometry_and_independent_matrix_groups_can_reuse_it():
    from core.history import InsertGroupCommand
    from tests.test_cut_opening_1272 import _wall, _window

    doc = Document()
    _wall(doc.scene.mesh)
    window = _window()
    assert doc.history.execute(InsertGroupCommand(window))
    doc.snapshot("wall")
    doc.command({"op": "move", "id": window.uid, "delta": [0.25, 0, 0]})
    follower = doc.history.undo_stack[-1]
    assert follower._followers
    assert doc.transformed_groups(follower, placements_only=True) is None
    assert doc.transformed_groups(follower) is None

    group = Group(name="Group with a placement")
    group.xform, group.component = QMatrix4x4(), False
    group.mesh.add_face([QVector3D(0, 0, 0), QVector3D(2, 0, 0), QVector3D(0, 1, 0)])
    doc.scene.groups.append(group)
    initial = doc.snapshot("wall")
    doc.command({"op": "move", "id": group.uid, "delta": [1, 0, 0]})
    ids = doc.transformed_groups(doc.history.undo_stack[-1], placements_only=True)
    assert ids == {group.uid}
    reply = doc.snapshot("wall", changed_groups=ids, placement_only=True)
    assert reply["placement_only"] and not reply["mesh"]["triangles"]
    assert tuple(doc.instance_placements[group.uid][12:15]) == (1.0, 0.0, 0.0)
    old, = [tri for tri in initial["mesh"]["triangles"] if tri["object"] == group.uid]
    new, = [tri for tri in doc.snapshot("wall")["mesh"]["triangles"] if tri["object"] == group.uid]
    assert new["points"] == [(x + 1, y, z) for x, y, z in old["points"]]
