"""The Qt IGZ view fields, pane styles, and one model history."""
import json
from urllib.parse import urlencode

import pytest

from core.scene import Scene
from formats import igz
from scripts.formo_workbench import DEMO
from tests.test_formo_workbench import request_workbench  # noqa: F401


def test_view_layout_and_pane_styles_round_trip_without_changing_main_view(request_workbench, tmp_path):
    request = request_workbench
    opened = request("/api/session/open?name=Pavilion.igz", DEMO.read_bytes(), "application/octet-stream")
    route = f"/api/session/{opened['session']}"
    assert opened["views_home"] is None
    main = opened["mesh"]["camera_home"]
    top = {**main, "yaw": -1.5707963, "pitch": 1.5707963, "perspective": False}
    home = {"layout": "four", "columns": 0.61, "rows": [0.37, 0.57], "panes": [
        {"camera": top, "locked": True}, {"camera": main}, None, None]}

    def command(op, **args):
        return request(route + "/command", {"op": op, **args})

    drawn = command("appearance_set", pane=0, style={"face_mode": "wireframe"})
    assert drawn["mesh"]["appearance"] == opened["mesh"]["appearance"]
    assert drawn["pane_appearance"]["0"]["render"]["face_mode"] == "wireframe"
    assert command("undo")["pane_appearance"] == {}
    assert command("redo")["pane_appearance"] == drawn["pane_appearance"]
    saved = command("scene_add", pane=0, name="Pane plan", camera=top)
    view = saved["views"][-1]
    assert saved["pane_views"]["0"] == view["id"] and not view["camera"]["perspective"]
    assert saved["current_view"] == opened["current_view"]
    shown = command("scene_show", pane=2, id=view["id"])
    assert shown["pane_appearance"]["2"]["render"]["face_mode"] == "wireframe"
    assert shown["mesh"]["appearance"] == opened["mesh"]["appearance"]

    data = request(route + "/download?" + urlencode({"camera": json.dumps(main), "views": json.dumps(home)}))
    path = tmp_path / "four.igz"
    path.write_bytes(data)
    scene = Scene()
    igz.load_into(scene, path)
    assert scene.views_home["rows"] == home["rows"]
    assert scene.views_home["columns"] == home["columns"]
    assert scene.views_home["panes"][0]["locked"] is True
    assert scene.camera_home["perspective"] is True
    reopened = request("/api/session/open?name=Four.igz", data, "application/octet-stream")
    assert reopened["views_home"]["layout"] == "four"
    assert reopened["pane_appearance"]["0"]["render"]["face_mode"] == "wireframe"
    saved_without_changing_layout = request(f"/api/session/{reopened['session']}/download")
    path.write_bytes(saved_without_changing_layout)
    second = Scene()
    igz.load_into(second, path)
    assert second.views_home == scene.views_home


def test_split_versions_keep_independent_row_ratios_and_old_default():
    from scripts.formo_workbench import checked_views_home

    assert checked_views_home(None) is None
    home = {"layout": "three_mirror", "columns": .42, "rows": [.39, .51]}
    assert checked_views_home(home) == home
    with pytest.raises(ValueError):
        checked_views_home({**home, "rows": [1.5, .5]})
