# SPDX-License-Identifier: GPL-3.0-or-later
"""Test the desktop renderer's scene handoff without launching a client."""

import json
from pathlib import Path
import sys

import pytest
from PySide6.QtCore import QSettings
from PySide6.QtGui import QImage

from formats import igz
from scripts import workbench_blender as output
from scripts.formo_workbench import DEMO, Document, camera_home


POSE = {"target": [2.1, -0.5, 1.2], "distance": 11.8, "yaw": 0.5,
        "pitch": 0.7, "fov_deg": 51.0, "perspective": False}
REQUEST = {"camera": POSE, "width": 192, "height": 108, "engine": "cycles",
           "quality": 0, "ground": True, "keep_blend": True}


@pytest.fixture
def desktop(tmp_path, monkeypatch):
    doc = Document(DEMO)
    settings = QSettings(str(tmp_path / "desktop.ini"), QSettings.IniFormat)
    jobs = output.Renders()
    monkeypatch.setattr(output.blender, "work_base", lambda: tmp_path / "render-cache")
    monkeypatch.setattr(output.blender, "find_blender", lambda path="": (
        output.blender.BlenderFound([path or "blender.exe"], path or "blender.exe")))
    try:
        yield doc, settings, jobs
    finally:
        jobs.close()


def renderer(monkeypatch, tmp_path, source, *args):
    """Swap only the worker process after forming the real Blender command."""
    actual = output.blender.command
    worker = tmp_path / "worker.py"
    worker.write_text(source, encoding="utf-8")

    def command(found, job):
        argv = actual(found, job)
        assert argv[1:4] == ["-b", "--factory-startup", "--python"]
        assert Path(argv[4]).read_bytes() == output.blender.render_script().read_bytes()
        assert argv[-1] == str(job)
        return [sys.executable, str(worker), str(job), *map(str, args)]

    monkeypatch.setattr(output.blender, "command", command)


def test_real_blender_job_artifacts_and_document_lights(desktop, monkeypatch, tmp_path):
    doc, settings, jobs = desktop
    doc.scene.plugin_data[output.PLUGIN_KEY] = {
        "lights": [{"pos": [1, 2, 3], "name": "Wall light"},
                   {"pos": [4, 5, 6], "name": "Entry"}]}
    doc.command({"op": "blender_lighting", "ambience": "night", "light": 1, "on": False})
    assert doc.history.undo()
    assert output.lighting(doc.scene)["ambience"] == "day"
    assert output.lighting(doc.scene)["lights"][1]["on"]
    assert doc.history.redo()
    saved = tmp_path / "Pavilion copy.igz"
    igz.save_scene(doc.scene, saved)
    lights = output.lighting(Document(saved).scene)
    assert lights["ambience"] == "night"
    assert [light["on"] for light in lights["lights"]] == [True, False]

    original = tmp_path / "source.png"
    pixels = QImage(192, 108, QImage.Format_RGB32)
    pixels.fill(0xFF205060)
    assert pixels.save(str(original), "PNG")
    renderer(monkeypatch, tmp_path, """import json
from pathlib import Path
import shutil
import sys
job = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
print("Sample 16/32", flush=True)
shutil.copyfile(sys.argv[2], job["output"])
Path(job["blend"]).write_bytes(b"test project from worker")
""", original)

    selection_before = set(doc.scene.selection)
    jobs.start("desktop", doc, REQUEST, settings, camera_home)
    render = jobs.get("desktop", doc)
    render._worker.join(timeout=10)
    assert render.status() == {"state": "complete", "progress": 1.0,
                               "error": None, "blend": True}
    job = json.loads((render.work / "job.json").read_text(encoding="utf-8"))
    assert job["camera"]["target"] == pytest.approx(POSE["target"])
    assert job["camera"]["fov_deg"] == POSE["fov_deg"]
    assert job["camera"]["perspective"] is False
    assert job["engine"] == "cycles" and job["ground"]
    assert job["ambience"] == "night" and job["sun"] is None
    assert [light["name"] for light in job["lights"]] == ["Wall light"]
    glb = Path(job["glb"]).read_bytes()
    assert glb.startswith(b"glTF") and len(glb) > 10_000
    assert render.output("image") == ("image/png", original.read_bytes())
    mime, preview = render.output("preview")
    assert mime == "image/png" and not QImage.fromData(preview).isNull()
    assert render.output("blend") == ("application/octet-stream", b"test project from worker")
    assert set(doc.scene.selection) == selection_before
    assert output.config(doc, settings)["engine"] == "cycles"


def test_cancel_and_remove_running_blender_job(desktop, monkeypatch, tmp_path):
    doc, settings, jobs = desktop
    renderer(monkeypatch, tmp_path, "import time\ntime.sleep(60)\n")
    state = jobs.start("desktop", doc, REQUEST, settings, camera_home)
    assert state["state"] == "rendering"
    render = jobs.get("desktop", doc)
    with pytest.raises(ValueError, match="already running"):
        jobs.start("desktop", doc, REQUEST, settings, camera_home)
    render.cancel()
    render._worker.join(timeout=10)
    assert render.status()["state"] == "cancelled"
    with pytest.raises(ValueError, match="no completed"):
        render.output("image")
    jobs.remove("desktop")
    assert jobs.get("desktop", doc) is None
    assert not render.work.exists()


def test_missing_blender_cannot_create_a_job(desktop, monkeypatch):
    doc, settings, jobs = desktop
    monkeypatch.setattr(output.blender, "find_blender", lambda path: None)
    assert not output.config(doc, settings)["available"]
    with pytest.raises(ValueError, match="Blender was not found"):
        jobs.start("desktop", doc, REQUEST, settings, camera_home)
    assert jobs.get("desktop", doc) is None
