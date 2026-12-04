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
