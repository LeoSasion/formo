# SPDX-License-Identifier: GPL-3.0-or-later
"""BIM classifications and takeoffs survive history and real file export."""
import csv
import io
from urllib.error import HTTPError

import pytest
from PySide6.QtGui import QVector3D

from core import bim
from core.group import Group
from core.scene import Scene
from formats import igz
from tests.test_formo_workbench import request_workbench  # noqa: F401 - pytest fixture


@pytest.fixture
def pavilion_bim(request_workbench, tmp_path):
    request = request_workbench
    document = request("/api/session", {"kind": "demo"})
    route = "/api/session/" + document["session"]
    wall = next(obj for obj in document["objects"] if obj["name"] == "Walls")
    assert not request(route + "/bim")["objects"]
    with pytest.raises(HTTPError, match="400"):
        request(route + "/bim-export?format=ifc")
    request(route + "/command", {"op": "bim_tag", "class": "IfcWall", "name": "外墙",
                                 "ids": [wall["id"]]})
    return request, route, wall


def test_pavilion_bim_classification_history_igz_and_csv(pavilion_bim, tmp_path):
    request, route, wall = pavilion_bim
    model = request(route + "/bim")
    assert "IfcWall" in model["classes"]
    (classified,) = model["objects"]
    assert model["tags"][wall["id"]] == {"class": "IfcWall", "name": "外墙"}
    assert classified["targets"] == [wall["id"]]
    assert classified["area"] > 0 and classified["volume"] is None
    assert classified["area_label"].endswith("m²") and classified["volume_label"] == "—"
    (row,) = csv.DictReader(io.StringIO(request(route + "/bim-export?format=csv").decode()))
    assert row["class"] == "IfcWall" and row["name"] == "外墙" and row["unit"] == "m2"
    assert float(row["metrado"]) == pytest.approx(classified["area"], abs=0.0001)
    assert float(row["area_m2"]) == pytest.approx(classified["surface_area"], abs=0.0001)
    assert row["volume_m3"] == ""

    product = request(route + "/bim-export?format=ifc").decode("ascii")
    assert product.startswith("ISO-10303-21;") and "FILE_SCHEMA(('IFC4'));" in product
    assert "IFCWALL(" in product and "IFCSHELLBASEDSURFACEMODEL(" in product
    assert "IFCQUANTITYVOLUME('GrossVolume'" not in product
    request(route + "/command", {"op": "undo"})
    assert not request(route + "/bim")["objects"]
    request(route + "/command", {"op": "redo"})
    assert request(route + "/bim")["objects"] == [classified]
    request(route + "/command", {"op": "bim_untag", "ids": [wall["id"]]})
    assert not request(route + "/bim")["objects"]
    request(route + "/command", {"op": "undo"})

    saved = tmp_path / "Pavilion BIM copy.igz"
    saved.write_bytes(request(route + "/download"))
    scene = Scene()
    igz.load_into(scene, saved)
    (raw,) = bim.collect_objects(scene)
    assert raw["name"] == "外墙" and raw["volume"] is None
    opened = request("/api/session/open?name=Pavilion%20BIM%20copy.igz", saved.read_bytes(),
                     "application/octet-stream")
    assert request("/api/session/" + opened["session"] + "/bim")["objects"] == [classified]


def test_pavilion_ifc_artifact_opens_in_independent_consumer(pavilion_bim, tmp_path):
    ifcopenshell = pytest.importorskip("ifcopenshell")

    request, route, _wall = pavilion_bim
    canopy = next(obj for obj in request(route)["objects"] if obj["name"] == "Canopy")
    request(route + "/command", {"op": "bim_tag", "class": "IfcSlab", "name": "Canopy slab",
                                 "ids": [canopy["id"]]})
    deck = tmp_path / "Pavilion BIM copy.ifc"
    deck.write_bytes(request(route + "/bim-export?format=ifc"))
    model = ifcopenshell.open(str(deck))
    (element,) = model.by_type("IfcWall")
    assert model.schema == "IFC4" and element.Name == "外墙" and element.Representation is not None
    qtos = {definition.Name: {q.Name: q[3] for q in definition.Quantities}
            for definition in model.by_type("IfcElementQuantity")}
    rows = {row["class"]: row for row in request(route + "/bim")["objects"]}
    assert qtos["Qto_WallBaseQuantities"]["NetSideArea"] == pytest.approx(rows["IfcWall"]["area"], abs=0.0001)
    assert "GrossVolume" not in qtos["Qto_WallBaseQuantities"]
    assert qtos["Qto_SlabBaseQuantities"]["GrossVolume"] == pytest.approx(rows["IfcSlab"]["volume"], abs=0.0001)
    (slab,) = model.by_type("IfcSlab")
    assert slab.Name == "Canopy slab" and slab.Representation is not None


def test_nested_bim_row_selects_faces_and_split_tags_keep_identity(request_workbench, tmp_path):
    request = request_workbench
    scene = Scene()
    root = Group(name="Building")
    leaf = Group(name="Floor")
    root.children = [leaf]
    scene.groups = [root]
    for dx in (0, 4):
        leaf.mesh.add_face([QVector3D(dx + x, y, 0) for x, y in [(0, 0), (2, 0), (2, 1), (0, 1)]])
    path = tmp_path / "Nested.igz"
    igz.save_scene(scene, path)
    opened = request("/api/session/open?name=Nested.igz", path.read_bytes(), "application/octet-stream")
    route = "/api/session/" + opened["session"]

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    command("enter_group", id=root.uid)
    inside = command("enter_group", id=leaf.uid)
    ids = [obj["id"] for obj in inside["objects"] if obj["kind"] == "face"]
    command("bim_tag", ids=ids, **{"class": "IfcSlab", "name": "Sheets"})
    (original,) = request(route + "/bim")["objects"]
    assert original["volume"] is None and len(original["targets"]) == 2
    exported = request(route + "/bim-export?format=csv").decode()
    assert "IfcSlab" in exported and request(route)["edit_path"] == ["Building", "Floor"]
    command("leave_all_groups")
    (parked,) = request(route + "/bim")["objects"]
    assert parked["id"] == original["id"] and not parked["targets"]
    selected = command("bim_select", id=parked["id"])
    assert selected["edit_path"] == ["Building", "Floor"] and len(selected["selection"]) == 2
    command("bim_tag", ids=selected["selection"], **{"class": "IfcSlab", "name": "Deck"})
    (renamed,) = request(route + "/bim")["objects"]
    assert renamed["id"] == original["id"] and renamed["name"] == "Deck"
    command("bim_tag", ids=selected["selection"][:1], **{"class": "IfcSlab", "name": "Part"})
    split = request(route + "/bim")["objects"]
    assert {row["name"] for row in split} == {"Deck", "Part"}
    command("undo")
    assert request(route + "/bim")["objects"] == [renamed]
    command("redo")
    assert request(route + "/bim")["objects"] == split
