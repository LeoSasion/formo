# SPDX-License-Identifier: GPL-3.0-or-later
"""Real workbench materials can be applied, undone, saved and reopened."""
from pathlib import Path
from urllib.error import HTTPError

import pytest
from PySide6.QtCore import QBuffer, QIODevice
from PySide6.QtGui import QColor, QImage, QVector3D

from core.materials import Material
from core.scene import Scene
from formats import glb, igz
from tests.test_formo_workbench import request_workbench  # noqa: F401 - pytest fixture


def raster(red="#9c4022", blue="#11689c"):
    image = QImage(4, 2, QImage.Format.Format_RGBA8888)
    for y in range(2):
        for x in range(4):
            image.setPixelColor(x, y, QColor(red if x < 2 else blue))
    encoded = QBuffer()
    encoded.open(QIODevice.OpenModeFlag.WriteOnly)
    assert image.save(encoded, "PNG")
    return bytes(encoded.data())


def test_project_materials_use_real_library_and_apply_in_one_undo(request_workbench):
    request = request_workbench
    pavilion = request("/api/session", {"kind": "demo"})
    route = "/api/session/" + pavilion["session"]
    library = request(route + "/materials")["library"]
    assert any(item["name"] == "RAL 1000 Green beige" for item in library)
    brick = next(item for item in library if item["name"] == "brick red")
    thumb = request(route + "/material-texture?id=" + brick["texture"])
    image = QImage.fromData(thumb, "PNG")
    assert not image.isNull() and max(image.width(), image.height()) <= 128
    assert image.pixelColor(0, 0) != image.pixelColor(image.width() // 2, image.height() // 2)

    ids = [obj["id"] for obj in pavilion["objects"] if obj["name"] in ("Canopy", "Base")]
    result = request(route + "/command", {"op": "material_edit", "library": brick["id"],
                                          "ids": ids})
    assert all(obj["material"] == brick["name"] for obj in result["objects"] if obj["id"] in ids)
    assert any(mat["name"] == brick["name"] for mat in result["materials"])
    back = request(route + "/command", {"op": "undo"})
    assert back["objects"] == pavilion["objects"] and back["materials"] == pavilion["materials"]
    again = request(route + "/command", {"op": "redo"})
    assert again["objects"] == result["objects"] and again["materials"] == result["materials"]


def test_uploaded_material_survives_igz_glb_and_texture_removal(request_workbench, tmp_path):
    request = request_workbench
    pavilion = request("/api/session", {"kind": "demo"})
    route = "/api/session/" + pavilion["session"]
    state = request(route + "/command", {"op": "rectangle", "start": [10, 10, 0],
                                         "end": [12, 12, 0]})
    face = state["selected"]
    canopy = next(obj["id"] for obj in pavilion["objects"] if obj["name"] == "Canopy")
    png = raster()
    with pytest.raises(HTTPError, match="400"):
        request(route + "/material-texture?name=bad.png", b"bad", "application/octet-stream")
    uploaded = request(route + "/material-texture?name=Tile.png", png, "application/octet-stream")
    assert (uploaded["width"], uploaded["height"]) == (4, 2)
    texture = uploaded["texture"]
    other = request("/api/session", {"kind": "new"})["session"]
    with pytest.raises(HTTPError, match="404"):
        request(f"/api/session/{other}/material-texture?id={texture}")

    edited = request(route + "/command", {"op": "material_edit", "material": "Ash",
                                          "name": "Courtyard tile", "opacity": 0.6,
                                          "texture": texture, "ids": [canopy, face]})
    tile = next(mat for mat in edited["materials"] if mat["name"] == "Courtyard tile")
    assert tile["texture"] == texture and tile["color"][3] == 153
    assert all(obj["material"] == "Courtyard tile" for obj in edited["objects"]
               if obj["id"] in (canopy, face))
    undone = request(route + "/command", {"op": "undo"})
    assert {mat["name"]: mat for mat in undone["materials"]} == {
        mat["name"]: mat for mat in state["materials"]
    }
    assert [obj["material"] for obj in undone["objects"]] == [obj["material"] for obj in state["objects"]]
    request(route + "/command", {"op": "redo"})

    saved = tmp_path / "Courtyard texturing copy.igz"
    saved.write_bytes(request(route + "/download"))
    closed = request("/api/session/open?name=Courtyard%20texturing%20copy.igz", saved.read_bytes(),
                     "application/octet-stream")
    reopened_route = "/api/session/" + closed["session"]
    reopened_tile = next(mat for mat in closed["materials"] if mat["name"] == "Courtyard tile")
    reopened_thumb = request(reopened_route + "/material-texture?id=" + reopened_tile["texture"])
    assert QImage.fromData(reopened_thumb, "PNG").pixelColor(3, 0) == QColor("#11689c")
    model = Scene()
    igz.load_into(model, saved)
    assert model.materials["Courtyard tile"].opacity == pytest.approx(0.6)
    assert model.materials["Courtyard tile"].texture["sw"] == 1.0
    assert model.materials["Courtyard tile"].texture["sh"] == 0.5

    product = tmp_path / "Courtyard tile.glb"
    product.write_bytes(request(route + "/export-glb", {"ids": [face], "materials": True,
                                                         "textures": True}))
    wire, _ = glb.parse_container(product)
    pbr = wire["materials"][0]["pbrMetallicRoughness"]
    assert wire["materials"][0]["name"] == "Courtyard_tile"
    assert pbr["baseColorFactor"][3] == pytest.approx(0.6) and pbr["baseColorTexture"]
    assert wire["images"][0]["mimeType"] == "image/png" and "uri" not in wire["images"][0]
    mesh = Scene()
    glb.load_glb(mesh, product)
    restored_attrs = mesh.groups[0].mesh.faces[0].attrs
    assert restored_attrs["opacity"] == pytest.approx(0.6)
    assert QImage(restored_attrs["texture"]["path"]).pixelColor(0, 0) == QColor("#9c4022")

    replacement = request(route + "/material-texture?name=Replacement.png", raster(red="#26705c"),
                          "application/octet-stream")["texture"]
    replaced = request(route + "/command", {"op": "material_edit", "material": "Courtyard tile",
                                            "texture": replacement})
    assert next(mat["texture"] for mat in replaced["materials"] if mat["name"] == "Courtyard tile") == replacement
    assert QImage.fromData(request(route + "/material-texture?id=" + replacement),
                           "PNG").pixelColor(0, 0) == QColor("#26705c")
    request(route + "/command", {"op": "undo"})

    untextured = request(route + "/command", {"op": "material_edit", "material": "Courtyard tile",
                                              "texture": None})
    assert not next(mat for mat in untextured["materials"] if mat["name"] == "Courtyard tile").get("texture")
    restored = request(route + "/command", {"op": "undo"})
    assert next(mat for mat in restored["materials"] if mat["name"] == "Courtyard tile") == tile


def test_textured_color_edit_preserves_placed_uvs(request_workbench, tmp_path):
    request = request_workbench
    scene = Scene()
    texture = tmp_path / "base.png"
    texture.write_bytes(raster())
    material = Material("Mapped paint", texture={"path": str(texture), "sw": 2.0, "sh": 1.0})
    scene.materials[material.name] = material
    face = scene.mesh.add_face([QVector3D(x, y, 0) for x, y in [(0, 0), (2, 0), (2, 1), (0, 1)]])
    face.attrs.update(material.face_attrs())
    uvw = [0.5, 0, 0, 1.5, 0, 1, 0, 1]
    face.attrs["texture"]["uvw"] = uvw
    path = tmp_path / "Mapped.igz"
    igz.save_scene(scene, path)
    loaded = request("/api/session/open?name=Mapped.igz", path.read_bytes(), "application/octet-stream")
    route = "/api/session/" + loaded["session"]
    face_id = next(obj["id"] for obj in loaded["objects"] if obj["kind"] == "face")
    tinted = request(route + "/command", {"op": "material_edit", "material": "Mapped paint",
                                          "name": "Recolored", "color": [205, 205, 30, 128],
                                          "ids": [face_id]})
    assert tinted["materials"][0]["color"] == [205, 205, 30, 128]
    path.write_bytes(request(route + "/download"))
    igz.load_into(scene, path)
    info = scene.mesh.faces[0].attrs
    assert info["mat"] == "Recolored" and info["opacity"] == pytest.approx(128 / 255)
    assert info["texture"]["uvw"] == uvw
    assert Path(info["texture"]["path"]).read_bytes() != Path(info["texture"]["base"]).read_bytes()
    assert request(route + "/command", {"op": "undo"})["materials"] == loaded["materials"]
