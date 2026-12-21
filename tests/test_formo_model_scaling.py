# SPDX-License-Identifier: GPL-3.0-or-later
"""Local scaling through the native owner, CLI, real Rust guest and MCP."""
import json
from pathlib import Path

import numpy as np
import pytest

from tests.test_formo_model_api import (
    apply, binaries, document, execute_cli, recipe,  # noqa: F401
)
from tests.test_formo_model_attributes import read
from tests.test_formo_model_files import native_query
from tests.test_formo_model_rotation import LABELS
from tests.test_formo_native_save import connect

TOOL = "formo.example.scale"
EXAMPLE = Path(__file__).parents[1] / "examples/model/scaled-profile.json"


def test_native_local_scale_preserves_fixed_world_point_and_history(tmp_path):
    cli, wasm = binaries()
    source, direct, guest, saved = [tmp_path / f"{p}.fm" for p in ("初始", "直接", "插件", "重做")]
    flat, rise, scale, *_ = json.loads(EXAMPLE.read_bytes())["steps"]
    p = flat["as"]
    setup = [
        {"op": "define_material", "name": "深色", "rgb": [12, 54, 111]},
        {"op": "define_layer", "name": "一楼"},
        {"op": "activate_layer", "name": "一楼"},
        flat, rise,
        {"op": "paint", "target": {"ref": p}, "material": "深色"},
        {"op": "add_dimension", "target": {"ref": p}, "offset": [0, 0, 500],
         "binding": {"kind": "span", "axis": "x"}},
    ]
    start = execute_cli([cli, "run", "--output", source], recipe("apply", setup))
    uid, = start["events"][0]["changes"]["created"]
    old = source.read_bytes()
    target = {"id": uid}
    scale["target"] = target
    view = [read(target), LABELS, {"op": "inspect", "target": target}]
    original = native_query(cli, source, view)
    change = execute_cli([cli, "run", "--open", source, "--output", direct], recipe("apply", [scale]))
    assert len(change["events"]) == 1
    current = native_query(cli, direct, view)
    table, labels, check = current
    assert check["topology"]["volume_m3"] == pytest.approx(7.5)
    before, after = [m[0]["instances"][0] for m in (original, current)]
    assert after["axes"] == before["axes"]
    assert after["object"]["id"] == uid
    assert after["object"]["material"] == "深色" and after["object"]["layer"] == "一楼"
    a, b = np.asarray(before["object"]["translation"]), np.asarray(after["object"]["translation"])
    rotation = np.asarray(after["axes"])
    pivot = np.array([4., 0., 0.125])
    np.testing.assert_allclose(a + rotation @ pivot, b + rotation @ (pivot * scale["factors"]), atol=1e-6)
    first, second = [m["definitions"][0] for m in (original[0], table)]
    assert first["edges"] == second["edges"] and first["faces"] == second["faces"]
    np.testing.assert_allclose(second["points"], np.asarray(first["points"]) * scale["factors"])
    label, = labels["items"]
    assert label["paths"] == [[uid], [uid]]
    anchors = np.asarray(original[1]["items"][0]["anchors_m"])
    expected = b + ((anchors - a) @ rotation * scale["factors"]) @ rotation.T
    np.testing.assert_allclose(label["anchors_m"], expected, atol=1e-6, rtol=0)

    flags = ["--open", source, "--plugin", wasm]
    args = {k: v for k, v in scale.items() if k != "op"}
    req = {"action": "apply", "arguments": args}
    made = execute_cli([cli, "run", *flags, "--command", TOOL, "--output", guest], req)
    assert made["results"] == change["results"]
    with connect(*flags) as call:
        base = call(body=recipe("query"))["revision"]
        assert call(TOOL, dict(req, base=base))["error"]["code"] == "permission"
    with connect(*flags, "--allow-modeling", "--allow-save", "--output", saved) as call:
        initial = call(body=recipe("query", view))
        base = initial["revision"]
        invalid = dict(scale, factors=[-1, 1, 1])
        fail = call(body=recipe("apply", [scale, invalid], base))
        assert fail["error"]["code"] == "scale" and not fail["events"]
        for action in ("validate", "preview"):
            dry = call(TOOL, dict(req, action=action, base=base))
            assert dry["ok"] and not dry["events"]
            if action == "preview":
                assert dry["results"] == change["results"]
        assert initial == call(body=recipe("query", view))
        done = call(TOOL, dict(req, base=base))
        assert done["results"] == change["results"] and len(done["events"]) == 1
        assert call(TOOL, dict(req, base=base))["error"]["code"] == "conflict"
        assert call(body=recipe("query", view))["results"] == current
        undo = call(body=recipe("undo", base=done["revision"]))
        assert len(undo["events"]) == 1 and call(body=recipe("query", view))["results"] == original
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert len(redo["events"]) == 1 and call(body=recipe("query", view))["results"] == current
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert source.read_bytes() == old
    assert direct.read_bytes() == guest.read_bytes() == saved.read_bytes()
    assert native_query(cli, saved, view) == current


def test_no_staged_native_scaling_leaks_into_transitional_host(document):
    before = document.revision
    result = apply(document, [
        {"op": "box", "as": "plate", "size": [4000, 2000, 250]},
        {"op": "scale", "target": {"ref": "plate"}, "factors": [2, 1, 1], "anchor": [0, 0, 0]},
    ])
    assert result["error"]["code"] == "unsupported_host" and not result["events"]
    assert before == document.revision and not document.scene.groups
