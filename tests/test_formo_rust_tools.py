# SPDX-License-Identifier: GPL-3.0-or-later
"""The workbench input layer and explicit Rust command create the same document."""
import json
import os
from pathlib import Path
import subprocess
from urllib.parse import urlsplit

import pytest

from tests.test_formo_model_api import binaries, execute_cli, recipe
from tests.test_formo_model_topology import meshes
from tests.test_formo_native_save import connect
from tests.test_formo_workbench import request_workbench  # noqa: F401

NAME = "formo.tools.wall"
WINDOW_DATA = Path(__file__).with_name("data") / "standalone"
ARGS = {"name": "绘制墙体", "start_mm": [0, 0, 0], "end_mm": [3750, 0, 0],
        "height_mm": 3000, "thickness_mm": 200}


def guest():
    wasm = os.environ.get("FORMO_WALL_TOOL_WASM")
    if not wasm:
        pytest.skip("Build formo_wall_tool for WASM and set FORMO_WALL_TOOL_WASM")
    assert Path(wasm).is_file()
    return wasm


def command(action, base=None, **changes):
    return {"action": action, "arguments": {**ARGS, **changes}, **({"base": base} if base else {})}


def query(uid):
    target = {"id": uid}
    return recipe("query", [meshes(target), {"op": "measure", "target": target}])


def comparable(result, uid):
    graph, summary = result["results"]
    item, = graph["instances"]
    assert item["object"].pop("id") == uid
    # The other entries create independent documents. Normalize occurrence
    # identity only, after checking it. The ordered graph stamp must match.
    handle = item["handle"]
    assert handle.pop("path") == [uid]
    assert len(handle.pop("owner")) == len(handle["stamp"]) == 32
    assert summary.pop("id") == uid
    assert summary["geometry"]["faces"] == 6
    return graph, summary


def test_tool_metadata_read_only_start_and_invalid_arguments():
    cli, _ = binaries()
    spec = execute_cli([cli, "schema", "--plugin", guest(), "--command", NAME], None)
    assert spec["_meta"]["formo/tool"]["options"]["type"] == "object"
    assert spec["_meta"]["formo/tool"]["coalesce_moves"] is True
    assert spec["_meta"]["formo/execution"] == "tool"
    assert spec["_meta"]["formo/abi"] == 2 and spec["_meta"]["formo/model"] == 1
    with connect("--plugin", guest()) as call:
        schema = call(method="tools/list")["tools"]
        tool = next(t for t in schema if t["name"] == NAME)
        assert "apply" not in tool["inputSchema"]["properties"]["action"]["enum"]
        assert call(NAME, command("apply"))["error"]["code"] == "permission"
        assert call(NAME, command("preview", end_mm=[1, 1, 100]))["error"]["code"] == "wall"
        assert call(NAME, command("preview", start_mm=ARGS["end_mm"]))["error"]["code"] == "wall"
        assert call(NAME, command("preview", grant=True))["error"]["code"] == "plugin_arguments"
        assert call(NAME, command("preview"))["ok"]
        assert not call(body=recipe("query", [{"op": "list"}]))["results"][0]["items"]


def test_diagonal_wall_via_cli_and_mcp_is_atomic_and_survives_reopen(tmp_path):
    cli, _ = binaries()
    path = tmp_path / "斜墙.fm"
    dims = {"start_mm": [-1000, 2000, 1500], "end_mm": [3000, 5000, 1500], "thickness_mm": 250}
    flags = ["--plugin", guest()]
    saved = execute_cli([cli, "run", *flags, "--command", NAME, "--output", path], command("apply", **dims))
    assert saved["ok"], saved.get("error")
    uid, = saved["events"][0]["changes"]["created"]
    raw = execute_cli([cli, "run", "--open", path], query(uid))
    expected = comparable(raw, uid)
    with connect(*flags, "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        dry = call(NAME, command("preview", base, **dims))
        assert dry["ok"] and dry["revision"] == base and not dry["events"]
        result = call(NAME, command("apply", base, **dims))
        assert result["ok"] and len(result["events"]) == 1
        key, = result["events"][0]["changes"]["created"]
        actual = call(body=query(key))
        owner = actual["results"][0]["instances"][0]["handle"]["owner"]
        assert comparable(actual, key) == expected
        assert call(NAME, command("apply", base, **dims))["error"]["code"] == "conflict"
        back = call(body=recipe("undo", base=result["revision"]))
        assert not call(body=recipe("query", [{"op": "list"}]))["results"][0]["items"]
        assert call(body=recipe("redo", base=back["revision"]))["ok"]
        again = call(body=query(key))
        assert again["results"][0]["instances"][0]["handle"]["owner"] == owner
        assert comparable(again, key) == expected


@pytest.mark.parametrize("survey", [False, True])
def test_egui_input_and_confirmation_match_the_headless_command(request_workbench, tmp_path, survey):
    modules, options = [guest()], {}
    if survey:
        path = os.environ.get("FORMO_SURVEY_WASM")
        if not path:
            pytest.skip("Build formo_survey for WASM and set FORMO_SURVEY_WASM")
        assert Path(path).is_file()
        modules.append(path)
        options = {"end_mm": [500, 500, 0]}
    binary = os.environ.get("FORMO_WORKBENCH_TESTS")
    if not binary:
        pytest.skip("Set FORMO_WORKBENCH_TESTS to the desktop library test executable")
    web = request_workbench
    headers = {"X-Formo-Client": "desktop"}
    state = web("/api/session?sync=1", {"kind": "new"}, **headers)
    env = {**os.environ, "FORMO_WASM_PLUGINS": os.pathsep.join(modules),
           "FORMO_WASM_ALLOW_MODELING": "1", "FORMO_TEST_SESSION": state["session"],
           "FORMO_TEST_LOOPBACK_PORT": str(urlsplit(web.base).port), "FORMO_TEST_REVISION": state["revision"]}
    test = "app::python_console::tools::tests::live_desktop_" + ("grid" if survey else "tool")
    run = subprocess.run([binary, "--ignored", "--exact", test], env=env, capture_output=True, timeout=55)
    assert run.returncode == 0 and b"1 passed" in run.stdout, "Desktop tool replay failed"
    route = "/api/session/" + state["session"] + "/model"
    item, = web(route, recipe("query", [{"op": "list"}]), **headers)["results"][0]["items"]
    assert item["name"] == ARGS["name"]
    uid = item["id"]
    desktop = comparable(web(route, query(uid), **headers), uid)
    cli, _ = binaries()
    dest = tmp_path / "wall.fm"
    saved = execute_cli([cli, "run", "--plugin", guest(), "--command", NAME, "--output", dest], command("apply", **options))
    key, = saved["events"][0]["changes"]["created"]
    assert comparable(execute_cli([cli, "run", "--open", dest], query(key)), key) == desktop
    with connect("--plugin", guest(), "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        made = call(NAME, command("apply", base, **options))
        key, = made["events"][0]["changes"]["created"]
        assert comparable(call(body=query(key)), key) == desktop


def test_standalone_window_fm_matches_cli_and_mcp_after_reopen(tmp_path):
    """Compare a fresh desktop run when supplied, or the packaged desktop's real saved file."""
    sample = os.environ.get("FORMO_STANDALONE_WALL_FM", WINDOW_DATA / "wall.fm")
    cli, _ = binaries()
    src = Path(sample).resolve(strict=True)
    before = src.read_bytes()
    group, = json.loads(before)["scene"]["groups"]
    assert group["name"] == "SDK Wall"
    flags = ["--plugin", guest()]

    def reopened(path, uid):
        raw = execute_cli([cli, "run", "--open", path], query(uid))
        return comparable(raw, uid)

    expected = reopened(src, group["uid"])
    standalone = tmp_path / "CLI-墙体.fm"
    made = execute_cli([cli, "run", *flags, "--command", NAME, "--output", standalone],
                       command("apply", name=group["name"]))
    event, = made["events"]
    assert event["source"] == {"entry": "cli", "plugin_command": NAME}
    created, = event["changes"]["created"]
    assert reopened(standalone, created) == expected
    with connect(*flags) as call:
        state = call(body=recipe("query"))
        denied = call(NAME, command("apply", state["revision"], name=group["name"]))
        assert denied["error"]["code"] == "permission"
        assert call(body=recipe("query")) == state

    saved = tmp_path / "MCP-墙体.fm"
    with connect(*flags, "--allow-modeling", "--allow-save", "--output", saved) as call:
        start = call(body=recipe("query"))["revision"]
        args = command("preview", start, name=group["name"])
        dry = call(NAME, args)
        assert dry["ok"] and not dry["events"] and dry["revision"] == start
        request = dict(args, action="apply")
        made = call(NAME, request)
        event, = made["events"]
        assert event["source"] == {"entry": "mcp", "plugin_command": NAME}
        uid, = event["changes"]["created"]
        assert comparable(call(body=query(uid)), uid) == expected
        assert call(NAME, request)["error"]["code"] == "conflict"
        failed = call(body=recipe("apply", [
            {"op": "translate", "target": {"id": uid}, "delta": [1000, 0, 0]},
            {"op": "paint", "target": {"id": uid}, "material": "unregistered"},
        ], made["revision"]))
        assert not failed["ok"] and failed["error"]["step"] == 1
        assert failed["revision"] == made["revision"] and not failed["events"]
        assert comparable(call(body=query(uid)), uid) == expected
        back = call(body=recipe("undo", base=made["revision"]))
        assert back["events"][0]["changes"]["removed"] == [uid]
        assert not call(body=recipe("query", [{"op": "list"}]))["results"][0]["items"]
        redo = call(body=recipe("redo", base=back["revision"]))
        assert redo["events"][0]["changes"]["created"] == [uid]
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert reopened(saved, uid) == expected
    assert src.read_bytes() == before


def test_native_palette_window_and_plugin_writes_match_byte_for_byte(tmp_path):
    """Use consecutive saves from the actual standalone desktop, including its camera and ID."""
    cli, wasm = binaries()
    wall, blue, brown = [WINDOW_DATA / name for name in ("wall.fm", "painted.fm", "recolored.fm")]
    original, painted, recolored = [p.read_bytes() for p in (wall, blue, brown)]
    group, = json.loads(original)["scene"]["groups"]
    target = {"id": group["uid"]}
    name = "蓝釉"

    def scene_after(rgb):
        doc = json.loads(original)
        color = [v / 255 for v in rgb]
        doc["scene"]["materials"] = [{"name": name, "color": color}]
        doc["scene"]["groups"][0]["material"] = {"mat": name, "color": color}
        return doc

    assert json.loads(painted) == scene_after([23, 92, 148])
    assert json.loads(recolored) == scene_after([133, 77, 49])
    make = [{"op": "define_material", "name": name, "rgb": [23, 92, 148]},
            {"op": "edit_objects", "targets": [target], "edit": {"op": "paint", "material": name}}]
    selected = tmp_path / "材质与选中.fm"
    made = execute_cli([cli, "run", "--open", wall, "--output", selected], recipe("apply", make))
    event, = made["events"]
    assert event["changes"]["materials_added"] == [name]
    assert event["changes"]["updated"] == [target["id"]]
    assert selected.read_bytes() == painted

    command_name = "formo.example.recolor"
    change = {"action": "apply", "arguments": {"colors": [{"name": name, "rgb": [133, 77, 49]}]}}
    flags = ["--open", blue, "--plugin", wasm]
    saved = tmp_path / "CLI全局.fm"
    done = execute_cli([cli, "run", *flags, "--command", command_name, "--output", saved], change)
    change_set = done["events"][0]["changes"]
    assert change_set["materials_updated"] == [name] and not change_set["updated"]
    assert saved.read_bytes() == recolored
    palette = recipe("query", [{"op": "materials"}, {"op": "get", "target": target}])
    with connect(*flags) as call:
        read = call(body=palette)
        assert call(command_name, dict(change, base=read["revision"]))["error"]["code"] == "permission"
        assert call(body=palette) == read
    copied = tmp_path / "MCP全局.fm"
    with connect(*flags, "--allow-modeling", "--allow-save", "--output", copied) as call:
        read = call(body=palette)
        request = dict(change, base=read["revision"])
        preview = call(command_name, dict(request, action="preview"))
        assert preview["ok"] and not preview["events"] and call(body=palette) == read
        changed = call(command_name, request)
        event, = changed["events"]
        assert event["source"] == {"entry": "mcp", "plugin_command": command_name}
        assert event["changes"] == change_set
        assert call(command_name, request)["error"]["code"] == "conflict"
        undo = call(body=recipe("undo", base=changed["revision"]))
        assert call(body=palette)["results"] == read["results"]
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert copied.read_bytes() == recolored
    assert [p.read_bytes() for p in (wall, blue, brown)] == [original, painted, recolored]


def test_two_window_courtyard_keeps_the_thickness_anchors_and_paint_after_another_edit(tmp_path):
    cli, _ = binaries()
    source = WINDOW_DATA / "courtyard.fm"
    original = source.read_bytes()
    model = json.loads(original)["scene"]
    group, = model["groups"]
    target = {"id": group["uid"]}
    assert len(model["protos"][0]["faces"][0]["holes"]) == 2
    assert group["material"] == {"mat": "浅陶", "color": [195 / 255, 69 / 255, 39 / 255]}
    query = recipe("query", [{"op": "list_dimensions", "limit": 1},
                             {"op": "read_mesh_attributes", "targets": [target]}])
    before = execute_cli([cli, "run", "--open", source], query)["results"]
    dimension, = before[0]["items"]
    assert dimension["paths"] == [[group["uid"]], [group["uid"]]]
    assert dimension["length_m"] == pytest.approx(0.325, abs=5e-7)
    attrs = before[1]["definitions"][0]["attributes"]
    assert attrs["edges"] == [{"edge": 0, "layer": "边线", "material": "浅陶"}]
    assert attrs["faces"][0]["back_material"] == "木纹色"
    dst = tmp_path / "再改厚.fm"
    with connect("--open", source, "--allow-modeling", "--allow-save", "--output", dst) as call:
        live = call(body=query)
        assert live["results"] == before
        edit = {"op": "set_height", "target": target, "height": 400}
        changed = call(body=recipe("apply", [edit], live["revision"]))
        assert changed["ok"] and call("save_document", {"base": changed["revision"]})["saved"]
    after = execute_cli([cli, "run", "--open", dst], query)["results"]
    assert after[0]["items"][0]["length_m"] == pytest.approx(0.4, abs=5e-7)
    assert after[0]["items"][0]["paths"] == dimension["paths"]
    assert after[1]["definitions"][0]["attributes"] == attrs
    saved = json.loads(dst.read_bytes())["scene"]
    for key in ("groups", "materials", "layers", "camera", "views"):
        assert saved[key] == model[key]
    assert original == source.read_bytes()


def test_two_window_revised_building_reopens_and_reverts_the_window_with_its_anchors(tmp_path):
    """Real UI save after adding a dimension and changing both the window and the door."""
    cli, _ = binaries()
    source = WINDOW_DATA / "revised-building.fm"
    original = source.read_bytes()
    model = json.loads(original)["scene"]
    ids = {g["name"]: g["uid"] for g in model["groups"]}
    north, south = ({"id": ids[name]} for name in ("北墙", "南墙"))

    def across(target, points):
        return {"op": "cast_rays", "targets": [target], "rays": [
            {"origin": [x, 7000, z], "direction": [0, -1, 0]} for x, z in points
        ]}

    def hits(value):
        return [row is not None for row in value["items"]]

    query = recipe("query", [
        {"op": "list_dimensions", "limit": 10},
        across(north, [(2300, 700), (5450, 1500), (2800, 1700), (3000, 3400)]),
        across(south, [(3350, 700), (3800, 2200), (3900, 10), (5000, 700)]),
        {"op": "inspect", "target": north},
        {"op": "inspect", "target": south},
    ])
    before = execute_cli([cli, "run", "--open", source], query)["results"]
    assert hits(before[1]) == [False, True, False, True]
    assert hits(before[2]) == [False, False, False, True]
    assert all(row["topology"]["watertight"] for row in before[3:])
    dimensions = before[0]["items"]
    assert len(dimensions) == 4
    assert dimensions[-1]["paths"] == [[ids["北墙"]]] * 2
    assert dimensions[-1]["length_m"] == pytest.approx(3.6, abs=5e-7)
    dst = tmp_path / "恢复原窗.fm"
    with connect("--open", source, "--allow-modeling", "--allow-save", "--output", dst) as call:
        state = call(body=query)
        assert state["results"] == before
        edit = {"op": "resize_prism", "target": north, "x": [0, 2500, 5500, 8000],
                "y": [0, 900, 2400, 3200], "height": 200}
        changed = call(body=recipe("apply", [edit], state["revision"]))
        event, = changed["events"]
        assert event["changes"]["updated"] == [ids["北墙"]]
        assert call("save_document", {"base": changed["revision"]})["saved"]
    after = execute_cli([cli, "run", "--open", dst], query)["results"]
    assert hits(after[1]) == [True, False, False, False]
    assert after[2] == before[2] and after[4] == before[4]
    assert after[3]["topology"]["watertight"]
    assert after[0]["items"][:-1] == dimensions[:-1]
    assert after[0]["items"][-1]["length_m"] == pytest.approx(3.2, abs=5e-7)
    assert after[0]["items"][-1]["paths"] == dimensions[-1]["paths"]
    saved = json.loads(dst.read_bytes())["scene"]
    for key in ("groups", "materials", "layers", "camera", "views"):
        assert saved[key] == model[key]
    assert original == source.read_bytes()
