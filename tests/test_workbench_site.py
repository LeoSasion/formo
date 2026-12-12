# SPDX-License-Identifier: GPL-3.0-or-later
"""WorkBench site coordinates, captured map bounds and geographic markup."""
from base64 import b64decode
from urllib.error import HTTPError

import pytest
from PySide6.QtGui import QColor, QImage

from core.scene import Scene
from formats import igz
from scripts import workbench_site
from scripts.formo_workbench import DEMO
from tests.test_formo_workbench import request_workbench  # noqa: F401


def test_site_anchor_capture_points_path_and_history(request_workbench, tmp_path):
    request = request_workbench
    opened = request("/api/session/open?name=Site%20copy.igz", DEMO.read_bytes(), "application/octet-stream")
    route = f"/api/session/{opened['session']}"

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    assert opened["site"]["origin"] is None
    local = {"mode": "local", "values": [10, 20, 3]}
    assert request(route + "/site-convert", local) == {"local": [10, 20, 3]}
    anchor = {"mode": "wgs84", "values": [31.2304, 121.4737]}
    capture = {"source": "osm", "zoom": 17,
               "bounds": [[31.2310, 121.4738], [31.2320, 121.4750]]}
    sited = command("site_location", position=anchor, capture=capture)
    origin = sited["site"]["origin"]
    assert origin["lat"] == 31.2304 and origin["lon"] == 121.4737
    assert origin["local"] == [0, 0, 0] and origin["zone"] == 51 and origin["northern"]
    assert sited["site"]["capture"]["source"] == "osm"
    center_x, center_y, half_width, half_height = sited["site"]["capture"]["patches"][0]
    assert center_x > half_width > 50 and center_y > half_height > 50
    assert sited["mesh"]["triangles"] == opened["mesh"]["triangles"]
    with pytest.raises(HTTPError, match="400"):
        command("site_location", position={"mode": "wgs84", "values": [32, 122]})
    assert command("undo")["site"] == opened["site"]
    assert command("redo")["site"] == sited["site"]

    projected = request(route + "/site-convert", local)
    second = {"mode": "utm", "zone": projected["zone"], "northern": projected["northern"],
              "values": [projected["easting"], projected["northing"]], "altitude": 3}
    assert request(route + "/site-convert", second)["local"] == pytest.approx([10, 20, 3], abs=0.002)
    command("site_point", name="Survey marker", position=local)
    path = [local, {"mode": "local", "values": [20, 20, 3]}, {"mode": "local", "values": [20, 30, 3]}]
    command("site_path", name="Boundary", points=path, closed=True)
    overlay = request(route + "/site-overlays")
    assert overlay["points"] == [{"position": [10, 20, 3], "name": "Survey marker"}]
    assert overlay["paths"] == [{"points": [node["values"] for node in path], "name": "Boundary", "closed": True}]
    command("undo")
    assert request(route + "/site-overlays")["paths"] == []
    command("redo")
    saved = tmp_path / "Project Site.igz"
    saved.write_bytes(request(route + "/download"))
    reopened = Scene()
    igz.load_into(reopened, saved)
    assert reopened.georef.lat == 31.2304 and reopened.tile_layer.source.id == "osm"
    assert reopened.geo_points[0].name == "Survey marker" and reopened.geo_paths[0].closed
    request(route + "/open?name=site.igz", saved.read_bytes(), "application/octet-stream")
    assert request(route + "/site-overlays") == overlay


def test_map_preview_uses_actual_tiles_and_places_without_network(tmp_path, monkeypatch):
    tile = QImage(256, 256, QImage.Format.Format_RGB32)
    tile.fill(QColor(60, 90, 125))
    tile_path = str(tmp_path / "fixture.png")
    assert tile.save(tile_path)
    tile_data = (tmp_path / "fixture.png").read_bytes()
    requests = []

    def payload(url, limit):
        requests.append(url)
        if "nominatim" in url:
            return b'[{"display_name":"Site test", "lat":"31", "lon":"121"}]'
        return tile_data

    monkeypatch.setattr(workbench_site, "_request", payload)
    monkeypatch.setattr(workbench_site, "default_cache_dir", lambda: tmp_path / "cache")
    monkeypatch.setattr(workbench_site, "_last_search", -100.0)
    workbench_site._search.cache_clear()
    assert workbench_site.search({"query": "Site test"}) == [{"name": "Site test", "lat": 31, "lon": 121}]
    assert "%20" in requests[0]
    args = {"source": "osm", "zoom": 16, "position": {"mode": "wgs84", "values": [31, 121]}}
    result = workbench_site.preview(Scene(), args)
    assert result["missing"] == 0 and "OpenStreetMap" in result["attribution"]
    image = QImage.fromData(b64decode(result["png"]))
    assert (image.width(), image.height()) == (512, 320)
    assert image.pixelColor(256, 160) == QColor(60, 90, 125)
    fetches = len(requests)
    workbench_site.preview(Scene(), args)
    assert len(requests) == fetches
