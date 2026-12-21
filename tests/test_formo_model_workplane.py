# SPDX-License-Identifier: GPL-3.0-or-later
"""Oriented rectangles are real profiles across native hosts and the public Rust SDK."""
import numpy as np
import pytest

from tests.test_formo_model_api import (
    apply, binaries, comparable, document, execute_cli, recipe,  # noqa: F401
)
from tests.test_formo_model_attributes import read
from tests.test_formo_model_files import native_query
from tests.test_formo_native_save import connect


TOOL = "formo.example.wall"
SLOPE = {"normal": [0, -3, 4]}
OFFSET = [2000, 3000, 1000]


def steps(plane):
    ref = {"ref": "wall"}
    return [
        {"op": "rectangle", "as": "wall", "origin": OFFSET, "size": [4000, 2000],
         "name": "斜板", "plane": plane},
        {"op": "extrude", "target": ref, "height": 250},
        {"op": "measure", "target": ref},
    ]


def test_transitional_host_never_flattens_an_unsupported_work_plane(document):
    rev = document.revision
    for action in ("preview", "apply"):
        result = apply(document, [{"op": "box", "size": [200, 200, 200]}] + steps(SLOPE), action=action)
        assert result["error"]["code"] == "plane" and not result["events"]
        assert document.revision == rev
        assert not document.scene.groups and not document.history.undo_stack


@pytest.mark.parametrize("plane", [
    SLOPE,
    {"normal": [0, -3, 4], "x_hint": [0, 2, 1]},
    {"normal": [2, 3, -5]},
    {"normal": [-1, 0, 0]},
    {"normal": [np.sqrt(198) - 1e-8, 1, 1]},
    {"normal": [np.sqrt(198) + 1e-8, 1, 1]},
])
def test_profile_axes_host_permissions_history_and_file(tmp_path, plane):
    cli, wasm = binaries()
    direct, saved = tmp_path / "direct.fm", tmp_path / "plugin.fm"
    actual = execute_cli([cli, "run", "--output", direct], recipe("apply", steps(plane)))
    ref = comparable(actual)
    request = {"action": "apply", "arguments": {
        "length_mm": 4000, "thickness_mm": 2000, "height_mm": 250,
        "name": "斜板", "origin_mm": OFFSET, "plane": plane,
    }}
    flags = ["--plugin", wasm]
    plugin = execute_cli(
        [cli, "run", *flags, "--command", TOOL], request)
    assert comparable(plugin) == ref
    with connect(*flags) as call:
        base = call(body=recipe("query"))["revision"]
        assert call(TOOL, dict(request, base=base))["error"]["code"] == "permission"
    with connect(*flags, "--allow-modeling", "--allow-save", "--output", saved) as call:
        first = call(body=recipe("query", [{"op": "list"}]))
        base = first["revision"]
        rejected = call(body=recipe("apply", steps(plane) + [{
            "op": "rectangle", "size": [500, 500], "plane": {"normal": [0, 0, 0]},
        }], base))
        assert rejected["error"]["code"] == "plane" and not rejected["events"]
        bad = dict(request["arguments"], plane={"normal": [0, 0, 1], "x_hint": [0, 0, -1]})
        failure = call(TOOL, dict(request, base=base, arguments=bad))
        assert failure["error"]["code"] == "plane" and not failure["events"]
        dry = call(TOOL, dict(request, action="preview", base=base))
        assert dry["ok"] and not dry["events"]
        assert call(body=recipe("query", [{"op": "list"}])) == first
        made = call(TOOL, dict(request, base=base))
        assert comparable(made) == ref
        assert call(TOOL, dict(request, base=base))["error"]["code"] == "conflict"
        uid, = made["events"][0]["changes"]["created"]
        query = recipe("query", [read({"id": uid})])
        mesh = call(body=query)["results"][0]
        undo = call(body=recipe("undo", base=made["revision"]))
        assert len(undo["events"]) == 1
        assert call(body=recipe("query", [{"op": "list"}]))["results"] == first["results"]
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert len(redo["events"]) == 1
        assert call(body=query)["results"][0] == mesh
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert native_query(cli, saved, query["steps"])[0] == mesh
    first_uid, = actual["events"][0]["changes"]["created"]
    raw = native_query(cli, direct, [read({"id": first_uid})])[0]
    assert raw["definitions"][0]["points"] == mesh["definitions"][0]["points"]
    axes = np.asarray(mesh["instances"][0]["axes"])
    normal = np.asarray(plane["normal"], dtype=float)
    normal /= np.linalg.norm(normal)
    short_x = np.linalg.norm(np.cross(normal, [1, 0, 0])) < 0.1
    hint = plane.get("x_hint", [0, 1, 0] if short_x else [1, 0, 0])
    v = np.cross(normal, hint)
    v /= np.linalg.norm(v)
    u = np.cross(v, normal)
    np.testing.assert_allclose(axes, np.column_stack([u, v, normal]), atol=2e-15, rtol=0)
    offsets = np.asarray(mesh["definitions"][0]["points"]) @ axes.T
    assert len(offsets) == 8
    for i in [0, 4]:
        for j in [0, 2]:
            for k in [0, 0.25]:
                assert np.min(np.linalg.norm(offsets - (i*u + j*v + k*normal), axis=1)) < 1e-12
