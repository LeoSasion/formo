"""The workbench edits real saved photo calibrations with the Qt solver."""
import io
import json
from pathlib import Path
from urllib.parse import quote
from zipfile import ZipFile

import pytest
from PySide6.QtGui import QImage

from tests.test_formo_workbench import request_workbench  # noqa: F401
from tests.test_photo_match import CAMERAS, FakeCamera, _photo

ROOT = Path(__file__).resolve().parents[1]


def test_workbench_photo_fit_applies_history_and_reopens_embedded_photo(request_workbench):
    request = request_workbench
    session = request("/api/session", {})
    route = "/api/session/" + session["session"]
    pavilion = ROOT / "qa/foldline/Courtyard Pavilion.igz"
    demo = request(route + "/open?name=Courtyard%20Pavilion%20copy.igz", pavilion.read_bytes(),
                   "application/octet-stream")
    sample = ROOT / "resources/textures/library/wood/oak.jpg"
    raw = sample.read_bytes()
    incoming = QImage.fromData(raw)
    assert not incoming.isNull()
    imported = request(route + "/photo-import?name=Site%20calibration.jpg", raw,
                       "application/octet-stream")
    asset = imported["asset"]
    assert imported["photo"]["name"] == "Site calibration.jpg"
    assert request(route) == demo
    image = QImage.fromData(request(route + f"/photo-image?asset={asset}"))
    assert not image.isNull() and max(image.width(), image.height()) <= 1920
    aspect = incoming.width() / incoming.height()
    roll = CAMERAS[1]["roll"]
    fake = FakeCamera(aspect=aspect, **CAMERAS[1])
    points = _photo(fake).to_dict()
    state = {**imported["state"], **{key: points[key] for key in (
        "x_lines", "y_lines", "origin", "scale_point", "scale_length")},
        "photo_front": False, "photo_opacity": .55}
    invalid = {**state, "x_lines": [[[0, .3], [1, .3]], [[0, .7], [1, .7]]]}
    failed = request(route + "/photo-match", {"asset": asset, "state": invalid})
    assert failed["camera"] is None and failed["error"]["key"] == "parallel_x"
    assert request(route) == demo
    solved = request(route + "/photo-match", {"asset": asset, "state": state, "reference": "3 m"})
    assert solved["error"] is None
    assert solved["reference"] == "3000 mm"
    fit = solved["camera"]
    assert fit["fov_deg"] == pytest.approx(CAMERAS[1]["fov"], abs=1e-5)
    assert fit["roll_deg"] == pytest.approx(-roll, abs=1e-4)  # Qt orbits around forward.
    assert fit["frame_aspect"] == pytest.approx(aspect)
    saved = request(route + "/command", {"op": "photo_save", "asset": asset,
                                        "state": solved["state"]})
    view = saved["views"][-1]
    assert view["name"] == "Site calibration" and saved["current_view"] == view["id"]
    assert not view["photo"]["front"] and view["photo"]["opacity"] == .55
    assert view["camera"] == fit
    assert request(route + "/command", {"op": "undo"})["views"] == demo["views"]
    assert request(route + "/command", {"op": "redo"})["views"][-1] == view
    existing = request(route + f"/photo-match?view={view['id']}")
    edited = request(route + "/command", {"op": "photo_save", "view": view["id"],
        "state": {**existing["state"], "photo_front": True, "show_model": False}})
    assert len(edited["views"]) == len(saved["views"])
    assert not edited["views"][-1]["photo"]["show_model"]
    assert request(route + "/command", {"op": "undo"})["views"][-1] == view

    encoded = quote(json.dumps(view["camera"]), safe="")
    data = request(route + f"/download?camera={encoded}")
    with ZipFile(io.BytesIO(data)) as archive:
        assert any(name.lower().startswith("textures/") and name.lower().endswith(".jpg")
                   for name in archive.namelist())
    reopened = request(route + "/open?name=Pavilion%20photo%20copy.igz", data,
                       "application/octet-stream")
    actual = reopened["views"][-1]
    assert reopened["current_view"] == actual["id"]
    assert actual["photo"] == view["photo"]
    assert actual["camera"]["roll_deg"] == pytest.approx(-roll, abs=1e-4)
    retrieved = QImage.fromData(request(route + f"/photo-image?view={actual['id']}"))
    assert retrieved == image
