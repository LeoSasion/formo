"""Vector paper layout travels with the model and exports the actual views."""
import base64
import re
import subprocess
import sys
from pathlib import Path
from unittest.mock import MagicMock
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


def test_sheet_tab_uses_printed_number_and_ignores_template_fields():
    from scripts.workbench_sheets import Sheets

    sheet = Composicion(name="Ground Floor", paper="A3")
    scene = Scene()
    scene.compositions = [sheet]
    sheets = Sheets()
    assert sheets.summary(scene, {})[0]["number"] == ""
    sheet.cajetin = sheet.default_cajetin()
    sheet.cajetin.campos = [["Sheet", "{nombre}"]]
    assert sheets.summary(scene, {})[0]["number"] == ""
    sheet.cajetin.campos.append(["Number", "A-01"])
    summary = sheets.summary(scene, {})[0]
    assert (summary["number"], summary["name"]) == ("A-01", "Ground Floor")


def test_native_sheet_print_job_preserves_paper_order_and_cancel(monkeypatch):
    from scripts.formo_workbench import Document
    from scripts import workbench_sheets

    class Worker:
        def __init__(self, args, **options):
            self.args = args
            self.pid = 456
            self.returncode = None
            self.terminated = False
            assert options["stdout"].name

        def poll(self):
            return self.returncode

        def kill(self):
            self.terminated = True
            self.returncode = -1

        def wait(self):
            return self.returncode

    monkeypatch.setattr(workbench_sheets, "print_available", lambda: True)
    monkeypatch.setattr(workbench_sheets.subprocess, "Popen", Worker)
    terminated = []
    monkeypatch.setattr(workbench_sheets.subprocess, "run", lambda command, **_: terminated.append(command))
    doc = Document(name="Atlas.igz")
    doc.scene.compositions = [
        Composicion(name="Plan", paper="A3"),
        Composicion(name="Exclude", print_in_all=False),
        Composicion(name="Detail", paper="A4", landscape=False),
    ]
    jobs = workbench_sheets.SheetPrints()
    args = {"owner": 123, "lang": "zh-CN"}
    assert jobs.start("desktop", doc, args) == {"state": "pending"}
    _, worker, _, _ = jobs.job
    model = Path(worker.args[4])
    assert worker.args[3] == "--system-print"
    assert worker.args[5:] == ["0,2", "Atlas.igz", "zh-CN", "vector", "123"]
    snapshot = Scene()
    igz.load_into(snapshot, model)
    assert [(sheet.name, sheet.paper, sheet.landscape) for sheet in snapshot.compositions] == [
        ("Plan", "A3", True), ("Exclude", "A4", True), ("Detail", "A4", False)]
    assert jobs.status("desktop") == {"state": "pending"}
    with pytest.raises(ValueError, match="active system print dialog"):
        jobs.start("another", doc, args)
    worker.returncode = 2
    assert jobs.status("desktop") == {"state": "cancelled"}
    assert not model.exists() and jobs.job is None
    assert jobs.start("desktop", doc, args) == {"state": "pending"}
    _, worker, _, _ = jobs.job
    jobs.close("desktop")
    assert worker.terminated and jobs.status("desktop") == {"state": "idle"}
    if workbench_sheets.sys.platform == "win32":
        assert terminated[0][1:] == ["/PID", "456", "/T", "/F"]


def test_sheet_set_reorders_and_exports_only_included_pages(request_workbench, tmp_path):
    original = request_workbench("/api/session", {})
    route = f"/api/session/{original['session']}"

    def command(op, **fields):
        return request_workbench(route + "/command", {"op": op, **fields})

    first = command("sheet_add", name="Plan")["sheets"][0]["id"]
    second = command("sheet_add", name="Elevation")["sheets"][1]["id"]
    last = command("sheet_add", name="Details")["sheets"][2]["id"]
    command("sheet_settings", sheet=last, paper="A4", landscape=False)
    assert [sheet["name"] for sheet in command("sheet_move", sheet=last, index=0)["sheets"]] == [
        "Details", "Plan", "Elevation"]
    removed = command("sheet_print", sheet=second, enabled=False)
    assert [sheet["id"] for sheet in removed["sheets"] if sheet["included"]] == [last, first]
    assert all(sheet["included"] for sheet in command("undo")["sheets"])
    assert command("redo")["sheets"] == removed["sheets"]
    pdf = request_workbench(route + "/sheet-export-set")
    assert pdf.startswith(b"%PDF") and len(re.findall(rb"/Type /Page\b", pdf)) == 2
    dimensions = re.findall(rb"/MediaBox\s*\[\s*0\s+0\s+([\d.]+)\s+([\d.]+)\s*\]", pdf)
    assert dimensions and float(dimensions[0][0]) < float(dimensions[0][1])
    assert float(dimensions[1][0]) > float(dimensions[1][1])
    path = tmp_path / "Print set.igz"
    path.write_bytes(request_workbench(route + "/download"))
    reopened = Scene()
    igz.load_into(reopened, path)
    assert [(sheet.name, sheet.print_in_all) for sheet in reopened.compositions] == [
        ("Details", True), ("Plan", True), ("Elevation", False)]


def test_vector_export_uses_scene_camera_and_emits_real_svg_and_dxf(request_workbench, tmp_path):
    before = request_workbench("/api/session", {})
    route = f"/api/session/{before['session']}"
    views = {view["name"]: view for view in before["views"]}
    base = {"camera": views["Perspective"]["camera"], "width": 1500, "height": 800}
    svg = request_workbench(route + "/export-vector", {
        **base, "format": "svg", "view": views["Ground Floor"]["id"],
        "paper": [297, 210], "faces": "materials", "axes": True})
    root = ET.fromstring(svg)
    assert root.attrib["width"].startswith("297") and root.attrib["height"].startswith("210")
    assert len(root.findall(".//{http://www.w3.org/2000/svg}path")) > 5
    assert b"Axis X" in svg
    dxf = request_workbench(route + "/export-vector", {
        **base, "format": "dxf", "view": views["Elevation"]["id"]})
    path = tmp_path / "Elevation.dxf"
    path.write_bytes(dxf)
    assert len(ezdxf.readfile(path).modelspace().query("LINE")) > 5
    assert request_workbench(route) == before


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

    style = {"family": "Serif", "size_pt": 18, "bold": True, "italic": False,
             "underline": True, "color": "#2F6095", "align": "center"}
    text = command("sheet_add_text", sheet=sheet, point=[40, 22],
                   text="Courtyard pavilion\nShared workbench", text_style=style)["sheets"][0]["items"][-1]
    assert text["kind"] == "text"
    assert text["text_style"] == style
    dimension = command("sheet_add_dimension", sheet=sheet, item=elevation["id"],
                        points=[[40, 95], [80, 95]])["sheets"][0]["items"][-1]
    assert dimension["kind"] == "dimension" and dimension["label"] == "2000 mm"
    custom_dimension = command("sheet_edit_item", sheet=sheet, item=dimension["id"],
                               text="Detail")["sheets"][0]["items"][-1]
    assert custom_dimension["label"] == "Detail" and custom_dimension["measured"] == "2000 mm"
    assert command("undo")["sheets"][0]["items"][-1] == dimension
    assert command("redo")["sheets"][0]["items"][-1] == custom_dimension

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
    entered = next(item for item in sheet["items"] if item["kind"] == "text")
    assert entered["text"] == text["text"] and entered["text_style"] == style
    assert next(item for item in sheet["items"] if item["kind"] == "dimension")["measured"] == "2000 mm"


@pytest.mark.parametrize("reply", [b"", b'"OpenGL failed"\n', b"null\n"])
def test_raster_worker_discards_failed_process_and_restarts(monkeypatch, tmp_path, reply):
    from scripts import workbench_sheets

    failed, restarted = MagicMock(), MagicMock()
    failed.stdout.readline.return_value = reply
    restarted.stdout.readline.return_value = b"null\n"
    restarted.poll.return_value = None
    launch = MagicMock(side_effect=[failed, restarted])
    monkeypatch.setattr(workbench_sheets.subprocess, "Popen", launch)
    worker = workbench_sheets.RasterWorker()
    output = tmp_path / "sheet.svg"
    job = (tmp_path / "sheet.igz", output, 0, -1, "庭院.igz", "zh-CN")
    # EOF, a reported error, and a success reply without a file all fail.
    with pytest.raises(ValueError):
        worker.render(*job)
    assert worker.process is None
    failed.stdin.close.assert_called_once()
    output.write_bytes(b"<svg/>")
    worker.render(*job)
    worker.render(*job)
    assert launch.call_count == 2
    assert restarted.stdout.readline.call_count == 2
    worker.reap(worker.last_use + 60)
    assert worker.process is None
    restarted.stdin.close.assert_called_once()


def test_vector_svg_stops_the_entire_worker_on_timeout(monkeypatch):
    from scripts import workbench_sheets as sheets

    process = MagicMock()
    process.__enter__.return_value = process
    process.wait.side_effect = subprocess.TimeoutExpired("svg", 54)
    stop = MagicMock()
    monkeypatch.setattr(subprocess, "Popen", MagicMock(return_value=process))
    monkeypatch.setattr(sheets, "_kill_sheet_worker", stop)
    with pytest.raises(ValueError, match="took too long"):
        sheets.render_document(b"test", "model.igz", 0, "svg", -1, "en")
    stop.assert_called_once_with(process)


def test_raster_probe_discards_a_hung_gl_launcher(monkeypatch):
    from scripts import workbench_sheets as sheets

    process = MagicMock()
    process.__enter__.return_value = process
    process.wait.side_effect = subprocess.TimeoutExpired("probe", 8)
    stop = MagicMock()
    monkeypatch.setattr(sheets.sys, "platform", "win32")
    monkeypatch.setattr(subprocess, "Popen", MagicMock(return_value=process))
    monkeypatch.setattr(sheets, "_kill_sheet_worker", stop)
    assert not sheets.raster_available.__wrapped__()
    stop.assert_called_once_with(process)


def test_raster_worker_kills_hung_process_on_close(monkeypatch):
    from scripts.workbench_sheets import RasterWorker

    worker = RasterWorker()
    process = worker.process = MagicMock()
    process.poll.return_value = None
    process.wait.side_effect = subprocess.TimeoutExpired("renderer", 1)
    monkeypatch.setattr(subprocess, "run", MagicMock())
    worker.close()
    worker.close()
    assert worker.process is None
    process.kill.assert_called_once()


def test_raster_worker_launch_and_pipe_errors_are_render_errors(monkeypatch, tmp_path):
    from scripts.workbench_sheets import RasterWorker

    process = MagicMock()
    process.stdin.flush.side_effect = BrokenPipeError()
    monkeypatch.setattr(subprocess, "Popen", MagicMock(side_effect=[OSError(), process]))
    worker = RasterWorker()
    for reason in ("could not start", "stopped unexpectedly"):
        with pytest.raises(ValueError, match=reason):
            worker.render(tmp_path / "sheet.igz", tmp_path / "sheet.svg", 0, -1, "x", "en")
        assert worker.process is None
    process.stdin.close.assert_called_once()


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
    available = request(route + "/sheet-capabilities")["raster"]
    # A timed-out Windows probe must not silently skip the entire export path.
    assert available == (sys.platform == "win32")
    if available:
        raster = request(route + f"/sheet-preview?sheet={sheet['id']}&raster=1")
        image = QImage.fromData(raster)
        colors = {image.pixelColor(x, y).rgba() for x in range(0, image.width(), 10)
                  for y in range(0, image.height(), 10)}
        assert len(colors) > 20
        pdf = request(route + f"/sheet-export?sheet={sheet['id']}&format=pdf&raster=1")
        assert b"/Subtype /Image" in pdf

        def svg_frame():
            svg = request(route + f"/sheet-export?sheet={sheet['id']}&format=svg&raster=1")
            frame, = ET.fromstring(svg).findall(".//{http://www.w3.org/2000/svg}image")
            data = frame.attrib["{http://www.w3.org/1999/xlink}href"]
            header, pixels = data.split(",", 1)
            assert header == "data:image/png;base64"
            picture = QImage.fromData(base64.b64decode(pixels))
            assert not picture.isNull()
            return picture.scaledToWidth(160)

        # The same viewport must draw the new snapshot even when the sheet,
        # view and object IDs have not changed. Compare the actual frame pixels.
        original = svg_frame()
        canopy = next(obj["id"] for obj in state["objects"] if obj["name"] == "Canopy")
        request(route + "/command", {"op": "move", "id": canopy, "delta": [0, 0, 2]})
        assert svg_frame() != original
        request(route + "/command", {"op": "undo"})
        assert svg_frame() == original
    converted = request(route + "/command", {"op": "sheet_edit_item", "sheet": sheet["id"],
                        "item": item["id"], "vector": True})
    assert converted["sheets"][0]["items"][0]["problem"] is None
    assert request(route + f"/sheet-preview?sheet={sheet['id']}").startswith(b"\x89PNG")
    assert request(route + "/command", {"op": "undo"})["sheets"][0] == sheet
