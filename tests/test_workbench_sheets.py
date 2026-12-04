"""Vector paper layout travels with the model and exports the actual views."""
import re
from urllib.error import HTTPError
import xml.etree.ElementTree as ET

import ezdxf
import pytest
from PySide6.QtGui import QImage

from core.composition import Composicion
from core.scene import Scene
from formats import igz
from scripts.formo_workbench import DEMO
from tests.test_formo_workbench import request_workbench  # noqa: F401


def test_workbench_composes_scaled_views_and_exports_real_paper(request_workbench, tmp_path):
    request = request_workbench
    initial = request("/api/session", {})
    route = "/api/session/" + initial["session"]
    assert not initial["sheets"]
    views = {view["name"]: view["id"] for view in initial["views"]}

    def command(op, **fields):
        return request(route + "/command", {"op": op, **fields})

    created = command("sheet_add")["sheets"][0]
    sheet = created["id"]
    assert created["name"] == "A-01"
    assert created["paper"] == "A3" and created["landscape"]
    assert created["size"] == [420.0, 297.0]
    assert created["items"][0]["kind"] == "title_block"
    command("sheet_place", sheet=sheet, view=views["Elevation"], point=[145, 80], scale=50)
    composed = command("sheet_place", sheet=sheet, view=views["Ground Floor"],
                       point=[145, 204], scale=50)["sheets"][0]
    elevation, plan = [item for item in composed["items"] if item["kind"] == "frame"]
    assert elevation["scale_label"] == "1:50" and plan["source"] == views["Ground Floor"]
    edited = command("sheet_edit_item", sheet=sheet, item=plan["id"], point=[38, 151],
                     rotation=30, annotations=True)["sheets"][0]
    assert edited["items"][-1]["rotation"] == 30
    assert edited["items"][-1]["origin"] == [38, 151]
    assert command("undo")["sheets"][0] == composed
    assert command("redo")["sheets"][0] == edited
    custom = command("sheet_edit_item", sheet=sheet, item=plan["id"],
                     scale_text="1:75")["sheets"][0]
    assert custom["items"][-1]["scale_label"] == "1:75"
    assert [75, "1:75"] in custom["scales"]
    assert command("undo")["sheets"][0] == edited

    text = command("sheet_add_text", sheet=sheet, point=[40, 22],
                   text="Courtyard pavilion")["sheets"][0]["items"][-1]
    assert text["kind"] == "text"
    dimension = command("sheet_add_dimension", sheet=sheet, item=elevation["id"],
                        points=[[40, 95], [80, 95]])["sheets"][0]["items"][-1]
    assert dimension["kind"] == "dimension" and dimension["label"] == "2000 mm"

    before = request(route)
    preview = request(route + f"/sheet-preview?sheet={sheet}")
    image = QImage.fromData(preview)
    assert not image.isNull() and image.width() > image.height()
    pdf = request(route + f"/sheet-export?sheet={sheet}&format=pdf")
    assert pdf.startswith(b"%PDF-")
    media_box = re.search(rb"/MediaBox\s*\[([^]]+)\]", pdf)
    assert [float(number) for number in media_box[1].split()][2:] == pytest.approx([1191, 842], abs=1)
    svg = ET.fromstring(request(route + f"/sheet-export?sheet={sheet}&format=svg"))
    assert svg.attrib["width"] == "420mm" and svg.attrib["height"] == "297mm"
    assert sum(element.tag.endswith(("polyline", "path", "line")) for element in svg.iter()) > 30
    dxf = tmp_path / "Pavilion elevation.dxf"
    dxf.write_bytes(request(route + f"/sheet-export?sheet={sheet}&format=dxf&frame={elevation['id']}"))
    lines = list(ezdxf.readfile(dxf).modelspace().query("LINE"))
    assert len(lines) == 144
    xs = [point.x for line in lines for point in (line.dxf.start, line.dxf.end)]
    assert max(xs) - min(xs) == pytest.approx(10.7, abs=1e-4)
    assert request(route) == before
    model = request(route + "/download")
    reopened = request(route + "/open?name=Pavilion%20sheet%20copy.igz", model,
                       "application/octet-stream")
    sheet = reopened["sheets"][0]
    assert sheet["name"] == "A-01" and sheet["size"] == [420, 297]
    frames = [item for item in sheet["items"] if item["kind"] == "frame"]
    assert [item["scale"] for item in frames] == [50, 50]
    assert frames[1]["annotations"] and frames[1]["rotation"] == 30.0


def test_legacy_raster_sheet_opens_and_can_be_converted_undoably(request_workbench, tmp_path):
    request = request_workbench
    fixture = Scene()
    igz.load_into(fixture, DEMO)
    sheet = Composicion(name="Old sheet", paper="A3")
    frame = sheet.default_frame()
    frame.view_key = "scene:Perspective"
    frame.perspective = True
    sheet.frames.append(frame)
    fixture.compositions.append(sheet)
    path = tmp_path / "Existing Raster.igz"
    igz.save_scene(fixture, path)
    state = request("/api/session/open?name=Existing%20Raster.igz", path.read_bytes(),
                    "application/octet-stream")
    route = "/api/session/" + state["session"]
    sheet = state["sheets"][0]
    item = sheet["items"][0]
    assert item["problem"] == "raster"
    with pytest.raises(HTTPError, match="400"):
        request(route + f"/sheet-export?sheet={sheet['id']}&format=pdf")
    if request(route + "/sheet-capabilities")["raster"]:
        raster = request(route + f"/sheet-preview?sheet={sheet['id']}&raster=1")
        image = QImage.fromData(raster)
        colors = {image.pixelColor(x, y).rgba() for x in range(0, image.width(), 10)
                  for y in range(0, image.height(), 10)}
        assert len(colors) > 20
        pdf = request(route + f"/sheet-export?sheet={sheet['id']}&format=pdf&raster=1")
        svg = request(route + f"/sheet-export?sheet={sheet['id']}&format=svg&raster=1")
        assert b"/Subtype /Image" in pdf
        assert b"data:image/" in svg
    converted = request(route + "/command", {"op": "sheet_edit_item", "sheet": sheet["id"],
                        "item": item["id"], "vector": True})
    assert converted["sheets"][0]["items"][0]["problem"] is None
    assert request(route + f"/sheet-preview?sheet={sheet['id']}").startswith(b"\x89PNG")
    assert request(route + "/command", {"op": "undo"})["sheets"][0] == sheet
