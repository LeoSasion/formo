"""Document units of the shared desktop and browser workbench."""
import json
import math
from threading import Thread
from urllib.error import HTTPError
from urllib.request import Request, urlopen

import pytest
from PySide6.QtCore import QSettings
from PySide6.QtGui import QVector3D

from core import units
from core.dimension import Dimension
from core.scene import Scene
from formats import igz
from scripts import formo_workbench as workbench


@pytest.fixture
def unit_api(tmp_path, monkeypatch):
    store = str(tmp_path / "preferences.ini")
    monkeypatch.setattr(workbench, "workbench_preferences",
                        lambda: QSettings(store, QSettings.Format.IniFormat))
    with workbench.WorkbenchServer(0, None) as server:
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()

        def call(route, data=None, mime="application/json"):
            headers = {}
            if data is not None:
                if mime == "application/json":
                    data = json.dumps(data).encode()
                headers["Content-Type"] = mime
            with urlopen(Request(server.origin + route, data=data, headers=headers),
                         timeout=5) as response:
                if response.headers.get_content_type() == "application/json":
                    return json.load(response)
                return response.read()

        try:
            yield call
        finally:
            server.shutdown()
            thread.join(5)


def test_pavilion_units_update_existing_annotation_and_round_trip(unit_api, tmp_path):
    request = unit_api
    fixture = Scene()
    igz.load_into(fixture, workbench.DEMO)
    fixture.dimensions.append(Dimension(QVector3D(0, 0, 0), QVector3D(2.5, 0, 0),
                                        QVector3D(0, -1, 0), text="Span <>"))
    fixture.dimension_style.update(units="cm", decimals=1)
    model = tmp_path / "Pavilion dimension copy.igz"
    igz.save_scene(fixture, model)
    opened = request("/api/session/open?name=Pavilion%20copy.igz", model.read_bytes(),
                     "application/octet-stream")
    route = "/api/session/" + opened["session"]
    assert opened["units"]["settings"] == {"length": "mm", "precision": 0}
    assert opened["mesh"]["dimensions"][0]["label"] == "Span 250.0 cm"
    settings = {"length": "ft-in-frac", "precision": 3, "area": "m2", "area_precision": 2,
                "volume": "l", "volume_precision": 0, "angle": "rad", "angle_precision": 3,
                "decimal": ","}
    changed = request(route + "/command", {"op": "units_set", "settings": settings})
    assert changed["units"]["settings"] == settings
    assert changed["units"]["length"]["denominator"] == 32
    assert changed["units"]["angle_hint"] == "0,785 rad"
    expected = "Span " + units.fmt_len_with(2.5, settings)
    assert changed["mesh"]["dimensions"][0]["label"] == expected
    assert changed["mesh"]["triangles"] == opened["mesh"]["triangles"]
    assert changed["mesh"]["dimensions"][0]["line"] == opened["mesh"]["dimensions"][0]["line"]
    assert request(route + "/command", {"op": "undo"})["mesh"]["dimensions"][0]["label"] == "Span 250.0 cm"
    assert request(route + "/command", {"op": "redo"})["mesh"]["dimensions"][0]["label"] == expected
    reopened = request(route + "/open?name=Reopened.igz", request(route + "/download"),
                       "application/octet-stream")
    assert reopened["units"]["settings"] == settings
    # Editing IDs belong to the loaded document. All other fields must round-trip.
    original, = changed["mesh"]["dimensions"]
    restored, = reopened["mesh"]["dimensions"]
    assert original["id"] == opened["mesh"]["dimensions"][0]["id"]
    assert restored["id"] == reopened["annotations"]["dimensions"][0]["id"]
    assert restored == {**original, "id": restored["id"]}


def test_unit_inputs_use_document_defaults_and_honor_explicit_suffixes(unit_api):
    request = unit_api
    demo = request("/api/session", {})
    route = "/api/session/" + demo["session"]

    def values(kind, *fields):
        return request(route + "/unit-values", {"kind": kind, "values": fields})["values"]

    assert values("length", "1,5", "1m 20", '5’3½”') == pytest.approx(
        [0.0015, 1.2, 5 * 0.3048 + 3.5 * 0.0254])
    assert values("length", "3 m²", "n/a") == [None, None]
    settings = {"length": "ft-in-frac", "precision": 2, "angle": "rad",
                "area": "m2", "area_precision": 1, "decimal": ","}
    request(route + "/command", {"op": "units_set", "settings": settings})
    assert values("length", "2.5", "2.5 m", '1 3/4"') == pytest.approx([0.0635, 2.5, 0.04445])
    assert values("angle", "1,25", "90°", "100 gon") == pytest.approx(
        [1.25, math.pi / 2, math.pi / 2])
    assert request(route + "/unit-preview", {"settings": settings, "length": 0.3048,
                                           "area": 2.5})["text"] == "1'0\"  ·  2,5 m²"
    with pytest.raises(HTTPError, match="400"):
        request(route + "/command", {"op": "units_set",
                                      "settings": {"length": "mm", "precision": 7}})


def test_new_defaults_leave_open_and_old_documents_in_their_own_units(unit_api, tmp_path):
    request = unit_api
    current = request("/api/session", {})
    route = "/api/session/" + current["session"]
    catalog = request(route + "/unit-defaults")
    assert catalog["settings"] == units.DEFAULT_MODEL_UNITS
    assert "ft-in-frac" in catalog["catalog"]["length"]
    default = {"length": "cm", "precision": 1, "volume": "l"}
    assert request(route + "/unit-defaults", default)["saved"]
    assert request(route + "/unit-defaults")["settings"] == default
    assert request(route)["units"]["settings"] == {"length": "mm", "precision": 0}
    created = request("/api/session", {"kind": "new"})
    assert created["units"]["settings"] == default
    assert not created["can_undo"]
    old = tmp_path / "Legacy metres.igz"
    igz.save_scene(Scene(), old)
    back = request("/api/session/open?name=Legacy.igz", old.read_bytes(),
                   "application/octet-stream")
    assert back["units"]["settings"] == units.DEFAULT_MODEL_UNITS
