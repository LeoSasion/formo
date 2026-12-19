"""The Rust clients share the existing scene, history, and file semantics."""
import json
import subprocess
import sys
import time
from pathlib import Path
from tempfile import TemporaryFile
from urllib.error import HTTPError
from urllib.parse import urlencode
from urllib.request import Request, urlopen

import pytest
from PySide6.QtGui import QImage, QMatrix4x4, QVector3D

from core.group import Group
from core.guide import GuideCircle
from core.orient import is_closed, signed_volume
from core.scene import Scene
from formats import glb, igz

ROOT = Path(__file__).resolve().parents[1]


def test_tab_close_during_icon_download_does_not_send_a_second_response(tmp_path):
    from types import SimpleNamespace
    from unittest.mock import Mock
    from scripts.formo_workbench import WorkbenchHandler

    (tmp_path / "formo.ico").write_bytes(b"icon")
    handler = object.__new__(WorkbenchHandler)
    handler.server = SimpleNamespace(web_dir=tmp_path, origin="http://localhost", public_origin=None)
    handler.command, handler.path, handler.headers = "GET", "/formo.ico", {"Host": "localhost"}
    handler._headers = Mock()
    handler.wfile = Mock()
    handler.wfile.write.side_effect = ConnectionAbortedError()
    handler.log_error = Mock()
    handler._dispatch()
    handler.wfile.write.assert_called_once_with(b"icon")
    handler.log_error.assert_not_called()


@pytest.mark.parametrize("calibrate", [False, True])
def test_placement_batch_matches_exported_corners_and_slivers(monkeypatch, calibrate):
    from core import _native
    from core.mesh import Face, Vertex
    from formats.meshexport import export_triangles
    from scripts.formo_workbench import placement_triangles

    def ring(*points):
        return [Vertex(QVector3D(*p)) for p in points]

    outer = ring((0, 0, 0), (0, 4, 0), (6, 4, 0), (6, 0, 0))
    hole = ring((1, 1, 0), (3, 1, 0), (3, 3, 0), (1, 3, 0))
    faces = [Face(outer, [hole]), Face(list(reversed(outer)), [list(reversed(hole))]),
             Face(ring((0, 0, 0), (3, 0, 0), (2, 1, 0.04), (3, 2, 0), (0, 2, 0))),
             Face(ring((0, 0, 0), (2, 0, 0), (4, 0, 0))),
             Face(ring((0, 0, 0), (1, 0, 0), (2, 1.998e-9, 0))),
             Face(ring((0, 0, 0), (1, 0, 0), (2, 2.002e-9, 0)))]
    monkeypatch.setattr(_native, "_hypot", _native._UNSET)
    actual = placement_triangles(faces, calibrate=calibrate)
    assert (_native._hypot is _native._UNSET) == (not calibrate)
    assert list(actual) == faces
    for face in faces:
        assert actual[face] == list(export_triangles(face))


def test_group_snapshots_keep_two_sided_uvs_and_materials_across_history(tmp_path, monkeypatch):
    from formats.meshexport import export_triangles
    from scripts import formo_workbench as wb

    texture = tmp_path / "tile.png"
    image = QImage(2, 2, QImage.Format.Format_RGB32)
    image.fill(0xff3163ad)
    assert image.save(str(texture))
    doc = wb.Document()
    group = Group(name="Tile")
    face = group.mesh.add_face([QVector3D(*p) for p in
                                [(0, 0, 0), (3, 0, 0), (3, 2, 0), (1, 1, 0), (0, 2, 0)]])
    face.attrs.update(color=[0.25, 0.4, 0.82], texture={"path": str(texture), "sw": 2, "sh": 1},
                      back={"color": [0.12, 0.28, 0.76], "opacity": 0.45,
                            "texture": {"path": str(texture), "sw": 1, "sh": 3}})
    group.xform = QMatrix4x4()
    mirrored = Group(mesh=group.mesh, name="Mirrored tile")
    mirrored.xform = QMatrix4x4()
    mirrored.xform.scale(-1, 1, 1)
    doc.scene.groups.extend([group, mirrored])

    def check(groups=None):
        actual = doc.snapshot("tile", changed_groups=groups)
        with monkeypatch.context() as context:
            context.setattr(wb, "placement_triangles",
                            lambda faces, **_: {f: list(export_triangles(f)) for f in faces})
            expected = doc.snapshot("tile", changed_groups=groups)
        assert actual == expected
        for tri in actual["mesh"]["triangles"]:
            assert tri["uv"] != tri["back"]["uv"]
            assert tri["material_rgba"] != tri["back"]["material_rgba"]
        return actual

    check()
    for command in [{"op": "rotate", "id": mirrored.uid, "angle_deg": 35,
                     "axis": [0, 1, 0], "center": [0, 0, 0]}, {"op": "undo"}, {"op": "redo"}]:
        doc.command(command)
        assert check({mirrored.uid})["group_splices"]
        check()


@pytest.mark.parametrize(("warp", "section"), [(False, False), (True, False), (False, True)])
def test_copy_preview_wire_preserves_shared_loose_face_incidence(warp, section):
    from core.section import SectionPlane
    from scripts.formo_workbench import Document

    doc = Document()
    a, b = QVector3D(-1, 0, 0), QVector3D(1, 0, 0)
    first = doc.scene.mesh.add_face([a, b, QVector3D(1, 1, int(warp)), QVector3D(-1, 1, 0)])
    second = doc.scene.mesh.add_face([b, a, QVector3D(-1, -1, int(warp)), QVector3D(1, -1, 0)])
    if section:
        doc.scene.section_planes = [SectionPlane(QVector3D(), QVector3D(1, 0, 0), active=True)]
    scene = doc.snapshot("copy-edge")["mesh"]
    shared = next(e for e in doc.scene.mesh.edges if first in e.faces and second in e.faces)
    wire = next(e for e in scene["edges"] if e.get("id") == doc.edge_ids[shared])
    owners = {doc.face_ids[first], doc.face_ids[second]}
    if warp or section:
        assert set(wire["copy_faces"]) == owners - {wire["object"]}
    else:
        assert "copy_faces" not in wire
        assert {outline["object"] for outline in scene["face_outlines"]} == owners
    if section:
        assert not all(wire["caps"])


@pytest.mark.parametrize("affect", ["edges", "vertices"])
def test_workbench_bevel_previews_undoes_and_round_trips(request_workbench, tmp_path, affect):
    request = request_workbench
    route = "/api/session/" + request("/api/session", {})["session"]

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    command("new")
    rect = command("rectangle", start=[0, 0, 0], end=[2, 2, 0])
    box = command("extrude", id=rect["selected"], height=2)
    original = command("enter_group", id=box["selected"])
    edge = next(edge for edge in original["mesh"]["edges"]
                if edge.get("id") and all(point[2] == 2 for point in edge["points"]))
    settings = {
        "targets": [{"id": edge["id"], "end": None if affect == "edges" else 0}],
        "affect": affect, "amount": "100 mm", "measure": "radius", "segments": 8,
        "profile": 0.5, "corners": "round",
        "shape": [[1, 0, False], [0.65, 0.75, True], [0, 1, False]]
                 if affect == "edges" else None,
    }
    preview = request(route + "/bevel-preview", settings)
    assert preview["error"] is None
    assert preview["loops"]
    assert preview["section"][0] == [1, 0] and preview["section"][-1] == pytest.approx([0, 1])
    assert request(route) == original
    rejected = request(route + "/bevel-preview", {**settings, "amount": "0 mm"})
    assert rejected["error"] and not rejected["loops"]
    result = command("bevel", **settings)
    assert len(result["mesh"]["triangles"]) > len(original["mesh"]["triangles"])
    assert len(command("undo")["mesh"]["triangles"]) == len(original["mesh"]["triangles"])
    assert len(command("redo")["mesh"]["triangles"]) == len(result["mesh"]["triangles"])
    saved = tmp_path / "Bevelled.igz"
    saved.write_bytes(request(route + "/download"))
    reopened = Scene()
    igz.load_into(reopened, saved)
    mesh = reopened.groups[0].mesh
    assert is_closed(mesh)
    assert 7.9 < abs(signed_volume(mesh)) < 8


def test_workbench_camera_lens_round_trips_in_qt_igz_format(request_workbench, tmp_path):
    request = request_workbench
    original = request("/api/session", {})
    route = "/api/session/" + original["session"]
    lens = {"frame_aspect": 16 / 9, "shift_x": -0.13, "shift_y": 0.25,
            "roll_deg": 7.0, "clip_near": 0.03, "clip_far": 82.5, "sensor": [23.6, 15.6]}
    pose = {**original["views"][0]["camera"], **lens, "two_point": True}
    added = request(route + "/command", {"op": "scene_add", "name": "Camera lens", "camera": pose})
    saved_view = next(view for view in added["views"] if view["name"] == "Camera lens")
    assert saved_view["camera"] == {**pose, "target": pytest.approx(pose["target"])}
    saved = tmp_path / "Camera lens.igz"
    saved.write_bytes(request(route + "/download?" + urlencode({"camera": json.dumps(pose)})))
    qt = Scene()
    igz.load_into(qt, saved)
    assert qt.camera_home["two_point"]
    assert qt.camera_home["lens"] == lens
    assert qt.saved_views[-1].lens == lens
    opened = request(route + "/open?name=Camera%20lens.igz", saved.read_bytes(), "application/octet-stream")
    assert opened["mesh"]["camera_home"] == pose
    assert next(view["camera"] for view in opened["views"] if view["name"] == "Camera lens") == {
        **pose, "target": pytest.approx(pose["target"])}


def test_workbench_glb_reopens_pavilion_geometry_and_embedded_materials(request_workbench,
                                                                        tmp_path):
    request = request_workbench
    route = "/api/session/" + request("/api/session", {})["session"]
    fixture = Scene()
    igz.load_into(fixture, ROOT / "qa/foldline/Courtyard Pavilion.igz")
    canopy = next(group for group in fixture.groups if group.name == "Canopy")
    ash = fixture.materials["Ash"]
    image = QImage(4, 4, QImage.Format.Format_RGB32)
    image.fill(0xff9c6b4b)
    texture = tmp_path / "ash-test.png"
    assert image.save(str(texture))
    ash.texture = {"path": str(texture), "sw": 0.6, "sh": 0.6}
    canopy.material = ash.face_attrs()
    source = tmp_path / "Courtyard Pavilion copy.igz"
    igz.save_scene(fixture, source)
    texture.unlink()  # the workbench can only export the uploaded IGZ's embedded copy
    opened = request(route + "/open?name=Courtyard%20Pavilion%20copy.igz",
                     source.read_bytes(), "application/octet-stream")
    canopy_state = next(obj for obj in opened["objects"] if obj["name"] == "Canopy")

    def export(name, ids, materials=True, textures=True):
        path = tmp_path / name
        path.write_bytes(request(route + "/export-glb", {
            "ids": ids, "materials": materials, "textures": textures}))
        back = Scene()
        glb.load_glb(back, path)
        wire, _ = glb.parse_container(path)
        return back, wire

    whole, wire = export("Pavilion.glb", None)
    assert [node["name"] for node in wire["nodes"]] == [
        "Base", "Walls", "Glazing", "Canopy"]
    for actual, expected in zip(whole.bounds(), fixture.bounds()):
        assert actual.toTuple() == pytest.approx(expected.toTuple())
    assert any(mat.get("alphaMode") == "BLEND" for mat in wire["materials"])
    assert wire["images"][0]["mimeType"] == "image/png"
    assert "uri" not in wire["images"][0]

    ids = [canopy_state["id"]]
    chosen, wire = export("Canopy.glb", ids)
    assert [node["name"] for node in wire["nodes"]] == ["Canopy"]
    assert [mat["name"] for mat in wire["materials"]] == ["Ash"]
    assert any(face.attrs.get("texture") for face in chosen.groups[0].mesh.faces)
    for actual, expected in zip(chosen.bounds(), canopy_state["bounds"]):
        assert actual.toTuple() == pytest.approx(expected)

    neutral, wire = export("Canopy unpainted.glb", ids, materials=False, textures=False)
    assert wire["materials"] == [{"doubleSided": True,
                                 "pbrMetallicRoughness": {"metallicFactor": 0.0,
                                                          "roughnessFactor": 1.0}}]
    assert "images" not in wire and "textures" not in wire
    for actual, expected in zip(neutral.bounds(), chosen.bounds()):
        assert actual.toTuple() == pytest.approx(expected.toTuple())


def test_workbench_glb_selection_uses_world_coordinates_without_leaving_edit(request_workbench,
                                                                             tmp_path):
    request = request_workbench
    route = "/api/session/" + request("/api/session", {})["session"]

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    fixture = Scene()
    parent = Group(name="Parent")
    parent.material = {"color": [0.1, 0.5, 0.8], "mat": "Blue"}
    child = Group(name="Child")
    parent.adopt([child])
    fixture.groups.append(parent)
    parent.xform = QMatrix4x4()
    parent.xform.translate(10, 3, 0)
    child.xform = QMatrix4x4()
    child.xform.translate(2, 0, 0)
    child.mesh.add_face([QVector3D(0, 0, 0), QVector3D(1, 0, 0), QVector3D(0, 1, 0)])
    source = tmp_path / "Transformed groups.igz"
    igz.save_scene(fixture, source)
    request(route + "/open?name=Groups.igz", source.read_bytes(), "application/octet-stream")
    command("enter_group", id=parent.uid)
    inside = command("enter_group", id=child.uid)
    face = inside["objects"][0]["id"]
    moved = command("move", id=face, delta=[0, 0, 1])
    path = tmp_path / "Selected face.glb"
    path.write_bytes(request(route + "/export-glb", {"ids": [face]}))
    back = Scene()
    glb.load_glb(back, path)
    wire, _ = glb.parse_container(path)
    assert [mat["name"] for mat in wire["materials"]] == ["Blue"]
    assert [point.toTuple() for point in back.bounds()] == [(12, 3, 1), (13, 4, 1)]
    assert request(route) == moved
    assert command("undo")["objects"] == inside["objects"]


def test_workbench_layers_and_scenes_survive_history_and_igz(request_workbench, tmp_path):
    request = request_workbench
    demo = request("/api/session", {})
    route = "/api/session/" + demo["session"]

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    canopy = next(obj["id"] for obj in demo["objects"] if obj["name"] == "Canopy")

    def object_from(state):
        return next(obj for obj in state["objects"] if obj["id"] == canopy)

    default_layer, = demo["layers"]
    assert default_layer["name"] == "Layer 0" and default_layer["visible"]
    assert not default_layer["locked"] and not default_layer["custom_color"]
    assert [v["name"] for v in demo["views"]] == ["Perspective", "Ground Floor", "Elevation"]
    command("layer_add", name="Roof")
    color = [47, 96, 149, 115]
    assert command("layer_color", layer="Roof", rgba=color)["layers"][1]["rgba"] == color
    assert not command("undo")["layers"][1]["custom_color"]
    assert command("redo")["layers"][1]["custom_color"]
    assert command("layer_active", layer="Roof")["active_layer"] == "Roof"
    assert object_from(command("object_layer", ids=[canopy], layer="Roof"))["layer"] == "Roof"
    assert not object_from(command("layer_lock", layer="Roof", locked=True))["editable"]
    assert object_from(command("undo"))["editable"]
    command("object_rename", id=canopy, name="Roof overhang")
    assert object_from(command("object_hide", id=canopy))["hidden"]
    assert not object_from(command("object_show", id=canopy))["hidden"]
    assert object_from(command("object_lock", id=canopy))["locked"]
    assert not object_from(command("object_unlock", id=canopy))["locked"]
    command("layer_visible", layer="Roof", visible=False)
    added = command("scene_add", name="Roof off", camera=demo["views"][1]["camera"])
    scene_id = added["current_view"]
    command("layer_rename", layer="Roof", name="Canopy details")
    assert object_from(command("undo"))["layer"] == "Roof"
    assert object_from(command("redo"))["layer"] == "Canopy details"
    assert command("scene_show", id=demo["views"][0]["id"])["layers"][1]["visible"]
    assert not command("scene_show", id=scene_id)["layers"][1]["visible"]
    command("scene_update", id=scene_id, camera=demo["views"][2]["camera"])
    command("scene_rename", id=scene_id, name="Canopy elevation")
    assert command("scene_move", id=scene_id, index=0)["views"][0]["id"] == scene_id
    assert len(command("scene_delete", id=scene_id)["views"]) == 3
    assert command("undo")["views"][0]["id"] == scene_id

    saved = tmp_path / "Workbench copy.igz"
    saved.write_bytes(request(route + "/download"))
    model = Scene()
    igz.load_into(model, saved)
    assert model.saved_views[0].name == "Canopy elevation"
    assert not model.saved_views[0].perspective
    assert model.saved_views[0].hidden_layers == ["Canopy details"]
    assert next(g for g in model.groups if g.uid == canopy).layer == "Canopy details"
    reopened = request(route + "/open?name=copy.igz", saved.read_bytes(), "application/octet-stream")
    expected_camera = demo["views"][2]["camera"]
    assert reopened["views"][0]["camera"]["target"] == pytest.approx(expected_camera["target"])
    assert {**reopened["views"][0]["camera"], "target": expected_camera["target"]} == expected_camera
    assert reopened["layers"][1]["name"] == "Canopy details"
    assert reopened["layers"][1]["rgba"] == color
    assert not object_from(reopened)["editable"]


def test_workbench_outliner_reparents_and_selects_nested_groups_without_moving_geometry(tmp_path):
    from core.outliner import world_matrix
    from scripts.formo_workbench import DEMO, Document

    doc = Document(DEMO)
    rows = {row["name"]: row for row in doc.snapshot("test")["outliner_groups"]}
    assert [rows[name]["material"] for name in ("Walls", "Glazing", "Canopy")] == [
        "Stone", "Glass", "Ash",
    ]
    walls, glazing, canopy = (rows[name]["id"] for name in ("Walls", "Glazing", "Canopy"))

    def matrix(document, uid):
        scene = document.scene
        return (world_matrix(scene.groups, scene.groups_by_uid()[uid]) or QMatrix4x4()).data()

    before = [matrix(doc, uid) for uid in (glazing, canopy)]
    doc.command({"op": "object_hide", "id": walls})
    hidden_target = doc.history.state
    with pytest.raises(ValueError, match="destination"):
        doc.command({"op": "group_reparent", "ids": [canopy], "parent": walls})
    assert doc.history.state == hidden_target and doc.scene.edit_group is None
    doc.command({"op": "undo"})
    doc.command({"op": "object_hide", "ids": [walls, glazing, canopy]})
    assert {row["name"] for row in doc.snapshot("test")["outliner_groups"] if row["hidden"]} == {
        "Walls", "Glazing", "Canopy",
    }
    doc.command({"op": "object_show", "ids": [walls, glazing, canopy]})
    depth = len(doc.history.undo_stack)
    doc.command({"op": "group_reparent", "ids": [glazing, canopy], "parent": walls})
    assert len(doc.history.undo_stack) == depth + 1
    dropped = doc.snapshot("test")
    assert dropped["edit_path"] == ["Walls"]
    assert set(dropped["selection"]) == {glazing, canopy}
    assert set(dropped["outliner_selection"]) == {glazing, canopy}
    for uid, original in zip((glazing, canopy), before):
        assert matrix(doc, uid) == pytest.approx(original, abs=1e-6)
    with pytest.raises(ValueError, match="cannot go inside"):
        doc.command({"op": "group_reparent", "ids": [walls], "parent": canopy})
    assert len(doc.history.undo_stack) == depth + 1
    doc.command({"op": "undo"})
    assert set(g.uid for g in doc.scene.groups) >= {walls, glazing, canopy}
    undone = doc.snapshot("test")
    assert not undone["edit_path"]
    assert set(undone["outliner_selection"]) == {glazing, canopy}
    doc.command({"op": "redo"})
    redone = doc.snapshot("test")
    assert redone["edit_path"] == ["Walls"]
    assert set(redone["outliner_selection"]) == {glazing, canopy}
    assert redone["history_state"] == dropped["history_state"]
    doc.command({"op": "group_reparent", "ids": [glazing, canopy], "parent": None})
    at_root = doc.snapshot("test")
    assert not at_root["edit_path"]
    assert set(at_root["outliner_selection"]) == {glazing, canopy}
    doc.command({"op": "undo"})
    assert doc.snapshot("test")["history_state"] == dropped["history_state"]
    doc.command({"op": "outliner_pick_group", "id": canopy})
    selected = doc.snapshot("test")
    assert selected["edit_path"] == ["Walls"]
    assert selected["selection"] == [canopy]
    assert len(doc.history.undo_stack) == depth + 1
    doc.command({"op": "outliner_pick_group", "id": walls})
    assert doc.snapshot("test")["selection"] == [walls] and doc.scene.edit_group is None
    saved = tmp_path / "Outliner.igz"
    saved.write_bytes(doc.recovery_download())
    reopened = Document(saved, embedded_only=True)
    rows = {row["id"]: row for row in reopened.snapshot("test")["outliner_groups"]}
    for uid, original in zip((glazing, canopy), before):
        assert rows[uid]["parent"] == walls
        assert matrix(reopened, uid) == pytest.approx(original, abs=1e-6)


def test_workbench_scene_folders_use_qt_tree_order_and_history(tmp_path):
    from core import scene_folders
    from scripts.formo_workbench import DEMO, Document

    source = tmp_path / "Pavilion scene folders.igz"
    source.write_bytes(DEMO.read_bytes())
    doc = Document(source)

    def snapshot():
        return doc.snapshot("test", metadata_only=True)

    def command(op, **args):
        doc.command({"op": op, **args})
        return snapshot()

    original = doc.snapshot("test")
    views = {view["name"]: view for view in original["views"]}
    ground = views["Ground Floor"]["id"]
    elevation = views["Elevation"]["id"]
    command("scene_folder_add", name="Drawing set")
    command("scene_folder_add", name="Elevations", parent="Drawing set")
    moved = command("scene_tree_move", id=elevation, parent="Elevations")
    assert [view["name"] for view in moved["views"]] == ["Elevation", "Perspective", "Ground Floor"]
    assert moved["views"][0]["folder"] == "Elevations"
    assert moved["scene_folders"] == [{"name": "Drawing set", "parent": None},
                                     {"name": "Elevations", "parent": "Drawing set"}]
    assert scene_folders.tree_order(doc.scene) == doc.scene.saved_views

    just_before_cycle = doc.history.state
    with pytest.raises(ValueError, match="ancestor"):
        command("scene_tree_move", folder="Drawing set", parent="Elevations")
    assert doc.history.state == just_before_cycle
    command("scene_folder_rename", folder="Drawing set", name="Presentation set")
    command("scene_move", id=ground, index=0)
    assert [(view["name"], view["folder"]) for view in snapshot()["views"]][:2] == [
        ("Ground Floor", "Elevations"), ("Elevation", "Elevations"),
    ]
    created = command("scene_add", name="Detail", folder="Elevations", camera=views["Elevation"]["camera"])
    assert [view["name"] for view in created["views"]] == ["Ground Floor", "Elevation", "Detail", "Perspective"]
    removed = command("scene_folder_delete", folder="Elevations")
    assert removed["scene_folders"] == [{"name": "Presentation set", "parent": None}]
    assert [view["folder"] for view in removed["views"]] == ["Presentation set"] * 3 + [None]
    assert command("undo")["scene_folders"] == created["scene_folders"]
    assert command("redo")["scene_folders"] == removed["scene_folders"]
    assert command("undo")["views"] == created["views"]

    saved = tmp_path / "Pavilion scene folders saved.igz"
    saved.write_bytes(doc.recovery_download())
    qt_scene = Scene()
    igz.load_into(qt_scene, saved)
    assert scene_folders.subfolders(qt_scene, "Presentation set") == ["Elevations"]
    assert [view.name for view in scene_folders.scenes_in(qt_scene, "Elevations")] == [
        "Ground Floor", "Elevation", "Detail",
    ]
    reopened = Document(saved, embedded_only=True).snapshot("test")
    assert reopened["scene_folders"] == created["scene_folders"]
    assert [(view["name"], view["folder"]) for view in reopened["views"]] == [
        (view["name"], view["folder"]) for view in created["views"]
    ]


def test_workbench_composition_guides_round_trip_with_qt_camera(tmp_path):
    from scripts.formo_workbench import DEMO, Document, camera_home

    doc = Document(DEMO)
    first = doc.snapshot("test")["views"][0]
    camera = {**first["camera"], "composition_guide": "spiral", "composition_turn": 5}
    doc.command({"op": "scene_update", "id": first["id"], "camera": camera})
    assert doc.scene.saved_views[0].lens["composition_guide"] == "spiral"
    assert doc.scene.saved_views[0].lens["composition_turn"] == 5
    guide = doc.snapshot("test", metadata_only=True)["views"][0]["camera"]
    assert guide["composition_guide"] == "spiral" and guide["composition_turn"] == 5
    doc.command({"op": "undo"})
    assert doc.snapshot("test", metadata_only=True)["views"][0]["camera"] == first["camera"]
    doc.command({"op": "redo"})
    assert doc.snapshot("test", metadata_only=True)["views"][0]["camera"] == guide
    assert doc.animation_plan({"view": first["id"], "camera": camera})["frames"][-1]["camera"]["composition_turn"] == 5

    saved = tmp_path / "Composition.igz"
    saved.write_bytes(doc.download(camera))
    qt_scene = Scene()
    igz.load_into(qt_scene, saved)
    assert qt_scene.camera_home["lens"]["composition_guide"] == "spiral"
    assert qt_scene.saved_views[0].lens["composition_guide"] == "spiral"
    assert Document(saved, embedded_only=True).snapshot("test")["views"][0]["camera"] == guide
    invalid = camera_home({**camera, "composition_guide": "unknown", "composition_turn": 99})
    assert "composition_guide" not in invalid and "composition_turn" not in invalid


def test_workbench_batch_rename_is_atomic_and_round_trips_igz(tmp_path):
    from scripts.formo_workbench import DEMO, Document

    source = tmp_path / "Pavilion input.igz"
    source.write_bytes(DEMO.read_bytes())
    doc = Document(source)
    initial = doc.snapshot("test")
    ids = {row["name"]: row["id"] for row in initial["outliner_groups"]}
    marks = {ids["Walls"]: "P-01", ids["Glazing"]: "P-02", ids["Canopy"]: "P-03"}
    for invalid in ({**marks, ids["Canopy"]: " "}, {**marks, "missing": "P-04"}):
        with pytest.raises(ValueError):
            doc.command({"op": "object_batch_rename", "names": invalid})
        assert doc.history.state == initial["history_state"]
        assert doc.snapshot("test")["outliner_groups"] == initial["outliner_groups"]

    doc.command({"op": "object_batch_rename", "names": marks})
    edited = doc.snapshot("test")
    assert len(doc.history.undo_stack) == 1
    assert [row["name"] for row in edited["outliner_groups"]] == ["Base", "P-01", "P-02", "P-03"]
    doc.command({"op": "undo"})
    assert doc.snapshot("test")["outliner_groups"] == initial["outliner_groups"]
    assert doc.history.state == initial["history_state"]
    doc.command({"op": "redo"})
    assert doc.history.state == edited["history_state"]
    doc.command({"op": "object_batch_rename", "names": marks})
    assert doc.history.state == edited["history_state"]
    saved = tmp_path / "Renamed.igz"
    saved.write_bytes(doc.recovery_download())
    assert Document(saved, embedded_only=True).snapshot("test")["outliner_groups"] == edited["outliner_groups"]

    doc.command({"op": "object_hide", "ids": [ids["Walls"]]})
    hidden = doc.snapshot("test")
    doc.command({"op": "object_batch_rename", "names": {**marks, ids["Walls"]: "墙体"}})
    renamed = {row["id"]: row for row in doc.snapshot("test")["outliner_groups"]}
    assert renamed[ids["Walls"]]["name"] == "墙体" and renamed[ids["Walls"]]["hidden"]
    doc.command({"op": "undo"})
    assert doc.snapshot("test")["outliner_groups"] == hidden["outliner_groups"]


def test_workbench_selection_expansion_is_local_and_does_not_edit_history(request_workbench):
    request = request_workbench
    initial = request("/api/session?sync=3", {})
    route = "/api/session/" + initial["session"]

    def command(snapshot, op, **args):
        return request(route + "/command?base=" + snapshot["revision"], {"op": op, **args})

    opened = command(initial, "demo")
    groups = {row["name"]: row["id"] for row in opened["outliner_groups"]}
    expanded = command(opened, "selection_expand", ids=[groups["Walls"]], mode="layer")
    assert set(expanded["selection"]) == set(groups.values())
    assert "mesh" not in expanded
    assert expanded["history_state"] == opened["history_state"]
    painted = command(expanded, "selection_expand", ids=[groups["Canopy"]], mode="material")
    assert painted["selection"] == [groups["Canopy"]]

    inside = command(painted, "enter_group", id=groups["Walls"])
    face = next(obj["id"] for obj in inside["objects"] if obj["kind"] == "face" and obj["editable"])
    connected = command(inside, "selection_expand", ids=[face], mode="connected")
    assert face in connected["selection"]
    assert len(connected["selection"]) > 1 and not set(groups.values()).intersection(connected["selection"])
    boundary = command(connected, "selection_expand", ids=[face], mode="bounds")
    assert set(boundary["selection"]) <= set(inside["editable_edges"])
    assert len(boundary["selection"]) >= 3
    assert boundary["history_state"] == opened["history_state"]


def test_workbench_expands_shared_component_definitions_only_at_the_current_level():
    from scripts.formo_workbench import Document

    doc = Document()
    first = Group(name="Seat A")
    first.mesh.add_face([QVector3D(x, y, 0) for x, y in ((0, 0), (2, 0), (2, 2), (0, 2))])
    second = Group(first.mesh, name="Seat B")
    nested = Group(first.mesh, name="Seat inside another group")
    for offset, group in enumerate((first, second, nested)):
        group.xform = QMatrix4x4()
        group.xform.translate(offset * 4, 0, 0)
    container = Group(name="Container")
    container.children = [nested]
    doc.scene.groups = [first, second, container]
    history = doc.history.state
    doc.snapshot("test")
    doc.command({"op": "selection_expand", "ids": [second.uid], "mode": "definition"})
    assert doc.scene.selection == {first, second}
    doc.command({"op": "enter_group", "id": container.uid})
    doc.snapshot("test")
    doc.command({"op": "selection_expand", "ids": [nested.uid], "mode": "definition"})
    assert doc.scene.selection == {nested}
    assert doc.history.state == history


def test_workbench_history_states_follow_savepoints_and_branches(request_workbench, tmp_path):
    original = request_workbench("/api/session?sync=3", {})
    route = "/api/session/" + original["session"]
    state = original

    def edit(op, **args):
        nonlocal state
        state = request_workbench(
            route + f"/command?sync=3&base={state['revision']}", {"op": op, **args},
        )
        return state

    ids = {group["name"]: group["id"] for group in original["outliner_groups"]}
    hidden = edit("object_hide", id=ids["Walls"])
    assert hidden["history_state"] != original["history_state"]
    assert edit("undo")["history_state"] == original["history_state"]
    assert edit("redo")["history_state"] == hidden["history_state"]
    saved = tmp_path / "Hidden Walls.igz"
    saved.write_bytes(request_workbench(route + f"/download?base={state['revision']}"))
    loaded = Scene()
    igz.load_into(loaded, saved)
    assert loaded.groups_by_uid()[ids["Walls"]].hidden
    assert edit("undo")["history_state"] == original["history_state"]
    assert edit("redo")["history_state"] == hidden["history_state"]
    edit("undo")
    alternate = edit("object_hide", id=ids["Canopy"])
    assert alternate["history_state"] not in {original["history_state"], hidden["history_state"]}
    assert alternate["can_undo"] and not alternate["can_redo"]
    with pytest.raises(HTTPError, match="409"):
        request_workbench(route + f"/download?base={hidden['revision']}")
    current = request_workbench(route + "?sync=3")
    assert current["history_state"] == alternate["history_state"]
    assert edit("undo")["history_state"] == original["history_state"]


def test_workbench_history_keeps_the_last_reachable_state_after_trimming():
    from scripts.formo_workbench import DEMO, Document

    doc = Document(DEMO)
    doc.history.max_steps = 1
    walls, glazing, canopy = [g.uid for g in doc.scene.groups[1:]]
    doc.command({"op": "object_hide", "id": walls})
    saved = doc.history.state
    doc.command({"op": "object_hide", "id": glazing})
    doc.command({"op": "undo"})
    assert doc.history.state == saved and not doc.history.undo_stack
    doc.command({"op": "object_hide", "id": canopy})
    assert not doc.history.redo_stack
    doc.command({"op": "undo"})
    assert doc.history.state == saved


def test_workbench_saved_render_uses_scene_layers_without_recalling_scene(request_workbench):
    request = request_workbench
    original = request("/api/session", {})
    route = "/api/session/" + original["session"]

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    canopy = next(obj["id"] for obj in original["objects"] if obj["name"] == "Canopy")
    walls = next(obj["id"] for obj in original["objects"] if obj["name"] == "Walls")
    command("layer_add", name="Roof")
    command("object_layer", ids=[canopy], layer="Roof")
    command("layer_visible", layer="Roof", visible=False)
    plan_camera = original["views"][1]["camera"]
    saved = command("scene_add", name="Plan without roof", camera=plan_camera)
    command("layer_visible", layer="Roof", visible=True)
    inside = command("enter_group", id=walls)

    def render(ident):
        return request(route + "/render-scene?view=" + ident)

    before = render(saved["current_view"])
    walls_face = next(obj["id"] for obj in inside["objects"] if obj["kind"] == "face")
    edited = command("move", id=walls_face, delta=[0, 0, 0.1])
    plan = render(saved["current_view"])
    perspective = render(original["views"][0]["id"])
    assert plan["camera"] == saved["views"][-1]["camera"]
    assert plan["camera"]["target"] == pytest.approx(plan_camera["target"])
    assert not any(tri["object"] == canopy for tri in plan["mesh"]["triangles"])
    assert any(tri["object"] == canopy for tri in perspective["mesh"]["triangles"])
    assert any(tri["object"] == walls for tri in plan["mesh"]["triangles"])
    assert not any(edge.get("outside") for edge in plan["mesh"]["edges"])
    assert plan["mesh"]["triangles"] != before["mesh"]["triangles"]
    assert request(route) == edited
    assert command("undo")["edit_path"] == inside["edit_path"]
    assert render(saved["current_view"]) == before


def test_workbench_recalls_and_renders_saved_nested_object_visibility(request_workbench, tmp_path):
    request = request_workbench
    model = Scene()
    parent, child = Group(name="Parent"), Group(name="Child")
    child.mesh.add_face([QVector3D(0, 0, 0), QVector3D(1, 0, 0), QVector3D(0, 1, 0)])
    parent.children.append(child)
    model.groups.append(parent)
    path = tmp_path / "nested.igz"
    igz.save_scene(model, path)
    opened = request("/api/session/open?name=nested.igz", path.read_bytes(), "application/octet-stream")
    route = f"/api/session/{opened['session']}"

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    camera = {"target": [0, 0, 0], "distance": 10, "yaw": 0, "pitch": 0.5,
              "fov_deg": 45, "perspective": True}
    shown = command("scene_add", name="Shown", camera=camera)["current_view"]
    command("enter_group", id=parent.uid)
    command("object_hide", id=child.uid)
    command("leave_group")
    hidden = command("scene_add", name="Hidden", camera=camera)["current_view"]
    assert request(route + "/render-scene?view=" + shown)["mesh"]["triangles"]
    assert not request(route + "/render-scene?view=" + hidden)["mesh"]["triangles"]
    assert not request(route)["mesh"]["triangles"]

    assert command("scene_show", id=shown)["hidden_objects_changed"]
    assert request(route)["mesh"]["triangles"]
    assert "hidden_objects_changed" not in command("scene_show", id=shown)
    recalled = command("scene_show", id=hidden)
    assert recalled["hidden_objects_changed"] and not recalled["mesh"]["triangles"]
    assert not request(route + "/render-scene?view=" + hidden)["mesh"]["triangles"]

    copy_bytes = request(route + "/download?" + urlencode({"camera": json.dumps(camera)}))
    reopened = request("/api/session/open?name=nested-copy.igz", copy_bytes, "application/octet-stream")
    assert reopened["current_view"] == next(view["id"] for view in reopened["views"]
                                            if view["name"] == "Hidden")


def test_workbench_animation_recalls_projection_and_saves_reversible_settings(request_workbench):
    request = request_workbench
    original = request("/api/session", {})
    route = "/api/session/" + original["session"]
    assert original["animation"] == {"enabled": True, "transition": 2.0, "pause": 1.0}
    settings = {"enabled": True, "transition": 0.5, "pause": 0.25}

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    modified = command("animation_settings", **settings)
    assert modified["animation"] == settings
    assert command("undo")["animation"] == original["animation"]
    assert command("redo") == modified
    views = original["views"]
    animation = request(route + "/animation-plan", {"fps": 24})
    assert animation["fps"] == 24
    frames = animation["frames"]
    assert len(frames) == 43
    assert frames[0]["view"] == views[0]["id"]
    assert frames[12]["view"] == views[0]["id"] and frames[12]["camera"]["perspective"]
    assert frames[18]["view"] == views[1]["id"] and not frames[18]["camera"]["perspective"]
    assert frames[-1]["view"] == views[2]["id"]
    loop = request(route + "/animation-plan",
                   {"fps": 24, "loop": True, "start_view": views[1]["id"]})["frames"]
    assert loop[0]["view"] == loop[-1]["view"] == views[1]["id"]
    glide = request(route + "/animation-plan",
                    {"fps": 24, "view": views[1]["id"], "camera": views[0]["camera"]})["frames"]
    assert len(glide) == 13
    assert glide[0]["camera"]["perspective"]
    assert not glide[-1]["camera"]["perspective"]
    assert request(route) == modified

    data = request(route + "/download")
    reopened = request(route + "/open?name=Animation%20copy.igz", data,
                       "application/octet-stream")
    assert reopened["animation"] == settings


def test_workbench_group_commands_and_clipboard_are_undoable(request_workbench):
    request = request_workbench
    demo = request("/api/session", {})
    route = "/api/session/" + demo["session"] + "/command"

    def command(op, **args):
        return request(route, {"op": op, **args})

    canopy = next(obj["id"] for obj in demo["objects"] if obj["name"] == "Canopy")
    assert command("copy", id=canopy)["can_paste"]
    assert command("new")["can_paste"]
    pasted = command("paste", point=[3, 3, 0])
    placed = pasted["selected"]
    assert placed != canopy
    assert pasted["objects"][0]["bounds"][0] == pytest.approx([3, 3, 0])
    assert command("undo")["objects"] == []
    assert command("redo")["objects"][0]["id"] == placed
    assert command("enter_group", id=placed)["edit_path"] == ["Canopy"]
    assert not command("leave_group")["edit_path"]
    command("new")
    root = command("rectangle", start=[3, 3, 0], end=[4, 4, 0])
    parent = command("make_group", id=root["selected"])["selected"]
    parent_path = command("enter_group", id=parent)["edit_path"]
    assert len(parent_path) == 1
    drawn = command("rectangle", start=[0, 0, 0], end=[1, 1, 0])
    subgroup = command("make_group", id=drawn["selected"])["selected"]
    assert command("enter_group", id=subgroup)["edit_path"][:1] == parent_path
    command("leave_group")
    assert all(obj["id"] != subgroup for obj in command("explode", id=subgroup)["objects"])
    assert any(obj["id"] == subgroup for obj in command("undo")["objects"])


def test_group_edit_keeps_nested_geometry_and_history_in_context(request_workbench, tmp_path):
    request = request_workbench
    session = request("/api/session", {})["session"]
    route = f"/api/session/{session}"

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    fixture = Scene()
    parent = Group(name="Workshop")
    child = Group(name="Panels")
    outside = Group(name="Neighbor")
    parent.children.append(child)
    fixture.groups.extend([parent, outside])
    for group, x in [(child, 0), (child, 4), (outside, 8)]:
        group.mesh.add_face([QVector3D(x + dx, dy, 0) for dx, dy in
                             ((0, 0), (2, 0), (2, 2), (0, 2))])
    source = tmp_path / "Group context.igz"
    igz.save_scene(fixture, source)
    request(route + "/open?name=group.igz", source.read_bytes(), "application/octet-stream")
    assert command("enter_group", id=parent.uid)["edit_path"] == ["Workshop"]
    inside = command("enter_group", id=child.uid)
    assert inside["edit_path"] == ["Workshop", "Panels"]
    assert len(inside["objects"]) == 2
    assert len([tri for tri in inside["mesh"]["triangles"] if tri.get("outside")]) == 2
    with pytest.raises(HTTPError) as invalid:
        command("move", id=outside.uid, delta=[1, 0, 0])
    invalid.value.close()
    ids = [item["id"] for item in inside["objects"]] + inside["editable_edges"]
    scaled = command("scale", ids=ids, center=[0, 0, 0], factor=[2, 1, 1])
    assert sorted(obj["bounds"][1] for obj in scaled["objects"]) == [[4, 2, 0], [12, 2, 0]]
    assert command("undo")["objects"] == inside["objects"]
    moved = command("move", ids=ids, delta=[0, 1, 0])
    assert all(obj["bounds"][0][1] == 1 for obj in moved["objects"])
    command("undo")

    drawn = command("rectangle", start=[0,4,0], end=[1,5,0])
    pulled = command("push_pull", id=drawn["selected"], height=0.4)
    assert max(obj["bounds"][1][2] for obj in pulled["objects"]) == pytest.approx(0.4)
    lined = command("line", start=[2,4,0], end=[3,4,0])
    added = set(lined["editable_edges"]) - set(pulled["editable_edges"])
    assert len(added) == 1
    assert command("erase", ids=list(added))["editable_edges"] == pulled["editable_edges"]
    assert command("leave_group")["edit_path"] == ["Workshop"]

    saved = tmp_path / "Saved.igz"
    saved.write_bytes(request(route + "/download"))
    assert request(route)["edit_path"] == []
    original = Scene()
    igz.load_into(original, saved)
    assert len(original.mesh.faces) == 0
    assert len(original.groups[1].mesh.faces) == 1
    assert len(original.groups[0].children[0].mesh.faces) > 2


def test_component_edit_shares_back_and_is_undoable(request_workbench, tmp_path):
    request = request_workbench
    route = "/api/session/" + request("/api/session", {})["session"]

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    scene = Scene()
    a = Group(name="Component A")
    a.mesh.add_face([QVector3D(x, y, 0) for x, y in ((0, 0), (2, 0), (2, 2), (0, 2))])
    b = Group(a.mesh, name="Component B")
    for x, group in [(0, a), (6, b)]:
        group.xform = QMatrix4x4()
        group.xform.translate(x, 0, 0)
    scene.groups = [a, b]
    source = tmp_path / "Components.igz"
    igz.save_scene(scene, source)
    opened = request(route + "/open?name=components.igz", source.read_bytes(),
                     "application/octet-stream")
    inside = command("enter_group", id=b.uid)
    assert inside["objects"][0]["bounds"][0][0] == 6
    edited = command("push_pull", id=inside["objects"][0]["id"], height=1)
    left = command("leave_group")
    assert left["history_state"] == edited["history_state"]
    assert [o["bounds"][1][2] for o in left["objects"]] == [1, 1]
    undone = command("undo")
    assert undone["objects"] == opened["objects"]
    assert undone["history_state"] == opened["history_state"]
    redone = command("redo")
    assert redone["objects"] == left["objects"]
    assert redone["history_state"] == left["history_state"]


@pytest.fixture
def request_workbench(tmp_path):
    ready = tmp_path / "ready"
    (tmp_path / "index.html").write_text("Workbench test", encoding="utf-8")
    args = [sys.executable, str(ROOT / "scripts/formo_workbench.py"), "--port", "0",
            "--web-dir", str(tmp_path), "--ready-file", str(ready)]
    # The single-threaded server logs before replying. An unread pipe
    # can fill during a long desktop session and stall the next request.
    with TemporaryFile() as diagnostics, subprocess.Popen(args, cwd=ROOT, stderr=diagnostics) as proc:
        try:
            deadline = time.monotonic() + 15
            while True:
                try:
                    base = ready.read_text(encoding="ascii").strip()
                    break
                except (FileNotFoundError, PermissionError) as exc:
                    # Windows can expose the name while the server still
                    # holds the handle for its atomic rename.
                    if time.monotonic() >= deadline:
                        pytest.fail(f"The workbench URL was not readable: {exc}")
                if proc.poll() is not None:
                    diagnostics.seek(0)
                    pytest.fail(diagnostics.read().decode(errors="replace"))
                time.sleep(0.02)

            def request(path, data=None, mime="application/json", **headers):
                if isinstance(data, dict):
                    data = json.dumps(data).encode()
                if data is not None:
                    headers["Content-Type"] = mime
                query = Request(base + path, data=data, headers=headers)
                with urlopen(query, timeout=15) as response:
                    if response.headers.get_content_type() == "application/json":
                        return json.load(response)
                    return response.read()

            request.base = base
            yield request
        finally:
            proc.terminate()
            proc.wait(5)


def test_workbench_keeps_replying_after_many_model_requests(request_workbench):
    request = request_workbench
    headers = {"X-Formo-Client": "desktop"}
    state = request("/api/session?sync=1", {"kind": "new"}, **headers)
    path = "/api/session/" + state["session"] + "/model"
    body = {"version": 1, "action": "query", "steps": [{"op": "list"}]}
    # More access log output than the default Windows child pipe holds.
    for _ in range(80):
        reply = request(path, body, **headers)
        assert reply["ok"] and reply["revision"] == state["revision"]
        assert not reply["results"][0]["items"]


def test_native_workbench_mcp_binds_document_and_completes_current_file_save(request_workbench):
    request = request_workbench
    desktop = {"X-Formo-Client": "desktop"}
    web = {"X-Formo-Client": "web"}
    state = request("/api/session", {}, **desktop)
    route = f"/api/session/{state['session']}/workbench-bridge"
    web_state = request("/api/session", {"kind": "new"}, **web)
    with pytest.raises(HTTPError, match="404"):
        request(f"/api/session/{web_state['session']}/workbench-bridge", {"action": "start"}, **desktop)
    with pytest.raises(HTTPError, match="403"):
        request(route, {"action": "start"}, Origin="https://example.test", **desktop)

    enabled = request(route, {"action": "start", "has_path": True}, **desktop)
    assert enabled["active"] and enabled["command"]
    token = enabled["token"]
    endpoint = "/api/workbench-mcp"

    def call(tool, **options):
        return request(endpoint, {"tool": tool, **options}, Authorization=f"Bearer {token}")

    with pytest.raises(HTTPError, match="404"):
        request(endpoint, {"tool": "document_info"}, Authorization="Bearer incorrect")
    with pytest.raises(HTTPError, match="400"):
        call("save_document")
    assert call("document_info")["name"] == "Courtyard Pavilion.igz"
    saved_name = f"/api/session/{state['session']}/saved-name"
    with pytest.raises(HTTPError, match="404"):
        request(saved_name, {"name": "House.fm"}, **web)
    with pytest.raises(HTTPError, match="404"):
        request(f"/api/session/{web_state['session']}/saved-name", {"name": "House.fm"}, **desktop)
    for invalid in ("folder/House.fm", "folder\\House.fm", "House.txt", None):
        with pytest.raises(HTTPError, match="400"):
            request(saved_name, {"name": invalid}, **desktop)
    assert call("document_info")["name"] == "Courtyard Pavilion.igz"
    request(saved_name, {"name": "庭院 House.fm"}, **desktop)
    assert call("document_info")["name"] == "庭院 House.fm"
    updated = request(f"/api/session/{state['session']}", **desktop)
    assert updated["name"] == "庭院 House.fm"
    assert updated["history_state"] == state["history_state"]
    geometry = call("query_model")["geometry"]
    assert geometry["classic_groups"] + geometry["instances"] >= 4
    assert call("list_scenes")
    with pytest.raises(HTTPError, match="400"):
        call("save_document_as", path="other.igz")

    updated = request(route, {"action": "poll", "allow_save": True, "has_path": True, "dirty": True}, **desktop)
    assert updated["token"] == token
    queued = call("save_document")
    assert queued["state"] == "queued"
    assert call("document_info")["dirty"]
    taken = request(route, {"action": "poll", "allow_save": True, "has_path": True,
                            "can_save": True, "dirty": True}, **desktop)
    assert taken["request"] == queued["id"]
    assert call("save_status", request=queued["id"])["state"] == "running"
    request(route, {"action": "saved", "request": queued["id"], "ok": True}, **desktop)
    assert call("save_status", request=queued["id"])["state"] == "done"
    assert not call("document_info")["dirty"]

    import os
    messages = [
        {"jsonrpc": "2.0", "id": 1, "method": "tools/list"},
        {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "list_scenes"}},
    ]
    stdio = subprocess.run(enabled["command"], input="\n".join(map(json.dumps, messages)),
                           cwd=ROOT, text=True, capture_output=True, timeout=10, check=True,
                           env={**os.environ, "FORMO_WORKBENCH_MCP_URL": request.base + endpoint,
                                "FORMO_WORKBENCH_MCP_TOKEN": token})
    tools, scenes = [json.loads(line)["result"] for line in stdio.stdout.splitlines()]
    assert {entry["name"] for entry in tools["tools"]} == {
        "document_info", "query_model", "list_scenes", "save_document", "formo_model"}
    assert json.loads(scenes["content"][0]["text"]) == call("list_scenes")

    assert not request(route, {"action": "stop"}, **desktop)["active"]
    with pytest.raises(HTTPError, match="404"):
        call("document_info")


def test_revisioned_group_updates_match_full_scene_and_history(request_workbench):
    request = request_workbench
    state = request("/api/session?sync=1", {})
    route = "/api/session/" + state["session"]
    groups = [obj["id"] for obj in state["objects"] if obj["kind"] == "group" and obj["editable"]]
    assert len(groups) >= 2
    for op, args in [
            ("move", {"ids": groups[:2], "delta": [1, -2, 3]}),
            ("rotate", {"id": groups[0], "angle_deg": 37, "center": [1, 1, 0], "axis": [0, 0, 1]}),
            ("scale", {"id": groups[0], "factor": [-1, 1, 2], "center": [0, 0, 0]}),
            ("undo", {}), ("undo", {}), ("undo", {}), ("redo", {}), ("redo", {}), ("redo", {})]:
        reply = request(route + "/command?base=" + state["revision"], {"op": op, **args})
        full = request(route + "?sync=1")
        assert reply["revision"] == full["revision"] != state["revision"]
        assert "editable_edges" not in reply
        for key in ("triangles", "edges"):
            reconstructed = []
            old_start = patch_start = 0
            for span in reply["group_splices"]:
                offset, removed, added = span[key]
                reconstructed.extend(state["mesh"][key][old_start:offset])
                reconstructed.extend(reply["mesh"][key][patch_start:patch_start + added])
                old_start, patch_start = offset + removed, patch_start + added
            reconstructed.extend(state["mesh"][key][old_start:])
            assert patch_start == len(reply["mesh"][key])
            assert reconstructed == full["mesh"][key]
        changed = {obj["id"]: obj for obj in reply["objects"]}
        assert [changed.get(obj["id"], obj) for obj in state["objects"]] == full["objects"]
        assert state["mesh"]["frames"] | reply["mesh"]["frames"] == full["mesh"]["frames"]
        assert state["mesh"]["textures"] | reply["mesh"]["textures"] == full["mesh"]["textures"]
        state = full


def test_all_group_translation_ack_matches_ordered_full_geometry_and_history(request_workbench):
    import numpy as np

    request = request_workbench
    state = request("/api/session?sync=3", {})
    route = "/api/session/" + state["session"]
    ids = list(reversed(state["mesh"]["groups"]))
    assert len(ids) > 1

    def command(op, **args):
        return request(route + "/command?sync=3&base=" + state["revision"], {"op": op, **args})

    def check_geometry(before, after, delta):
        def shifted(points):
            return (np.asarray(points, dtype=np.float32) + np.asarray(delta, dtype=np.float32)).tolist()

        for key in ("triangles", "edges"):
            old, new = before["mesh"][key], after["mesh"][key]
            assert len(old) == len(new)
            assert [dict(row, points=shifted(row["points"])) for row in old] == new
        assert [dict(row, bounds=shifted(row["bounds"])) for row in before["objects"]] == after["objects"]
        assert {k: v for k, v in before["mesh"].items() if k not in ("triangles", "edges")} == {
            k: v for k, v in after["mesh"].items() if k not in ("triangles", "edges")}

    # The second non-binary decimal crosses a float32 boundary for some
    # coordinates. Replaying the deltas against the original pose would drift.
    for delta in ([0.125, 0, 0], [0.137, -0.219, 0.031]):
        ack = command("move", ids=ids, delta=delta)
        current = request(route + "?sync=3")
        assert ack == {"session": state["session"], "document_id": state["document_id"],
                       "base_revision": state["revision"], "revision": current["revision"],
                       "history_state": current["history_state"],
                       "can_undo": True, "can_redo": False,
                       "translation": {"ids": ids, "delta": np.asarray(delta, dtype=np.float32).tolist()}}
        assert set(current["selection"]) == set(ids)
        check_geometry(state, current, ack["translation"]["delta"])
        state = current

    for op, delta in (("undo", [-n for n in delta]), ("redo", delta)):
        current = command(op)
        assert current == request(route + "?sync=3") and current["can_redo"] == (op == "undo")
        check_geometry(state, current, delta)
        state = current
    legacy = request(route + "/command?sync=2&base=" + state["revision"],
                     {"op": "move", "ids": ids, "delta": [1, 0, 0]})
    assert legacy == request(route + "?sync=2") and "translation" not in legacy
    state = legacy
    pose = {**state["views"][0]["camera"], "target": [1.25, -2.5, 3.75]}
    request(route + "/download?" + urlencode({"camera": json.dumps(pose)}))
    state = command("move", ids=ids, delta=[0.125, 0, 0])
    assert state == request(route + "?sync=3") and state["mesh"]["camera_home"] == pose
    assert "translation" in command("move", ids=ids, delta=[-0.125, 0, 0])


def test_translation_uses_full_snapshot_when_float32_move_collapses_faces(request_workbench):
    request = request_workbench
    doc = json.loads((ROOT / "qa/foldline/Courtyard Pavilion.igz").read_bytes())
    groups = doc["scene"]["groups"]
    for group in groups:
        group["edges"] = []
        group["faces"] = [{"vertices": [[0, 0, 0], [0.001, 0, 0], [0, 1, 0]]}]
    state = request("/api/session/open?name=thin.igz&sync=3", json.dumps(doc).encode(),
                    "application/octet-stream")
    route = "/api/session/" + state["session"]
    assert state["mesh"]["triangles"]
    ids = state["mesh"]["groups"]
    warm = request(route + "/command?base=" + state["revision"], {
        "op": "move", "ids": ids, "delta": [0, 1, 0]}, **{"X-Formo-Sync": "3"})
    assert warm["translation"]["ids"] == ids
    moved = request(route + "/command?base=" + warm["revision"], {
        "op": "move", "ids": ids, "delta": [1e7, 0, 0]}, **{"X-Formo-Sync": "3"})
    assert moved == request(route + "?sync=3")
    assert "translation" not in moved and not moved["mesh"]["triangles"]


def test_translation_rejects_group_reference_image_and_active_section_box():
    from core.image_plane import ImagePlane
    from core.section import SectionBox
    from scripts.formo_workbench import DEMO, Document

    doc = Document(DEMO)
    group = doc.scene.groups[0]
    group.images.append(ImagePlane("", QVector3D(100, 100, 100), QVector3D(1, 0, 0), QVector3D(0, 1, 0)))
    state = doc.snapshot("p")
    args = {"op": "move", "ids": state["mesh"]["groups"], "delta": [1, 0, 0]}
    assert doc.translation_groups(args) is None
    doc.command(args)
    assert doc.snapshot("p")["objects"][0]["bounds"][1] == [101, 101, 100]
    group.images.clear()
    assert doc.translation_groups(args)
    doc.scene.section_boxes = [SectionBox(QVector3D(), QVector3D(4, 4, 4))]
    assert doc.translation_groups(args) is None


@pytest.mark.parametrize("visibility", ["hidden_face", "hidden_layer"])
def test_translation_certificate_uses_exported_faces(monkeypatch, visibility):
    from core.layers import Layer
    from scripts import formo_workbench as wb

    doc = wb.Document(wb.DEMO)
    group = doc.scene.groups[0]
    face = group.mesh.faces[0]
    if visibility == "hidden_face":
        face.attrs["hidden"] = True
    else:
        layer = Layer("Hidden for export", visible=False)
        doc.scene.layers.append(layer)
        face.attrs["layer"] = layer.name
    outer = [QVector3D(x, y, 12) for x, y in ((0, 0), (4, 0), (4, 4), (0, 4))]
    hole = [QVector3D(x, y, 12) for x, y in ((1, 1), (1, 3), (3, 3), (3, 1))]
    holed = group.mesh.add_face(outer, [hole])
    groups = doc.translation_groups({"ids": doc.snapshot("test")["mesh"]["groups"]})
    expected = {f: wb._face_shape(f) for g in groups for f in g.mesh.faces
                if not f.interior and doc.scene.entity_visible(f)}
    assert holed in expected and face not in expected
    triangulate = wb.triangulate_face_indices
    measured = {}

    def record(shapes, **options):
        measured.update(shapes)
        return triangulate(shapes, **options)

    monkeypatch.setattr(wb, "triangulate_face_indices", record)
    doc.translation_shape(groups)
    assert list(measured.items()) == list(expected.items())


@pytest.mark.parametrize("surface", ["front", "back"])
def test_compact_translation_defers_recoverable_texture_assets(tmp_path, surface):
    from scripts.formo_workbench import Document

    doc = Document()
    path = tmp_path / "recovered.png"
    for i in range(2):
        group = Group(name=f"Part {i}")
        points = [QVector3D(x + i * 3, y, 0) for x, y in [(0, 0), (1, 0), (0, 1)]]
        face = group.mesh.add_face(points)
        attrs = face.attrs if surface == "front" else face.attrs.setdefault("back", {})
        attrs["texture"] = {"path": str(path)}
        doc.scene.groups.append(group)
    before = doc.snapshot("test")
    args = {"op": "move", "ids": before["mesh"]["groups"], "delta": [1, 0, 0]}
    assert not before["mesh"]["textures"]
    assert doc.translation_groups(args) is None
    image = QImage(2, 2, QImage.Format.Format_RGB32)
    image.fill(0xff3163ad)
    assert image.save(str(path))
    doc.command(args)
    after = doc.snapshot("test")
    assert len(after["mesh"]["textures"]) == 1
    assert all((tri if surface == "front" else tri["back"])["uv"]
               for tri in after["mesh"]["triangles"])


def test_revisioned_metadata_conflict_and_document_replacement(request_workbench):
    request = request_workbench
    initial = request("/api/session?sync=1", {})
    route = "/api/session/" + initial["session"]
    view_id = initial["views"][0]["id"]
    command = {"op": "scene_rename", "id": view_id, "name": "Changed view"}
    query = route + "/command?base=" + initial["revision"]
    changed = request(query, command)
    assert all(key not in changed for key in ("mesh", "objects", "editable_edges"))
    full = request(route + "?sync=1")
    assert {k: full[k] for k in changed} == changed
    with pytest.raises(HTTPError) as stale:
        request(query, {"op": "undo"})
    assert stale.value.code == 409
    with stale.value as error:
        assert json.load(error)["current"] == full
    replacement = request(route + "/command?base=" + changed["revision"], {"op": "new"})
    assert replacement["session"] == changed["session"] and replacement["objects"] == []
    assert replacement["revision"] != changed["revision"]
    with pytest.raises(HTTPError) as old_doc:
        request(query, command)
    with old_doc.value as error:
        assert error.code == 409 and json.load(error)["current"] == replacement
    drawn = request(route + "/command?base=" + replacement["revision"],
                    {"op": "rectangle", "start": [0, 0, 0], "end": [3, 2, 0]})
    moved = request(route + "/command?base=" + drawn["revision"],
                    {"op": "move", "id": drawn["selected"], "delta": [1, 0, 0]})
    assert "group_splices" not in moved and moved == request(route + "?sync=1")


def test_revisioned_commands_after_legacy_download_leaves_group(request_workbench):
    request = request_workbench
    first = request("/api/session", {}, **{"X-Formo-Sync": "1"})
    route = "/api/session/" + first["session"]
    group = next(obj["id"] for obj in first["objects"] if obj["kind"] == "group" and obj["editable"])
    inside = request(route + "/command?base=" + first["revision"], {"op": "enter_group", "id": group})
    request(route + "/download")
    with pytest.raises(HTTPError) as stale:
        request(route + "/command?base=" + inside["revision"], {"op": "undo"})
    with stale.value as error:
        assert error.code == 409
        current = json.load(error)["current"]
    assert current["edit_path"] == [] and current["revision"] != inside["revision"]
    assert "revision" not in request(route)


def test_workbench_edits_save_as_native_igz_in_independent_sessions(request_workbench,
                                                               tmp_path):
    request = request_workbench
    assert request("/") == b"Workbench test"
    first = request("/api/session", {})
    second = request("/api/session", {})
    assert first["session"] != second["session"]
    route = "/api/session/" + first["session"]

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    assert first["mesh"]["camera_home"] == {
        "target": [5, 2, 1.85], "distance": 16.0, "yaw": -1.04, "pitch": 0.2,
        "fov_deg": 37.0, "perspective": True,
    }
    canopy = next(obj for obj in first["objects"] if obj["name"] == "Canopy")
    assert canopy["material"] == "Ash"
    painted = command("apply_material", id=canopy["id"], material="Stone")
    assert next(obj["material"] for obj in painted["objects"]
                if obj["id"] == canopy["id"]) == "Stone"
    command("undo")

    drawn = command("rectangle", start=[-3, 0], end=[-2, 2])
    face_id = drawn["selected"]
    face = next(obj for obj in drawn["objects"] if obj["id"] == face_id)
    assert face["kind"] == "face"
    assert face["bounds"] == [[-3.0, 0.0, 0.0], [-2.0, 2.0, 0.0]]

    extruded = command("extrude", id=face_id, height=0.8)
    solid_id = extruded["selected"]
    solid = next(obj for obj in extruded["objects"] if obj["id"] == solid_id)
    assert solid["bounds"][1][-1] == pytest.approx(0.8)
    assert len(command("undo")["mesh"]["triangles"]) == len(drawn["mesh"]["triangles"])
    assert command("redo")["mesh"] == extruded["mesh"]
    moved = command("move", id=solid_id, delta=[1, 2, 3])
    assert next(obj["bounds"][0][2] for obj in moved["objects"] if obj["id"] == solid_id) == 3
    assert request("/api/session/" + second["session"]) == second

    saved = tmp_path / "saved.igz"
    saved.write_bytes(request(route + "/download"))
    scene = Scene()
    igz.load_into(scene, saved)
    assert len(scene.groups) == 5
    reopened = request(route + "/open?name=Saved%20Model.fm", saved.read_bytes(),
                       mime="application/octet-stream")
    assert reopened["name"] == "Saved Model.fm"
    def geometry(snapshot):
        mesh = snapshot["mesh"]
        # Loose-edge handles identify live document entities, not records in IGZ.
        return {**mesh, "edges": [{k: v for k, v in edge.items() if k != "id"}
                                 for edge in mesh["edges"]]}

    assert geometry(reopened) == geometry(moved)
    assert not reopened["can_undo"] and not reopened["can_redo"]
    assert len(command("delete", id=solid_id)["objects"]) == 4
    assert command("new")["mesh"]["camera_home"] is None


def test_workbench_refuses_remote_origins_and_external_assets(request_workbench):
    request = request_workbench
    with pytest.raises(HTTPError) as cross_origin:
        request("/api/session", {}, Origin="https://example.org")
    assert cross_origin.value.code == 403
    initial = request("/api/session", {})
    route = "/api/session/" + initial["session"]
    external = json.dumps({
        "igz_format": 1,
        "scene": {"materials": [{"name": "Paint", "texture": {"path": "paint.png"}}]},
    }).encode()
    with pytest.raises(HTTPError) as invalid:
        request(route + "/open", external, mime="application/octet-stream")
    assert invalid.value.code == 400
    assert "inside the IGZ" in json.load(invalid.value)["error"]
    invalid.value.close()
    assert request(route) == initial


def test_workbench_line_closes_a_face_and_eraser_keeps_curves_atomic(request_workbench, tmp_path):
    request = request_workbench
    route = "/api/session/" + request("/api/session", {})["session"]

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    command("new")
    first = command("line", start=[0, 0, 0], end=[2, 0, 0])
    assert first["selected"] is None
    assert first["mesh"]["edges"][0]["id"].startswith("edge-")
    assert request(route) == first
    assert command("line", start=[2, 0, 0], end=[0, 2, 0])["selected"] is None
    closed = command("line", start=[0, 2, 0], end=[0, 0, 0])
    assert len(closed["objects"]) == 1
    assert closed["selected"] == closed["objects"][0]["id"]
    assert closed["objects"][0]["kind"] == "face"

    loose = command("line", start=[-4, 5], end=[-4, 6])
    loose_id = next(edge["id"] for edge in loose["mesh"]["edges"] if edge["object"] is None)
    assert loose["selected"] is None
    drawn = command("circle", center=[-3, 0, 1], rim=[-2, 0, 1], normal=[0, -1, 0])
    assert drawn["selected"] is not None
    curve = [edge for edge in drawn["mesh"]["edges"] if edge.get("curve")]
    assert len(curve) == 24 and len({edge["curve"] for edge in curve}) == 1
    assert len({edge["id"] for edge in curve}) == 24
    circle = next(obj for obj in drawn["objects"] if obj["id"] == drawn["selected"])
    assert circle["bounds"][0] == pytest.approx([-4, 0, 0])
    assert circle["bounds"][1] == pytest.approx([-2, 0, 2])

    with pytest.raises(HTTPError) as invalid:
        command("erase", ids=[curve[0]["id"], "stale-edge"])
    invalid.value.close()
    assert invalid.value.code == 400
    assert request(route) == drawn
    erased = command("erase", ids=[curve[0]["id"], loose_id])
    assert len(erased["mesh"]["edges"]) == 3
    assert len(erased["mesh"]["triangles"]) == 1
    restored = command("undo")
    assert len(restored["mesh"]["edges"]) == 28
    assert len(restored["objects"]) == 2
    assert len(command("redo")["mesh"]["edges"]) == 3
    command("undo")

    saved = tmp_path / "native-curve.igz"
    saved.write_bytes(request(route + "/download"))
    scene = Scene()
    igz.load_into(scene, saved)
    assert len(scene.mesh.faces) == 2
    assert len(scene.mesh.edges) == 28
    assert len(scene.mesh.curve_edges(next(edge for edge in scene.mesh.edges if edge.curve))) == 24


def test_rotate_copy_uses_one_undo_step_and_preserves_original(request_workbench):
    initial = request_workbench("/api/session", {})
    route = "/api/session/" + initial["session"] + "/command"

    def command(op, **args):
        return request_workbench(route, {"op": op, **args})

    canopy = next(obj for obj in initial["objects"] if obj["name"] == "Canopy")
    args = dict(id=canopy["id"], center=[0, 0, 0], axis=[0, 0, 1], angle_deg=90)
    with pytest.raises(HTTPError) as invalid:
        command("rotate", copy=1, **args)
    assert invalid.value.code == 400
    result = command("rotate", copy=True, **args)
    previous = {obj["id"] for obj in initial["objects"]}
    original = next(obj for obj in result["objects"] if obj["id"] == canopy["id"])
    assert original["bounds"] == canopy["bounds"]
    clone, = [obj for obj in result["objects"] if obj["id"] not in previous]
    lo, hi = canopy["bounds"]
    assert clone["bounds"][0] == pytest.approx([-hi[1], lo[0], lo[2]], abs=1e-6)
    assert command("undo")["mesh"] == initial["mesh"]
    assert command("redo")["mesh"] == result["mesh"]


def test_workbench_rotates_and_paints_a_face_and_erases_a_group(request_workbench):
    request = request_workbench
    initial = request("/api/session", {})
    route = "/api/session/" + initial["session"]

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    canopy = next(obj for obj in initial["objects"] if obj["name"] == "Canopy")
    assert canopy["id"] in initial["mesh"]["groups"]
    rendered_group_edges = [edge for edge in initial["mesh"]["edges"] if edge["object"] == canopy["id"]]
    assert rendered_group_edges and all("id" not in edge for edge in rendered_group_edges)
    erased = command("erase", ids=[canopy["id"]])
    assert canopy["id"] not in erased["mesh"]["groups"]
    assert command("undo")["mesh"] == initial["mesh"]

    group_turn = command("rotate", id=canopy["id"], center=[0, 0, 0], axis=[0, 0, 1], angle_deg=90)
    turned = next(obj for obj in group_turn["objects"] if obj["id"] == canopy["id"])
    lo, hi = canopy["bounds"]
    assert turned["bounds"][0] == pytest.approx([-hi[1], lo[0], lo[2]], abs=1e-6)
    assert turned["bounds"][1] == pytest.approx([-lo[1], hi[0], hi[2]], abs=1e-6)
    assert command("undo")["mesh"] == initial["mesh"]

    added = command("rectangle", start=[-4, 0, 0], end=[-4, 2, 1], normal=[1, 0, 0])
    face_id = added["selected"]
    assert face_id

    def face(snapshot):
        return next(obj for obj in snapshot["objects"] if obj["id"] == face_id)

    assert face(added)["bounds"] == [[-4, 0, 0], [-4, 2, 1]]
    # The edge shares both vertices with the face. Each vertex turns once
    # and the mixed loose/group selection consumes a single history entry.
    shared = next(edge["id"] for edge in added["mesh"]["edges"] if edge["object"] == face_id)
    mixed = command("rotate", ids=[canopy["id"], face_id, shared, face_id],
                    center=[0, 0, 0], axis=[0, 0, 1], angle_deg=90)
    assert set(mixed["selection"]) == {canopy["id"], face_id, shared}
    assert face(mixed)["bounds"][0] == pytest.approx([-2, -4, 0], abs=1e-6)
    assert face(mixed)["bounds"][1] == pytest.approx([0, -4, 1], abs=1e-6)
    assert next(obj["bounds"] for obj in mixed["objects"] if obj["id"] == canopy["id"]) == turned["bounds"]
    assert command("undo")["mesh"] == added["mesh"]
    assert command("redo")["mesh"] == mixed["mesh"]
    assert command("undo")["mesh"] == added["mesh"]
    glass = next(mat["color"] for mat in added["materials"] if mat["name"] == "Glass")
    painted = command("apply_material", id=face_id, material="Glass")
    assert face(painted)["material"] == "Glass"
    assert {tuple(tri["color"]) for tri in painted["mesh"]["triangles"] if tri["object"] == face_id} == {tuple(glass)}
    assert face(command("undo"))["material"] is None
    assert face(command("redo"))["material"] == "Glass"

    rotated = command("rotate", id=face_id, center=[0, 0, 0], axis=[0, 0, 1], angle_deg=90)
    assert face(rotated)["bounds"][0] == pytest.approx([-2, -4, 0], abs=1e-6)
    assert face(rotated)["bounds"][1] == pytest.approx([0, -4, 1], abs=1e-6)
    assert face(rotated)["material"] == "Glass"
    assert face(command("undo"))["bounds"] == face(added)["bounds"]
    assert face(command("redo"))["bounds"] == face(rotated)["bounds"]
    with pytest.raises(HTTPError) as invalid:
        command("rotate", id=face_id, center=[0, 0, 0], axis=[0, 0, 1], angle_deg=0)
    invalid.value.close()
    assert invalid.value.code == 400
    with pytest.raises(HTTPError) as invalid:
        command("move", id=face_id, delta=[0, 0, 0])
    invalid.value.close()
    assert invalid.value.code == 400
    assert request(route)["mesh"] == rotated["mesh"]


@pytest.mark.parametrize("operation, volumes", [
    ("outer_shell", [15.0]),
    ("union", [15.0]),
    ("subtract", [7.0]),
    ("trim", [7.0, 8.0]),
    ("intersect", [1.0]),
    ("split", [1.0, 7.0, 7.0]),
])
def test_workbench_solid_tools(request_workbench, tmp_path, operation, volumes):
    pytest.importorskip("manifold3d")
    from core.solids import solid_volume

    request = request_workbench
    route = "/api/session/" + request("/api/session", {})["session"]

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    def cube(x, y, z):
        face = command("rectangle", start=[x, y, z], end=[x + 2, y + 2, z])["selected"]
        return command("extrude", id=face, height=2)["selected"]

    assert command("new")["solid_tools_available"]
    first = cube(0, 0, 0)
    second = cube(1, 1, 1)
    before = request(route + "?sync=1")
    assert request(route + "/solid-check", {"id": first}) == {
        "valid": True, "revision": before["revision"],
    }
    assert request(route + "/solid-check", {"id": "missing"})["valid"] is False
    assert request(route)["history_state"] == before["history_state"]

    model = command("solid_operation", operation=operation, ids=[first, second])
    assert model["history_state"] != before["history_state"]
    assert len(model["objects"]) == len(volumes)
    if operation in ("subtract", "trim"):
        result = next(obj for obj in model["objects"] if obj["id"] == model["selected"])
        assert result["bounds"] == [[1, 1, 1], [3, 3, 3]]
        assert (first in (obj["id"] for obj in model["objects"])) == (operation == "trim")
    assert command("undo")["mesh"] == before["mesh"]
    redone = command("redo")
    assert redone["mesh"] == model["mesh"]
    assert set(redone["outliner_selection"]) == set(model["selection"])
    saved = tmp_path / "Solid result.igz"
    saved.write_bytes(request(route + "/download"))
    scene = Scene()
    igz.load_into(scene, saved)
    assert sorted(solid_volume(group) for group in scene.groups) == pytest.approx(volumes)


def test_workbench_solid_tools_reject_open_or_disjoint_inputs_without_an_edit(request_workbench):
    pytest.importorskip("manifold3d")
    request = request_workbench
    route = "/api/session/" + request("/api/session", {})["session"]

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    command("new")
    face = command("rectangle", start=[0, 0], end=[2, 2])["selected"]
    left = command("extrude", id=face, height=2)["selected"]
    face = command("rectangle", start=[5, 0], end=[7, 2])["selected"]
    right = command("extrude", id=face, height=2)["selected"]
    face = command("rectangle", start=[10, 0], end=[11, 1])["selected"]
    opened = command("make_group", id=face)["selected"]
    before = request(route)
    assert request(route + "/solid-check", {"id": opened})["valid"] is False
    for operation, ids, message in (
        ("trim", [left, right], "The two solids do not overlap."),
        ("union", [left, opened], "Choose closed solid groups or components."),
    ):
        with pytest.raises(HTTPError) as failure:
            command("solid_operation", operation=operation, ids=ids)
        with failure.value as error:
            assert error.code == 400
            assert json.load(error)["error"] == message
        assert request(route) == before


@pytest.mark.parametrize("side", ["front", "back"])
def test_workbench_texture_position_reopens_shared_face_map(request_workbench, tmp_path, side):
    request = request_workbench
    route = "/api/session/" + request("/api/session", {})["session"]
    path = tmp_path / "tile.png"
    image = QImage(2, 2, QImage.Format.Format_RGB32)
    image.fill(0xff3163ad)
    assert image.save(str(path))
    scene = Scene()
    face = scene.mesh.add_face([QVector3D(x, y, 0) for x, y in [(0, 0), (3, 0), (3, 3), (0, 3)]])
    tex = {"path": str(path), "sw": 0.5, "sh": 1.0}
    if side == "front":
        face.attrs["texture"] = tex
    else:
        face.attrs["back"] = {"texture": tex}
    source = tmp_path / "Textured face.igz"
    igz.save_scene(scene, source)
    path.unlink()

    opened = request(route + "/open?name=Texture.igz&sync=1", source.read_bytes(), "application/octet-stream")
    target = next(obj for obj in opened["objects"] if obj["kind"] == "face")
    assert target["texture_sides"] == [side == "front", side == "back"]
    args = {"id": target["id"], "side": side, "point": [0.7, 0.7, 0]}
    initial = request(route + "/texture-position", args)
    draft = {k: initial[k] for k in ("anchor", "uv", "u", "v")}
    unchanged = request(route + "/command", {
        "op": "texture_position", **args, "revision": initial["revision"], "map": draft,
    })
    assert unchanged["history_state"] == opened["history_state"]
    initial = request(route + "/texture-position", args)
    draft["u"] = [-2.0 * value for value in draft["u"]]

    edited = request(route + "/command", {
        "op": "texture_position", **args, "revision": initial["revision"], "map": draft,
    })
    def triangle_uv(snapshot):
        return [(tri if side == "front" else tri["back"])["uv"] for tri in snapshot["mesh"]["triangles"]]

    assert triangle_uv(edited) != triangle_uv(opened)
    assert edited["history_state"] != opened["history_state"]
    assert triangle_uv(request(route + "/command", {"op": "undo"})) == triangle_uv(opened)
    assert triangle_uv(request(route + "/command", {"op": "redo"})) == triangle_uv(edited)
    saved = request(route + "/download")
    reopened = request(route + "/open?name=Positioned.igz", saved, "application/octet-stream")
    assert triangle_uv(reopened) == triangle_uv(edited)


def test_workbench_cut_and_paste_in_place_keep_world_geometry_and_history(request_workbench):
    request = request_workbench
    route = "/api/session/" + request("/api/session", {})["session"]

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    def geometry(snapshot):
        mesh = snapshot["mesh"]
        return mesh["triangles"], [
            {key: value for key, value in edge.items() if key != "id"}
            for edge in mesh["edges"]
        ]

    command("new")
    with pytest.raises(HTTPError) as empty:
        command("paste_in_place")
    assert empty.value.code == 400
    empty.value.close()

    face = command("rectangle", start=[10, 0], end=[12, 2])["selected"]
    source = command("make_group", id=face)["selected"]
    face = command("rectangle", start=[20, 0], end=[21, 1])["selected"]
    carrier = command("make_group", id=face)["selected"]
    base = command("line", start=[14, 0], end=[14, 2])
    loose = next(edge["id"] for edge in base["mesh"]["edges"] if edge.get("id"))
    source_bounds = next(obj["bounds"] for obj in base["objects"] if obj["id"] == source)
    cut = command("cut", ids=[source, loose])
    assert cut["can_paste"] and cut["can_undo"]
    assert [obj["id"] for obj in cut["objects"]] == [carrier]
    assert not any(edge.get("id") == loose for edge in cut["mesh"]["edges"])
    restored = command("undo")
    assert restored["can_paste"] and restored["history_state"] == base["history_state"]
    assert geometry(restored) == geometry(base)
    assert command("redo")["history_state"] == cut["history_state"]

    inside = command("enter_group", id=carrier)
    pasted = command("paste_in_place")
    assert pasted["history_state"] != inside["history_state"]
    child = next(obj for obj in pasted["objects"] if obj["kind"] == "group")
    assert child["id"] != source and child["bounds"] == source_bounds
    assert any(row["id"] == child["id"] and row["parent"] == carrier
               for row in pasted["outliner_groups"])
    assert any(edge.get("id") and edge["points"] == [[14, 0, 0], [14, 2, 0]]
               for edge in pasted["mesh"]["edges"])
    assert geometry(command("undo")) == geometry(inside)
    assert geometry(command("redo")) == geometry(pasted)


def test_workbench_join_segments_dry_run_and_history(request_workbench):
    request = request_workbench
    route = "/api/session/" + request("/api/session", {})["session"]

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    def segments(state):
        return {tuple(sorted(tuple(point) for point in edge["points"])) for edge in state["mesh"]["edges"]}

    command("new")
    for start, end in [([x, 0], [x + 1, 0]) for x in range(4)] + [([3, 0], [3, 1])]:
        command("line", start=start, end=end)
    before = request(route + "?sync=1")
    ids = [edge["id"] for edge in before["mesh"]["edges"]]
    preview = request(route + "/join-preview", {"ids": ids})
    points = {tuple(point["position"]): point["reason"] for point in preview["points"]}
    assert points == {(1, 0, 0): "join", (2, 0, 0): "join", (3, 0, 0): "branch"}
    assert preview["revision"] == before["revision"]
    assert request(route + "?sync=1") == before

    after = command("join_segments", ids=ids, revision=preview["revision"])
    assert len(after["selection"]) == 3
    assert len(segments(after)) == 3
    assert ((0.0, 0.0, 0.0), (3.0, 0.0, 0.0)) in segments(after)
    assert segments(command("undo")) == segments(before)
    assert segments(command("redo")) == segments(after)
    with pytest.raises(HTTPError) as stale:
        command("join_segments", ids=[], revision=preview["revision"])
    assert stale.value.code == 400
    stale.value.close()
    assert segments(request(route)) == segments(after)


def test_desktop_walkthrough_prefs_share_qt_settings_and_validate_input(request_workbench, tmp_path):
    from PySide6.QtCore import QSettings
    from tools.walkthrough import eye_height, look_sensitivity, set_eye_height

    path = str(tmp_path / "walkthrough.ini")
    settings = QSettings(path, QSettings.Format.IniFormat)
    assert eye_height(settings) == 1.68
    assert look_sensitivity(settings) == 25
    set_eye_height(1.75, settings)
    settings.setValue("walk/look_sensitivity", 40)
    settings.sync()
    reopened = QSettings(path, QSettings.Format.IniFormat)
    assert eye_height(reopened) == 1.75
    assert look_sensitivity(reopened) == 40
    reopened.setValue("walk/eye_height", "bad")
    assert eye_height(reopened) == 1.68

    route = "/api/walkthrough-preferences"
    with pytest.raises(HTTPError) as browser:
        request_workbench(route, **{"X-Formo-Client": "desktop", "Origin": "http://example.invalid"})
    assert browser.value.code == 403
    browser.value.close()
    with pytest.raises(HTTPError) as untagged:
        request_workbench(route)
    assert untagged.value.code == 404
    untagged.value.close()
    headers = {"X-Formo-Client": "desktop"}
    before = request_workbench(route, **headers)
    with pytest.raises(HTTPError) as invalid:
        request_workbench(route, {"eye_height": 0}, **headers)
    assert invalid.value.code == 400
    invalid.value.close()
    assert request_workbench(route, **headers) == before


def test_workbench_precise_group_scale_and_flip(request_workbench):
    request = request_workbench
    route = "/api/session/" + request("/api/session", {})["session"]

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    command("new")
    for start, end in [([1, 0], [3, 0]), ([3, 0], [1, 2]), ([1, 2], [1, 0])]:
        drawn = command("line", start=start, end=end)
    grouped = command("make_group", id=drawn["selected"])
    target = grouped["selected"]
    assert grouped["objects"][0]["scale"] == [1, 1, 1]

    scaled = command("scale_exact", id=target, factor=[2, 3, 1], pivot=[1, 0, 0])
    assert scaled["objects"][0]["scale"] == [2, 3, 1]
    assert scaled["objects"][0]["bounds"] == [[1, 0, 0], [5, 6, 0]]
    same = command("scale_exact", id=target, factor=[2, 3, 1], pivot=[1, 0, 0])
    assert same["history_state"] == scaled["history_state"]
    assert command("undo")["mesh"] == grouped["mesh"]
    assert command("redo")["mesh"] == scaled["mesh"]

    with pytest.raises(HTTPError) as invalid:
        command("scale_exact", id=target, factor=[2, 0, 1])
    invalid.value.close()
    assert invalid.value.code == 400
    assert request(route)["history_state"] == scaled["history_state"]

    copied = command("flip", id=target, axis="X", copy=True)
    assert len(copied["objects"]) == 2
    undone = command("undo")
    assert undone["history_state"] == scaled["history_state"]
    assert undone["mesh"] == scaled["mesh"]

    flipped = command("flip", id=target, axis="X")
    verts = lambda state: {tuple(p) for row in state["mesh"]["triangles"] for p in row["points"]}
    assert verts(scaled) == {(1, 0, 0), (5, 0, 0), (1, 6, 0)}
    assert verts(flipped) == {(1, 0, 0), (5, 0, 0), (5, 6, 0)}
    assert command("undo")["mesh"] == scaled["mesh"]
    assert command("redo")["mesh"] == flipped["mesh"]

    reopened = request(route + "/open?name=Scale%20copy.igz",
                       request(route + "/download"), "application/octet-stream")
    assert reopened["objects"][0]["scale"] == [2, 3, 1]
    assert verts(reopened) == verts(flipped)
    reset = command("scale_exact", id=target, factor=[1, 1, 1])
    assert reset["objects"][0]["scale"] == [1, 1, 1]
    assert command("undo")["mesh"] == reopened["mesh"]


def test_workbench_polygon_scale_and_native_guides(request_workbench, tmp_path):
    request = request_workbench
    route = "/api/session/" + request("/api/session", {})["session"]

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    command("new")
    polygon = command("polygon", center=[0, 0], rim=[2, 0])
    face_id = polygon["selected"]
    assert face_id and len(polygon["mesh"]["edges"]) == 6
    assert len({edge["curve"] for edge in polygon["mesh"]["edges"]}) == 1
    x, y, z = polygon["objects"][0]["bounds"][1]
    scaled = command("scale", id=face_id, center=[0, 0, 0], factor=[2, 3, 1],
                     axes=[[0, 1, 0], [-1, 0, 0], [0, 0, 1]])
    assert scaled["objects"][0]["bounds"][1] == pytest.approx([3 * x, 2 * y, z])
    assert command("undo")["objects"][0]["bounds"] == polygon["objects"][0]["bounds"]
    assert command("redo")["objects"][0]["bounds"] == scaled["objects"][0]["bounds"]

    rounder = command("circle", center=[10, 0], rim=[11, 0], sides=12)
    assert len(rounder["mesh"]["edges"]) == 18
    circle = next(obj for obj in rounder["objects"] if obj["id"] == rounder["selected"])
    assert circle["bounds"] == [[9, -1, 0], [11, 1, 0]]
    with pytest.raises(HTTPError) as invalid:
        command("polygon", center=[0, 0], rim=[2, 0], sides=2)
    invalid.value.close()
    assert invalid.value.code == 400

    point = command("guide_point", point=[1, 2, 3], origin=[1, 2, 0])["mesh"]["guides"][0]
    assert point["kind"] == "point" and point["position"] == [1, 2, 3]
    assert point["origin"] == [1, 2, 0] and "direction" not in point
    guided = command("guide_line", start=[0, 2, 0], end=[3, 2, 0], point=[5, 8, 1])
    line = guided["mesh"]["guides"][1]
    assert line["kind"] == "line" and line["position"] == [0, 8, 1]
    assert line["direction"] == [1, 0, 0]
    assert guided["mesh"]["triangles"] == rounder["mesh"]["triangles"]
    assert command("erase", ids=[point["id"], line["id"]])["mesh"]["guides"] == []
    assert len(command("undo")["mesh"]["guides"]) == 2
    assert command("redo")["mesh"]["guides"] == []
    command("undo")

    saved = tmp_path / "native-guides.igz"
    saved.write_bytes(request(route + "/download"))
    scene = Scene()
    igz.load_into(scene, saved)
    assert len(scene.guides) == 2
    assert scene.guides[0].origin.toTuple() == (1, 2, 0)
    assert scene.guides[1].direction.toTuple() == (1, 0, 0)
    scene.guides.append(GuideCircle(QVector3D(11, 22, 33), QVector3D(0, 0, 1), 2))
    igz.save_scene(scene, saved)
    reopened = request(route + "/open", saved.read_bytes(), mime="application/octet-stream")
    guides = reopened["mesh"]["guides"]
    assert [guide["kind"] for guide in guides] == ["point", "line", "circle"]
    assert guides[2]["position"] == [11, 22, 33] and guides[2]["radius"] == 2
    assert guides[2]["direction"] == [0, 0, 1]


def test_workbench_shares_qt_arc_push_pull_and_copy_geometry(request_workbench, tmp_path):
    request = request_workbench
    demo = request("/api/session", {})
    route = "/api/session/" + demo["session"]

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    canopy = next(obj for obj in demo["objects"] if obj["name"] == "Canopy")
    copy = command("move", id=canopy["id"], delta=[0, 0, 3], copy=True)
    clone = next(obj for obj in copy["objects"] if obj["id"] == copy["selected"])
    assert clone["id"] != canopy["id"]
    assert clone["bounds"][0][2] == pytest.approx(canopy["bounds"][0][2] + 3)
    assert clone["material"] == canopy["material"]
    assert command("undo")["mesh"] == demo["mesh"]
    assert command("redo")["mesh"] == copy["mesh"]

    command("new")
    arc = command("arc3", start=[-4, 0, 0], through=[-3, 1, 0], end=[-2, 0, 0], segments=8)
    assert len(arc["mesh"]["edges"]) == 8
    assert len({edge["curve"] for edge in arc["mesh"]["edges"]}) == 1
    assert {tuple(round(value, 6) for value in p)
            for edge in arc["mesh"]["edges"] for p in edge["points"]} >= {
        (-4.0, 0.0, 0.0), (-3.0, 1.0, 0.0), (-2.0, 0.0, 0.0),
    }
    assert command("undo")["mesh"]["edges"] == []
    assert len(command("redo")["mesh"]["edges"]) == 8
    minimum = command("arc3", start=[0, 0, 0], through=[1, 1, 0], end=[2, 0, 0], segments=2)
    curves = {}
    for edge in minimum["mesh"]["edges"]:
        curve = edge["curve"]
        curves[curve] = curves.get(curve, 0) + 1
    assert sorted(curves.values()) == [2, 8]

    command("new")
    sheet = command("rectangle", start=[0, 0], end=[2, 3])
    solid = command("push_pull", id=sheet["selected"], height=1)
    assert len(solid["objects"]) == 6
    assert all(obj["kind"] == "face" for obj in solid["objects"])
    cap = next(obj for obj in solid["objects"] if obj["bounds"] == [[0, 0, 1], [2, 3, 1]])
    high = command("push_pull", id=cap["id"], height=1)
    assert len(high["objects"]) == 6
    assert max(obj["bounds"][1][2] for obj in high["objects"]) == pytest.approx(2)
    lowered = command("undo")
    assert max(obj["bounds"][1][2] for obj in lowered["objects"]) == pytest.approx(1)
    assert max(obj["bounds"][1][2] for obj in command("redo")["objects"]) == pytest.approx(2)

    saved = tmp_path / "native-pulled.igz"
    saved.write_bytes(request(route + "/download"))
    scene = Scene()
    igz.load_into(scene, saved)
    assert not scene.groups
    assert is_closed(scene.mesh)
    assert signed_volume(scene.mesh) == pytest.approx(12)


def test_workbench_repeated_push_pull_keeps_curved_prism_editable():
    from scripts.formo_workbench import Document

    doc = Document()
    sections = 512
    session = "curved-prism"
    doc.command({"op": "circle", "center": [0, 0, 0], "rim": [1, 0, 0], "sides": sections})
    sheet = doc.snapshot(session)
    area = doc.scene.mesh.faces[0].area()

    def push(ident, height):
        doc.command({"op": "push_pull", "id": ident, "height": height})

    def check_prism(top):
        mesh = doc.scene.mesh
        assert len(mesh.faces) == sections + 2
        assert all(len(edge.faces) == 2 for edge in mesh.edges)
        assert signed_volume(mesh) == pytest.approx(area * top, rel=1e-5)
        snapshot = doc.snapshot(session)
        rims = {0: set(), top: set()}
        risers = []
        for edge in mesh.edges:
            z0, z1 = edge.v0.position.z(), edge.v1.position.z()
            if z0 == z1:
                rims[z0].add(edge)
            else:
                assert {z0, z1} == {0, top}
                risers.append(edge)
        assert all(len(rim) == sections for rim in rims.values())
        assert len(risers) == sections and all(edge.soft for edge in risers)
        assert set(doc.edge_ids) == rims[0] | rims[top]
        cap, = (obj for obj in snapshot["objects"]
                if obj["bounds"][0][2] == obj["bounds"][1][2] == top)
        return cap["id"]

    push(sheet["selected"], 2)
    push(check_prism(2), 1)
    push(check_prism(3), -0.5)
    check_prism(2.5)
    for top in (3, 2):
        doc.command({"op": "undo"})
        check_prism(top)
    doc.command({"op": "undo"})
    assert len(doc.scene.mesh.faces) == 1
    assert len(doc.scene.mesh.edges) == sections
    assert all(len(edge.faces) == 1 for edge in doc.scene.mesh.edges)
    for top in (2, 3, 2.5):
        doc.command({"op": "redo"})
        check_prism(top)


def test_workbench_offset_preserves_native_face_holes(request_workbench, tmp_path):
    request = request_workbench
    route = "/api/session/" + request("/api/session", {})["session"]

    def square(lo, hi):
        return [QVector3D(x, y, 0) for x, y in ((lo, lo), (hi, lo), (hi, hi), (lo, hi))]

    scene = Scene()
    scene.mesh.add_face(square(0, 3.05), [square(0.15, 2.9)])
    saved = tmp_path / "holed-face.igz"
    igz.save_scene(scene, saved)
    initial = request(route + "/open", saved.read_bytes(), mime="application/octet-stream")
    face = initial["objects"][0]["id"]
    outline, = initial["mesh"]["face_outlines"]
    assert outline["object"] == face and [len(loop) for loop in outline["loops"]] == [4, 4]

    def offset(distance):
        return request(route + "/command", {"op": "offset", "id": face, "distance": distance})

    with pytest.raises(HTTPError) as invalid:
        offset(0.20)
    assert invalid.value.code == 400
    assert "hole" in json.load(invalid.value)["error"]
    invalid.value.close()
    assert request(route) == initial

    drawn = offset(0.05)
    assert len(drawn["objects"]) == 2
    assert len(request(route + "/command", {"op": "undo"})["objects"]) == 1
    assert len(request(route + "/command", {"op": "redo"})["objects"]) == 2
    saved.write_bytes(request(route + "/download"))
    reopened = Scene()
    igz.load_into(reopened, saved)
    assert [len(face.holes) for face in reopened.mesh.faces] == [1, 1]


def test_workbench_selects_circle_region_after_rebuilding_a_coplanar_line_loop(request_workbench):
    request = request_workbench
    route = "/api/session/" + request("/api/session", {})["session"] + "/command"
    request(route, {"op": "new"})
    perimeter = [[0, 0], [6, 0], [6, 6], [0, 6], [0, 0]]
    for start, end in zip(perimeter, perimeter[1:]):
        request(route, {"op": "line", "start": start, "end": end})
    circle = request(route, {"op": "circle", "center": [3, 3], "rim": [4, 3]})
    assert len(circle["objects"]) == 2
    selected = next(obj for obj in circle["objects"] if obj["id"] == circle["selected"])
    assert selected["bounds"] == [[2, 2, 0], [4, 4, 0]]


def test_workbench_selects_rectangle_after_a_coplanar_loose_arc(request_workbench):
    request = request_workbench
    route = "/api/session/" + request("/api/session", {})["session"] + "/command"
    request(route, {"op": "new"})
    arc = request(route, {"op": "arc3", "start": [-2.2078, 5.0722, 0],
                          "through": [-1.4856, 5.7944, 0], "end": [-0.7633, 5.0722, 0]})
    assert arc["selected"] is None
    rectangle = request(route, {"op": "rectangle", "start": [-2, 1, 0], "end": [-0.7, 1.8, 0]})
    face, = rectangle["objects"]
    assert rectangle["selected"] == face["id"]
    assert face["bounds"][0] == pytest.approx([-2, 1, 0])
    assert face["bounds"][1] == pytest.approx([-0.7, 1.8, 0])
