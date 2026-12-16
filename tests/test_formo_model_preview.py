# SPDX-License-Identifier: GPL-3.0-or-later
"""Selected geometry is projected by one Rust path regardless of the host."""
from base64 import b64decode
import json
from pathlib import Path
import struct
import subprocess

from PySide6.QtGui import QImage, QVector3D
import pytest

from formats import igz
from tests.test_formo_model_api import WALL, apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_wasm_plugins import modules

EXAMPLES = Path(__file__).resolve().parents[1] / "examples" / "model"


def read(name):
    return json.loads((EXAMPLES / (name + ".json")).read_text(encoding="utf8"))


def decoded(row, view, size):
    assert row["kind"] == "render_selection" and row["view"] == view and row["size"] == size
    raw = b64decode(row["png_base64"], validate=True)
    assert raw.startswith(b"\x89PNG\r\n\x1a\n") and struct.unpack(">II", raw[16:24]) == (size, size)
    image = QImage.fromData(raw)
    assert not image.isNull() and image.width() == image.height() == size
    return raw


def test_open_selection_in_workbench_cli_and_read_only_plugin(document, tmp_path):
    cli, _, inspector = modules()
    source = read("shared-columns")
    query = read("preview-selection")
    made = apply(document, source["steps"])
    ids = made["events"][0]["changes"]["created"]
    state = document.revision, document.history.state
    model = tmp_path / "共享.fm"
    igz.save_scene(document.scene, model)
    before = model.read_bytes()
    actual = apply(document, query["steps"], action="query", access=False)
    assert actual["ok"] and not actual["events"]
    view = actual["results"][-1]
    assert view["ids"] == ids
    raw = decoded(view, "iso", 512)
    assert state == (document.revision, document.history.state)

    dest = tmp_path / "三柱.PNG"
    run = [cli, "run", "--open", model]
    preview = execute_cli([*run, "--output", dest], query)
    assert preview["results"][-1] == view and dest.read_bytes() == raw
    other = tmp_path / "插件.png"
    args = {"targets": [{"id": uid} for uid in ids], "view": "iso", "size": 512}
    plugin = execute_cli([*run, "--output", other, "--plugin", inspector, "--command",
                          "formo.inspect.preview"], {"action": "query", "arguments": args})
    assert plugin["results"] == [view] and other.read_bytes() == raw
    assert model.read_bytes() == before

    denied = tmp_path / "denied.png"
    for path, body in [(dest, recipe("query", [{"op": "render", "target": {"id": ids[0]}}])),
                       (denied, recipe("query", [{"op": "render_selection", **args}, {"op": "list"}])),
                       (denied, recipe("query", [{"op": "render_selection", **dict(args, view="rear")}]))]:
        bad = subprocess.run([*run, "--output", path], input=json.dumps(body).encode(),
                             capture_output=True, timeout=20)
        assert bad.returncode != 0 and not denied.exists()
        assert dest.read_bytes() == raw and model.read_bytes() == before


def test_asymmetric_selection_projects_seven_views_and_does_not_publish_a_preview(document, tmp_path):
    cli, _, _ = modules()
    steps = WALL + [{"op": "box", "origin": [3500, 200, 0], "as": "side", "size": [300, 2000, 2100]}]
    targets = [{"ref": "side"}, {"ref": "wall"}]
    images = set()
    for view in ("front", "back", "top", "right", "left", "iso", "quad"):
        sequence = steps + [{"op": "render_selection", "targets": targets, "size": 129, "view": view}]
        pending = apply(document, sequence, action="preview", access=False)
        assert pending["ok"] and not pending["events"]
        row = pending["results"][-1]
        assert row["ids"] == ["preview:1", "preview:0"]
        raw = decoded(row, view, 129)
        images.add(raw)
        out = tmp_path / (view + ".png")
        native = execute_cli([cli, "run", "--output", out], recipe("preview", sequence))
        assert native["results"][-1] == row and out.read_bytes() == raw
    assert len(images) == 7
    assert not document.scene.groups and not document.history.undo_stack


@pytest.mark.parametrize("size", [127, 513])
def test_invalid_preview_does_not_commit_any_part_of_the_recipe(document, size):
    reply = apply(document, WALL + [{"op": "render_selection", "targets": [{"ref": "wall"}], "size": size}])
    assert reply["error"]["code"] == "limit" and not reply["results"] and not reply["events"]
    assert not document.scene.groups and not document.history.undo_stack


def test_read_locked_placements_but_report_a_loose_edge_without_mutating(document):
    steps = WALL + [{"op": "rectangle", "name": "Sheet", "size": [1400, 4000]}]
    assert apply(document, steps)["ok"]
    a, b = document.scene.groups
    a.locked = True
    query = {"op": "render_selection", "targets": [{"id": a.uid}, {"id": b.uid}]}
    ok = apply(document, [query], action="query", access=False)
    assert ok["ok"] and ok["results"][0]["ids"] == [a.uid, b.uid]
    wire = b.mesh.add_edge(QVector3D(5, 5, 0), QVector3D(6, 6, 0))
    state = document.revision, document.history.state
    result = apply(document, [{"op": "rename", "target": {"id": b.uid}, "name": "Pending"}, query])
    assert result["error"]["code"] == "faces_required" and result["error"]["item"] == 1
    assert not result["events"] and not result["results"] and b.name == "Sheet"
    assert wire in b.mesh.edges and a.locked and state == (document.revision, document.history.state)


def test_discovery_distinguishes_edit_and_preview_budgets():
    cli, _, inspector = modules()
    tools = execute_cli([cli, "schema", "--plugin", inspector], None)["tools"]
    schemas = {tool["name"]: tool["inputSchema"] for tool in tools}

    def check(schema, props, maximum):
        ref = props["targets"]["$ref"].split("/")[-1]
        explicit, filtered = schema["$defs"][ref]["anyOf"]
        assert explicit["maxItems"] == filtered["properties"]["expected"]["maximum"] == maximum

    model = schemas["formo_model"]
    steps = model["$defs"]["Step"]["oneOf"]
    ops = {v["properties"]["op"]["const"]: v["properties"] for v in steps}
    check(model, ops["edit_objects"], 8192)
    check(model, ops["render_selection"], 64)
    plugin = schemas["formo.inspect.preview"]
    choices = plugin["properties"]["arguments"]["anyOf"]
    explicit, tree = choices
    check(plugin, explicit["properties"], 64)
    assert tree["required"] == ["assembly"]
    assert ops["render_assembly"]["target"]["$ref"] == tree["properties"]["assembly"]["$ref"]
    assert set(plugin["properties"]["action"]["enum"]) == {"query", "preview", "validate"}
