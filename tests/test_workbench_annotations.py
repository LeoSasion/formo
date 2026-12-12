# SPDX-License-Identifier: GPL-3.0-or-later
"""Section geometry and model annotations use the shared workbench service."""
import pytest
from PySide6.QtGui import QVector3D

from core.scene import Scene
from core.section import SectionPlane
from formats import igz
from scripts.formo_workbench import DEMO
from scripts.workbench_annotations import clip
from tests.test_formo_workbench import request_workbench  # noqa: F401


def test_pavilion_section_recalls_geometry_and_survives_igz(request_workbench, tmp_path):
    source = tmp_path / "Courtyard Pavilion copy.igz"
    source.write_bytes(DEMO.read_bytes())
    request = request_workbench
    original = request("/api/session/open?name=Pavilion.igz", source.read_bytes(),
                       "application/octet-stream")
    route = f"/api/session/{original['session']}"

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    cut = command("section_place", point=[5, 0.6, 1.8], normal=[0, -1, 0])
    section = cut["annotations"]["sections"][0]
    assert section["active"] and section["fill_pattern"] == "hatch"
    assert any(edge.get("decorative") for edge in cut["mesh"]["edges"])
    assert len(cut["mesh"]["triangles"]) < len(original["mesh"]["triangles"])
    assert min(p[1] for tri in cut["mesh"]["triangles"] for p in tri["points"]) >= 0.599999
    section_id = section["uid"]
    reversed_cut = command("section_reverse", id=section_id)
    assert max(p[1] for tri in reversed_cut["mesh"]["triangles"] for p in tri["points"]) <= 0.600001
    assert command("undo")["mesh"]["triangles"] == cut["mesh"]["triangles"]

    # Actual Pavilion canopy vertices are 6.4 m apart.
    command("dimension_add", a=[1.68, -1.6, 3.22], b=[8.08, -1.6, 3.22], at=[5, -1.6, 4])
    labelled = command("label_add", anchor=[1.68, 0.6, 3.22], at=[2, 0.6, 4], text="剖切位置")
    label_id = labelled["annotations"]["labels"][0]["id"]
    command("label_edit", id=label_id, text="剖切位置 A")
    assert command("undo")["mesh"]["text_labels"][0]["text"] == "剖切位置"
    assert command("redo")["mesh"]["text_labels"][0]["text"] == "剖切位置 A"
    styled = command("annotation_style", length="mm", precision=0, ends="tick")
    assert styled["units"]["settings"]["length"] == "mm"
    assert styled["mesh"]["dimension_ends"] == "tick"
    assert styled["mesh"]["dimensions"][0]["label"] == "6400 mm"
    canopy = next(obj for obj in styled["objects"] if obj["name"] == "Canopy")
    scaled = command("scale", ids=[canopy["id"]], center=[1.68, -1.6, 3.22], factor=[1.25, 1, 1])
    assert scaled["mesh"]["dimensions"][0]["label"] == "8000 mm"
    assert command("undo")["mesh"]["dimensions"][0]["label"] == "6400 mm"

    view = command("scene_add", name="Section A-A", camera={**original["views"][0]["camera"],
                                                                "perspective": False})["current_view"]
    live = command("section_enable", id=section_id, enabled=False)
    assert not live["annotations"]["sections"][0]["active"]
    assert live["mesh"]["triangles"] == original["mesh"]["triangles"]
    rendered = request(route + f"/render-scene?view={view}")
    assert not rendered["camera"]["perspective"]
    assert rendered["mesh"]["triangles"] == cut["mesh"]["triangles"]
    assert request(route) == live
    assert command("scene_show", id=view)["annotations"]["sections"][0]["active"]

    saved = tmp_path / "Section Pavilion.igz"
    saved.write_bytes(request(route + "/download"))
    reopened = Scene()
    igz.load_into(reopened, saved)
    assert reopened.active_section().uid == section_id
    assert reopened.saved_views[-1].section["active"] == section_id
    assert reopened.dimension_style["ends"] == "tick"
    assert reopened.dimensions[0].anchored
    assert reopened.dimensions[0].value() == pytest.approx(6.4)
    assert reopened.text_labels[0].text == "剖切位置 A"


def test_modeling_aids_use_model_colours_and_save_visibility(request_workbench, tmp_path):
    request = request_workbench
    original = request("/api/session?sync=1", {})
    route = f"/api/session/{original['session']}"

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    guide = command("guide_point", point=[5, 1, 3])
    assert guide["mesh"]["guides"]
    canopy = next(obj["id"] for obj in original["objects"] if obj["name"] == "Canopy")
    locked = command("object_lock", ids=[canopy])
    assert any(edge.get("locked_owner") == canopy for edge in locked["mesh"]["edges"])
    cut = command("section_place", point=[5, 0.6, 1.8], normal=[0, -1, 0])
    assert any(edge.get("section_cut") for edge in cut["mesh"]["edges"])
    values = {"selected": [.2, .3, .4], "locked": [.7, .2, .5],
              "guides": [.1, .4, .7], "section_active": [.6, .2, .1],
              "section_inactive": [.5, .6, .7], "section_cut": [.1, .5, .9],
              "section_cut_width": 8, "color_by_layer": True,
              "show_guides": False, "show_section_planes": False, "show_axes": True}
    edited = command("modeling_aids", aids=values)
    assert edited["mesh"]["modeling_aids"] | values == edited["mesh"]["modeling_aids"]
    assert edited["mesh"]["modeling_aids"]["selected_explicit"]
    assert not edited["mesh"]["guides"] and not edited["mesh"]["section_frames"]
    assert [edge["ink"] for edge in edited["mesh"]["edges"] if edge.get("section_cut")]
    assert all(edge["ink"] == [26, 128, 230] for edge in edited["mesh"]["edges"] if edge.get("section_cut"))
    assert edited["mesh"]["triangles"] != cut["mesh"]["triangles"]
    undone = command("undo")["mesh"]
    assert undone["modeling_aids"] == cut["mesh"]["modeling_aids"]
    assert undone["triangles"] == cut["mesh"]["triangles"]
    assert [item["position"] for item in undone["guides"]] == [item["position"] for item in cut["mesh"]["guides"]]
    assert command("redo")["mesh"] == edited["mesh"]

    saved = tmp_path / "Modeling aids.igz"
    saved.write_bytes(request(route + "/download"))
    reopened = Scene()
    igz.load_into(reopened, saved)
    assert reopened.show_axes and not reopened.show_section_planes
    assert reopened.display_style.section_cut_width == 8
    assert reopened.display_style.modeling_colors["selected"] == (.2, .3, .4)
    assert reopened.display_style.color_by_layer and not reopened.display_style.show_guides


def test_native_geometry_clipping_keeps_texture_coordinates_and_line_identity():
    scene = Scene()
    plane = SectionPlane(QVector3D(), QVector3D(1, 0, 0), active=True)
    scene.section_planes = [plane]
    tri = {"points": [[-1, 0, 0], [1, 0, 0], [-1, 2, 0]], "object": "face",
           "texture": "asset", "uv": [[0, 0], [1, 0], [0, 1]], "color": [255] * 4,
           "back": {"color": [255] * 4, "texture": "reverse", "uv": [[1, 1], [0, 1], [1, 0]]}}
    edge = {"points": [[-1, 0, 0], [1, 0, 0]], "object": "face", "id": "editable-edge"}
    triangles, edges = clip(scene, [tri], [edge])
    corners = [(p, uv) for part in triangles for p, uv in zip(part["points"], part["uv"])]
    assert all(part["object"] == "face" and part["texture"] == "asset" for part in triangles)
    assert ([0, 0, 0], [0.5, 0.0]) in corners
    assert ([0, 1, 0], [0.5, 0.5]) in corners
    assert all(part["back"]["texture"] == "reverse" for part in triangles)
    assert all([x + y for x, y in zip(front, back)] == pytest.approx([1, 1]) for part in triangles
               for front, back in zip(part["uv"], part["back"]["uv"]))
    clipped = {**edge, "points": [[-1, 0, 0], [0, 0, 0]], "caps": [True, False]}
    assert [line for line in edges if line.get("id")] == [clipped]
    assert clip(scene, [], [edge])[1] == [clipped]
    reversed_edge = {**edge, "points": edge["points"][::-1]}
    assert clip(scene, [], [reversed_edge])[1] == [
        {**clipped, "points": clipped["points"][::-1], "caps": [False, True]}]


def test_section_box_uses_actual_model_clipping_and_igz_history(request_workbench, tmp_path):
    original = request_workbench("/api/session", {})
    route = f"/api/session/{original['session']}"

    def command(op, **args):
        return request_workbench(route + "/command", {"op": op, **args})

    placed = command("section_box_add")
    box, = placed["annotations"]["boxes"]
    uid = box["uid"]
    assert box["active"] and box["frame"]
    assert len(placed["mesh"]["triangles"]) == len(original["mesh"]["triangles"])
    clipped = command("section_box_edit", id=uid, face=0, value="4500 mm", pattern="solid")
    after, = clipped["annotations"]["boxes"]
    assert after["lo"][0] == pytest.approx(4.5)
    assert after["fill_pattern"] == "solid"
    assert min(p[0] for tri in clipped["mesh"]["triangles"] for p in tri["points"]) == pytest.approx(4.5)
    assert command("undo")["annotations"]["boxes"][0]["lo"] == box["lo"]
    assert command("redo")["mesh"] == clipped["mesh"]

    hidden = command("section_box_edit", id=uid, frame=False)
    assert hidden["annotations"]["boxes"][0]["active"]
    assert not hidden["mesh"]["section_boxes"]
    assert hidden["mesh"]["triangles"] == clipped["mesh"]["triangles"]
    off = command("section_box_edit", id=uid, active=False)
    assert off["mesh"]["triangles"] == original["mesh"]["triangles"]
    command("undo")
    saved = tmp_path / "Pavilion box.igz"
    saved.write_bytes(request_workbench(route + "/download"))
    scene = Scene()
    igz.load_into(scene, saved)
    assert scene.active_section_box().uid == uid
    assert scene.active_section_box().face_value(0) == pytest.approx(4.5)
    assert scene.active_section_box().hidden
    assert scene.active_section_box().fill["pattern"] == "solid"
    assert not command("section_box_delete", id=uid)["annotations"]["boxes"]
