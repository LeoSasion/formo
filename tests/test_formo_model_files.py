# SPDX-License-Identifier: GPL-3.0-or-later
"""Actual workbench saves enter the same native engine in all local transports."""
import json
from pathlib import Path
import subprocess

import pytest

from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_data import GET, put


def example(tag):
    root = Path(__file__).resolve().parents[1] / "examples" / "model"
    return json.loads((root / f"{tag}.json").read_text(encoding="utf8"))["steps"]


def native_query(cli, path, steps):
    return execute_cli([cli, "run", "--open", path], recipe("query", steps))["results"]


@pytest.mark.parametrize("fmt", ["auto", "json"])
@pytest.mark.parametrize("tag", ["empty", "wall", "corner-walls", "courtyard", "level-source",
                                 "layers", "cylinder", "shared-columns", "column-grid"])
def test_native_open_preserves_real_saved_models_and_preferences(document, tmp_path, tag, fmt):
    cli, _ = binaries()
    scene = document.scene
    scene.units = {"length": "ft", "precision": 4, "decimal": ",", "volume": "ft3", "angle": "rad"}
    scene.dimension_style.update(color=[70, 86, 153], show_unit=False, base_step_mm=7.5)
    steps = example(tag) if tag != "empty" else []
    if steps:
        steps.append(put({'"楼"\\层': [None, True, 41, -1.25], "_njb": 7, "edges": [{"x": "A\tB"}]}))
        if tag == "shared-columns":
            steps.append({"op": "mirror", "axis": "x", "target": {"ref": "b"}, "at": 1000})
        created = apply(document, steps)
        assert created["ok"], created.get("error")
    src, dst = tmp_path / "初稿.fm", tmp_path / "新稿.fm"
    igz.save_scene(scene, src, fmt=fmt)
    saved = src.read_bytes()
    expected = json.loads(saved)
    if tag == "column-grid":
        assert len(saved) > 2 * 1024 * 1024
        assert len(expected["scene"]["groups"]) == 5001 and len(expected["scene"]["protos"]) == 1
    query = [{"op": "list", "limit": 3}, {"op": "layers"}, {"op": "materials"}, GET]
    if steps:
        last = {"id": scene.groups[-1].uid}
        query.append({"op": "get", "target": last})
    live = apply(document, query, action="query", access=False)
    assert live["ok"]
    assert native_query(cli, src, query) == json.loads(json.dumps(live["results"]))
    if steps:
        edit = {"op": "rename", "target": last, "name": '已改名 "甲"'}
        expected["scene"]["groups"][-1]["name"] = edit["name"]
    else:
        edit = put({"楼层": []})
        expected["scene"]["plugin_data"] = {"formo.plugin.v1/formo.levels": edit["value"]}
    made = execute_cli([cli, "run", "--open", src, "--output", dst], recipe("apply", [edit]))
    assert made["ok"] and src.read_bytes() == saved
    assert json.loads(dst.read_bytes()) == expected
    reopened = Document(dst)
    try:
        assert reopened.scene.units == scene.units
        assert reopened.scene.dimension_style == scene.dimension_style
        back = apply(reopened, query, action="query", access=False)
        assert back["ok"] and native_query(cli, dst, query) == json.loads(json.dumps(back["results"]))
        if tag in {"shared-columns", "column-grid"}:
            assert reopened.scene.groups[-1].mesh is reopened.scene.groups[0].mesh
    finally:
        reopened.close()


def test_workbench_file_is_private_for_mcp_and_can_be_replayed(document, tmp_path):
    cli, guest = binaries()
    assert apply(document, example("layers"))["ok"]
    path = tmp_path / "构件.fm"
    igz.save_scene(document.scene, path)
    data = path.read_bytes()
    query = recipe("query", [{"op": "list"}, {"op": "layers"}])
    expected = native_query(cli, path, query["steps"])
    with subprocess.Popen([cli, "mcp", "--open", path, "--plugin", guest, "--allow-modeling"],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        def send(body, command="formo_model"):
            msg = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": command, "arguments": body}}
            proc.stdin.write(json.dumps(msg).encode() + b"\n")
            proc.stdin.flush()
            return json.loads(proc.stdout.readline())["result"]["structuredContent"]
        try:
            start = send(query)
            assert start["results"] == expected
            uid = expected[0]["items"][0]["id"]
            edit = {"op": "rename", "target": {"id": uid}, "name": "改名"}
            bad = {"op": "assign_layer", "target": {"id": uid}, "layer": "不存在"}
            failed = send(recipe("apply", [edit, bad], start["revision"]))
            assert not failed["ok"] and failed["revision"] == start["revision"]
            assert send(query)["results"] == expected
            added = send({"action": "apply", "base": start["revision"], "arguments": {
                "length_mm": 4000, "thickness_mm": 200, "height_mm": 3000}}, "formo.example.wall")
            after = send(query)["results"]
            assert after[0]["items"][-1]["layer"] == "一层"
            assert after[0]["items"][-1]["id"] == added["events"][0]["changes"]["created"][0]
            undone = send(recipe("undo", base=added["revision"]))
            assert undone["ok"] and send(query)["results"] == expected
            assert send(recipe("redo", base=undone["revision"]))["ok"]
            assert send(query)["results"] == after
        finally:
            proc.stdin.close()
            assert proc.wait(10) == 0
    assert path.read_bytes() == data


def test_local_transports_refuse_unsupported_scene_without_creating_a_file(document, tmp_path):
    cli, _ = binaries()
    assert apply(document, example("courtyard"))["ok"]
    src = tmp_path / "saved.fm"
    igz.save_scene(document.scene, src)
    for field in ["views", "saved_views", "inner_ring"]:
        saved = json.loads(src.read_bytes())
        if field == "inner_ring":
            saved["scene"]["protos"][0]["faces"][0]["holes"][0].reverse()
        else:
            saved["scene"][field] = {"plan": True} if field == "views" else [{"name": "A"}]
        path, target = tmp_path / f"{field}.fm", tmp_path / f"{field}-copy.fm"
        data = json.dumps(saved, ensure_ascii=False).encode()
        path.write_bytes(data)
        for mode in ["run", "stdio", "mcp"]:
            command = [cli, mode, "--open", path]
            if mode == "run":
                command += ["--output", target]
            result = subprocess.run(command, input=json.dumps(recipe("apply", example("wall"))).encode(),
                                    timeout=20, capture_output=True)
            assert result.returncode and b"Unsupported" in result.stderr
            assert path.read_bytes() == data and not target.exists()

def test_download_with_four_camera_slots_survives_model_edits(document, tmp_path):
    from scripts.formo_workbench import camera_home, checked_views_home, views_wire
    cli, _ = binaries()
    made = apply(document, example("wall"))
    uid = made["events"][0]["changes"]["created"][0]
    camera = camera_home({
        "target": [3.123456789012345, -2.0, 1.5], "distance": 35.24673, "yaw": 0.21, "pitch": 0.54,
        "fov_deg": 55.0, "perspective": True, "two_point": True,
        "roll_deg": 7.0, "frame_aspect": 16 / 9, "sensor": [23.6, 15.6], "shift_x": -0.13,
        "shift_y": 0.25, "clip_near": 0.03, "clip_far": 82.5,
        "composition_guide": "spiral", "composition_turn": 4,
    })
    home = checked_views_home({"layout": "four", "rows": [0.37, 0.57], "columns": 0.61, "panes": [
        {"locked": True, "camera": {**camera, "perspective": False}}, {"camera": camera}, None, None,
    ]})
    src, dst = tmp_path / "图纸.fm", tmp_path / "图纸2.fm"
    saved = document.download(camera, home)
    src.write_bytes(saved)
    expected = json.loads(saved)
    edit = {"op": "translate", "target": {"id": uid}, "delta": [1500, 0, 0]}
    execute_cli([cli, "run", "--open", src, "--output", dst], recipe("apply", [edit]))
    expected["scene"]["groups"][0]["xform"][12] += 1.5
    assert src.read_bytes() == saved and json.loads(dst.read_bytes()) == expected
    back = Document(dst)
    try:
        assert camera_home(back.scene.camera_home) == camera
        assert views_wire(back.scene.views_home) == views_wire(document.scene.views_home)
        assert back.scene.groups[0].uid == uid
    finally:
        back.close()
    for n, (path, bad) in enumerate([
        (["camera", "lens", "unknown"], 1),
        (["camera", "distance"], 0),
        (["views", "columns"], -0.5),
        (["views", "panes", 1, "camera", "fov_deg"], 180),
        (["views", "pane_styles", "0"], {"style": {"face_mode": "wireframe"}}),
    ]):
        file = tmp_path / f"extra{n}.fm"
        tree = json.loads(saved)
        value = tree["scene"]
        for key in path[:-1]:
            value = value[key]
        value[path[-1]] = bad
        file.write_bytes(json.dumps(tree).encode())
        rejected = subprocess.run([cli, "stdio", "--open", file], input=b"", capture_output=True, timeout=20)
        assert rejected.returncode != 0 and b"Unsupported" in rejected.stderr
