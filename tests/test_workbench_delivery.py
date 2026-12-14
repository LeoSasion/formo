# SPDX-License-Identifier: GPL-3.0-or-later
"""The desktop workflow edits real delivery metadata and verifies durable output."""
import copy
from pathlib import Path
import os
from urllib.error import HTTPError
import zipfile

import pytest

from core.composition import Composicion, MarcoVista
from core.delivery_workflow import model_fingerprint
from formats import igz
from scripts.workbench_delivery import export_archival_sheet
from tests.test_delivery_workflow import full_scene
from tests.test_formo_workbench import request_workbench  # noqa: F401


DESKTOP = {"X-Formo-Client": "desktop"}
WEB = {"X-Formo-Client": "web"}


def delivery_fixture(tmp_path, *, linked_sheet=False):
    scene = full_scene()
    if linked_sheet:
        scene.compositions = [Composicion(name="Software test sheet", frames=[
            MarcoVista(view_key="std:front", style="vectorial")])]
        scene.ifc_project["review"]["model_fingerprint"] = model_fingerprint(scene)
    source = tmp_path / "Professional delivery fixture.igz"
    igz.save_scene(scene, source)
    return source


def test_desktop_delivery_drafts_history_metadata_and_real_model_checks(request_workbench, tmp_path):
    request = request_workbench
    source = delivery_fixture(tmp_path)
    opened = request("/api/session/open?name=delivery.igz", source.read_bytes(),
                     "application/octet-stream", **DESKTOP)
    base = f"/api/session/{opened['session']}"

    def workflow():
        return request(base + "/bim-delivery", **DESKTOP)

    def command(op, **values):
        return request(base + "/command", {"op": op, **values}, **DESKTOP)

    before = workflow()
    assert before["report"]["checks"] and len(before["objects"]) == 1
    assert before["report"]["issues"] == []
    project = copy.deepcopy(before["project"])
    project["description"] = "Delivery QA project"
    project["spatial"]["site"]["ref_elevation"] = "103,25"
    project["spatial"]["storeys"][0]["elevation"] = "-3,5"
    project["review"]["date"] = before["today"]
    assert workflow()["project"] == before["project"]
    with pytest.raises(HTTPError, match="400"):
        command("delivery_project_set", expected=before["revision"],
                project={**project, "review": {**project["review"], "date": "2000/01/01"}}, confirm=True)
    assert workflow()["revision"] == before["revision"]
    command("delivery_project_set", expected=before["revision"], project=project, confirm=True)
    after = workflow()
    assert after["project"]["description"] == "Delivery QA project"
    assert after["project"]["spatial"]["site"]["ref_elevation"] == 103.25
    assert after["project"]["spatial"]["storeys"][0]["elevation"] == -3.5
    assert after["project"]["review"]["model_fingerprint"] == after["report"]["model_fingerprint"]
    with pytest.raises(HTTPError, match="400"):
        command("delivery_project_set", expected=before["revision"], project=project)
    command("undo")
    assert workflow()["project"] == before["project"]
    command("redo")
    assert workflow()["project"] == after["project"]

    current = workflow()
    (room,) = current["objects"]
    data = {**room["data"], "room_number": "K00_KNT_002"}
    command("delivery_object_set", expected=current["revision"], id=room["id"], data=data)
    edited = workflow()
    assert edited["objects"][0]["data"]["room_number"] == "K00_KNT_002"
    assert edited["report"]["model_fingerprint"] != edited["project"]["review"]["model_fingerprint"]
    command("undo")
    assert workflow()["report"]["model_fingerprint"] == after["report"]["model_fingerprint"]
    command("redo")

    saved = request(base + "/download", **DESKTOP)
    reopened = request("/api/session/open?name=delivery-copy.igz", saved, "application/octet-stream", **DESKTOP)
    result = request(f"/api/session/{reopened['session']}/bim-delivery", **DESKTOP)
    assert result["project"] == edited["project"] and result["objects"] == edited["objects"]
    assert result["report"]["model_fingerprint"] == edited["report"]["model_fingerprint"]


def test_browser_and_unauthenticated_package_requests_are_rejected(request_workbench):
    request = request_workbench
    state = request("/api/session", {"kind": "new"}, **WEB)
    base = f"/api/session/{state['session']}"
    with pytest.raises(HTTPError, match="404"):
        request(base + "/bim-delivery", **DESKTOP)
    with pytest.raises(HTTPError, match="404"):
        request(base + "/command", {"op": "delivery_project_set"}, **WEB)
    state = request("/api/session", {"kind": "new"}, **DESKTOP)
    base = f"/api/session/{state['session']}"
    with pytest.raises(HTTPError, match="404"):
        request(base + "/bim-delivery-package", {"validator": "test.exe"}, **DESKTOP)
    with pytest.raises(HTTPError, match="403"):
        request(base + "/bim-delivery", **{**DESKTOP, "Origin": "http://127.0.0.1"})


def test_headless_renderer_draws_actual_archival_vector_view(tmp_path, monkeypatch):
    from formats import pdfa
    scene = full_scene()
    frame = MarcoVista(view_key="std:front", style="vectorial")
    sheet = Composicion(name="Vector fixture", frames=[frame])
    scene.compositions.append(sheet)
    target = tmp_path / "archival-vector.pdf"
    normalized = []
    monkeypatch.setattr(pdfa, "normalize_qt_metadata", lambda path: normalized.append(Path(path)))
    export_archival_sheet(scene, "Source.igz", sheet, target)
    data = target.read_bytes()
    assert normalized == [target]
    assert data.startswith(b"%PDF-1.4") and len(data) > 1000
    assert b"pdfaid:part" in data and b"pdfaid:conformance" in data
    frame.view_key = "__current__"
    with pytest.raises(ValueError, match="standard or saved"):
        export_archival_sheet(scene, "Source.igz", sheet, target)
    assert target.read_bytes() == data


def test_headless_worker_runs_strict_packages_and_preserves_previous_file_on_failure(tmp_path):
    validator = os.environ.get("INGETRAZO_TEST_VERAPDF")
    if not validator:
        pytest.skip("External veraPDF CLI required for independent ZIP validation")
    pytest.importorskip("ifcopenshell")
    pytest.importorskip("pypdf")
    source = delivery_fixture(tmp_path, linked_sheet=True)
    target = tmp_path / "delivery.zip"
    import subprocess
    import sys
    from scripts.workbench_sheets import _worker_options
    command = [sys.executable, "-m", "scripts.workbench_delivery", str(source), str(target),
               str(Path(validator).resolve()), source.name, "en"]
    # Capture the worker's error stream in the same log as normal output,
    # as the desktop delivery job does when a quality check blocks export.
    options = dict(_worker_options(False), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    result = subprocess.run(command, **options)
    assert result.returncode == 0, result.stdout.decode(errors="replace")
    with zipfile.ZipFile(target) as archive:
        names = archive.namelist()
        assert "manifest.json" in names and "quality.pdf.verapdf.xml" in names
        assert any(name.endswith(".ifc") for name in names)
        assert any(name.endswith(".fm") for name in names)
    previous = target.read_bytes()
    from core.scene import Scene
    scene = Scene()
    igz.load_into(scene, source)
    scene.ifc_project["description"] = "New revision"
    igz.save_scene(scene, source)
    result = subprocess.run(command, **options)
    assert result.returncode == 1 and b"Delivery blocked" in result.stdout
    assert target.read_bytes() == previous
