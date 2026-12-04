# SPDX-License-Identifier: GPL-3.0-or-later
"""Survey terrain and true station elevations through the workbench service."""
import csv
import io

import pytest

from core.scene import Scene
from formats import igz
from scripts.formo_workbench import DEMO
from tests.test_formo_workbench import request_workbench  # noqa: F401


def test_survey_tin_profiles_and_contours_reopen_with_pavilion(request_workbench, tmp_path):
    request = request_workbench
    source = tmp_path / "Courtyard Pavilion copy.igz"
    source.write_bytes(DEMO.read_bytes())
    original = request("/api/session/open?name=Pavilion%20copy.igz", source.read_bytes(),
                       "application/octet-stream")
    route = f"/api/session/{original['session']}"

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    # The surveyed plane is z = .2(x - 20) + .1y, beside the Pavilion.
    survey = (b"Point,Northing,Easting,Elevation\nP1,0,20,0\nP2,0,80,12\n"
              b"P3,60,80,18\nP4,60,20,6\nP5,30,50,9\n")
    raised = request(route + "/terrain-import?name=survey.csv&coordinates=local", survey,
                     "application/octet-stream")
    surface, = raised["terrain"]["surfaces"]
    ident = surface["id"]
    assert raised["selected"] == ident
    assert surface["source"] == "survey.csv" and surface["points"] == 5
    assert len(raised["mesh"]["triangles"]) > len(original["mesh"]["triangles"])
    levels = {round(edge["points"][0][2], 2) for edge in raised["mesh"]["edges"]
              if edge.get("decorative")}
    assert levels == set(range(1, 18))
    assert command("undo")["mesh"] == original["mesh"]
    assert command("redo")["terrain"]["surfaces"][0]["id"] == ident

    interval = command("terrain_settings", terrain_id=ident, spacing=3)
    assert {round(edge["points"][0][2], 2) for edge in interval["mesh"]["edges"]
            if edge.get("decorative")} == {3, 6, 9, 12, 15}
    off = command("terrain_settings", terrain_id=ident, show_contours=False)
    assert not any(edge.get("decorative") for edge in off["mesh"]["edges"])
    assert command("undo")["mesh"] == interval["mesh"]

    created = command("terrain_profile_add", terrain_id=ident, points=[[25, 30, 0], [75, 30, 0]])
    description, = created["terrain"]["profiles"]
    profile_id = description["id"]
    assert description["name"] == "A–A′"
    profile = request(route + f"/terrain-profile?id={profile_id}")
    assert profile["complete"] and profile["length"] == pytest.approx(50)
    assert profile["samples"][0]["elevation"] == pytest.approx(4)
    assert profile["samples"][25]["elevation"] == pytest.approx(9)
    assert profile["samples"][-1]["point"] == pytest.approx([75, 30, 14])
    assert command("undo")["terrain"]["profiles"] == []
    assert command("redo")["terrain"]["profiles"] == [description]
    exported = request(route + f"/terrain-profile-csv?id={profile_id}").decode("utf-8")
    assert "heights are relative" in exported
    records = list(csv.DictReader(io.StringIO("\n".join(line for line in exported.splitlines()
                                                       if not line.startswith("#")))))
    assert records[-1] == {"station_m": "50.000", "x_m": "75.000", "y_m": "30.000",
                           "elevation_m": "14.000"}

    saved = tmp_path / "Pavilion Terrain.igz"
    saved.write_bytes(request(route + "/download"))
    model = Scene()
    igz.load_into(model, saved)
    assert len(model.geo_points) == 5
    assert model.geo_paths[0].terrain_uid == ident
    assert model.geo_paths[0].uid == profile_id
    reopened = request("/api/session/open?name=Terrain.igz", saved.read_bytes(), "application/octet-stream")
    assert reopened["terrain"]["surfaces"][0]["spacing"] == 3
    assert reopened["terrain"]["profiles"] == [description]
    reopened_route = f"/api/session/{reopened['session']}"
    assert request(reopened_route + f"/terrain-profile?id={profile_id}") == profile


def test_survey_utm_profile_reports_source_vertical_reference(request_workbench):
    request = request_workbench
    model = request("/api/session", {"kind": "new"})
    route = f"/api/session/{model['session']}"
    survey = (b"P1;8600000;500000;1250\nP2;8600000;500020;1260\n"
              b"P3;8600020;500020;1260\nP4;8600020;500000;1250\n")
    result = request(route + "/terrain-import?coordinates=utm&zone=18&northern=false&name=utm.csv",
                     survey, "application/octet-stream")
    ident = result["terrain"]["surfaces"][0]["id"]
    assert result["terrain"]["datum"] == {"zone": 18, "northern": False}
    profile = request(route + "/command", {"op": "terrain_profile_add", "terrain_id": ident,
                                           "points": [[2, 10, 0], [18, 10, 0]]})
    profile_id = profile["terrain"]["profiles"][0]["id"]
    sampled = request(route + f"/terrain-profile?id={profile_id}")
    assert sampled["samples"][0]["elevation"] == pytest.approx(1251)
    assert sampled["samples"][0]["point"][2] == pytest.approx(1)
    data = request(route + f"/terrain-profile-csv?id={profile_id}").decode("utf-8")
    assert "vertical reference of the source CSV" in data
    assert "scene Z=0 is at 1250.000 m" in data


def test_scene_recall_refreshes_terrain_layer_contours(request_workbench):
    request = request_workbench
    opened = request("/api/session", {"kind": "new"})
    route = f"/api/session/{opened['session']}"
    terrain = request(route + "/terrain-import?name=ground.csv",
                      b"P1;0;0;0\nP2;0;20;10\nP3;20;20;10\nP4;20;0;0\n",
                      "application/octet-stream")

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    camera = {"target": [0, 0, 0], "distance": 10, "yaw": 0, "pitch": 0.5,
              "fov_deg": 45, "perspective": True}
    command("layer_add", name="Terrain")
    command("object_layer", id=terrain["selected"], layer="Terrain")
    shown = command("scene_add", name="Shown", camera=camera)["current_view"]
    command("layer_visible", layer="Terrain", visible=False)
    hidden = command("scene_add", name="Hidden", camera=camera)["current_view"]

    visible_mesh = command("scene_show", id=shown)["mesh"]
    assert visible_mesh["triangles"]
    assert any(edge.get("decorative") for edge in visible_mesh["edges"])
    hidden_mesh = command("scene_show", id=hidden)["mesh"]
    assert not hidden_mesh["triangles"]
    assert not any(edge.get("decorative") for edge in hidden_mesh["edges"])
