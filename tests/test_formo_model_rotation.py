# SPDX-License-Identifier: GPL-3.0-or-later
"""Rigid frames through the native host, file, MCP and public Rust plugin."""

import json
import math
import subprocess

import numpy as np
import pytest

from core.scene import Scene
from formats import igz
from tests.test_formo_model_api import binaries, execute_cli, recipe
from tests.test_formo_model_attributes import read
from tests.test_formo_model_axes import TOOL, rotate
from tests.test_formo_model_files import native_query
from tests.test_formo_model_snap import snap
from tests.test_formo_native_save import connect


LABELS = {"op": "list_dimensions", "limit": 3}


def prepared(cli, folder):
    construction = folder / "shared.fm"
    source = folder / "dimensioned.fm"
    p, c = {"ref": "p"}, {"ref": "copy"}
    setup = [
        {"op": "define_material", "name": "砖红", "rgb": [185, 75, 65]},
        {"op": "box", "as": "p", "size": [3000, 5000, 1000]},
        {"op": "paint", "target": p, "material": "砖红"},
        {"op": "make_component", "target": p},
        {"op": "instance", "as": "copy", "target": p, "origin": [8000, 0, 0]},
        {"op": "mirror", "target": c, "axis": "x"},
        read(p, c),
    ]
    table = execute_cli([cli, "run", "--output", construction], recipe("apply", setup))["results"][-1]
    mesh, = table["definitions"]
    handles = [i["handle"] for i in table["instances"]]
    targets = [{"id": h["path"][0]} for h in handles]
    vertices = [mesh["points"].index(q) for q in ([0, 0, 0], [3, 5, 0])]
    dim = {"op": "add_dimension", "target": targets[0], "offset": [0, 0, 500],
           "binding": {"kind": "vertices", "vertices": vertices, "expected": handles[0]}}
    execute_cli([cli, "run", "--open", construction, "--output", source], recipe("apply", [dim]))
    return targets, source, vertices


def basis(axis, degrees):
    if isinstance(axis, list):
        # Independent axis-angle oracle for the SDK, including the sign.
        a = math.radians(degrees)
        v = np.asarray(axis) / np.linalg.norm(axis)
        x, y, z = v
        cross = np.array([[0, -z, y], [z, 0, -x], [-y, x, 0]])
        return math.cos(a) * np.eye(3) + (1 - math.cos(a)) * np.outer(v, v) + math.sin(a) * cross
    i = "xyz".index(axis)
    j, k = (i + 1) % 3, (i + 2) % 3
    angle = math.radians(degrees)
    frame = np.eye(3)
    frame[j, j] = frame[k, k] = math.cos(angle)
    frame[j, k], frame[k, j] = -math.sin(angle), math.sin(angle)
    return frame


@pytest.mark.parametrize("axis,degrees", [
    ("x", 37.125), ("y", -12.5), ("z", 30.00000001),
    ([0, -1, math.sqrt(3)], 37.125), ([-3, 4, 2], -65.625), ([1e-9, 0, 1], 90),
])
def test_oblique_placements_shared_definition_and_moving_anchors(tmp_path, axis, degrees):
    cli, wasm = binaries()
    targets, source, vertices = prepared(cli, tmp_path)
    old = source.read_bytes()
    pivot = [250, -500, 1250]
    args = {"targets": targets, "axis": axis, "degrees": degrees, "pivot_mm": pivot}
    edit = {"op": "rotate", "axis": axis, "degrees": degrees, "pivot": pivot}
    cmd = {"op": "edit_objects", "targets": targets, "edit": edit}
    view = [read(*targets), LABELS]
    original = native_query(cli, source, view)
    direct, saved, moved = [tmp_path / f"{name}.fm" for name in ("cmd", "guest", "later")]
    made = execute_cli([cli, "run", "--open", source, "--output", direct], recipe("apply", [cmd]))
    assert len(made["events"]) == 1
    before, after = [json.loads(path.read_bytes()) for path in (source, direct)]
    assert before["igz_format"] == 1 and after["igz_format"] == 4
    assert before["scene"]["protos"] == after["scene"]["protos"]
    for a, b in zip(before["scene"]["groups"], after["scene"]["groups"], strict=True):
        assert dict(a, xform=b["xform"]) == b

    expected = native_query(cli, direct, view)
    table, labels = expected
    assert table["definitions"] == original[0]["definitions"]
    rotation, center = basis(axis, degrees), np.asarray(pivot) / 1000
    for i, obj in enumerate(table["instances"]):
        frame = rotation if not i else rotation @ np.diag([-1., 1., 1.])
        np.testing.assert_allclose(obj["axes"], frame, atol=2e-15, rtol=0)
    label, = labels["items"]
    endpoints = label["anchors_m"]
    assert label["paths"] == [[targets[0]["id"]]] * 2
    assert label["length_m"] == pytest.approx(math.sqrt(34), abs=1e-6)
    np.testing.assert_allclose(endpoints, center + (np.array([[0, 0, 0], [3, 5, 0]]) - center) @ rotation.T,
                               atol=1e-6, rtol=0)
    query = snap(*(np.array(endpoints)*1000).tolist(), targets=targets[:1], tolerance=0.01, feature="vertex")
    hits = native_query(cli, direct, [query])[0]["items"]
    assert [h["vertex"] for h in hits] == vertices
    assert all(h["feature"] == "vertex" and h["id"] == targets[0]["id"] for h in hits)
    np.testing.assert_allclose([h["point"] for h in hits], endpoints, atol=1e-6, rtol=0)

    flags = ["--open", source, "--plugin", wasm]
    request = {"action": "apply", "arguments": args}
    with connect(*flags) as call:
        rev = call(body=recipe("query"))["revision"]
        assert call(TOOL, dict(request, base=rev))["error"]["code"] == "permission"
    with connect(*flags, "--allow-modeling", "--allow-save", "--output", saved) as call:
        first = call(body=recipe("query", view))
        base = first["revision"]
        failed = call(body=recipe("apply", [cmd, rotate(targets[0], "x", 2**31)], base))
        assert failed["error"]["code"] == "rotation" and not failed["events"]
        bad = dict(request, arguments=dict(args, axis=[0, 0, 0]))
        invalid = call(TOOL, dict(bad, base=base))
        assert invalid["error"]["code"] == "rotation" and not invalid["events"]
        dry = call(TOOL, dict(request, action="preview", base=base))
        assert dry["results"] == made["results"] and not dry["events"]
        assert call(body=recipe("query", view)) == first
        actual = call(TOOL, dict(request, base=base))
        assert actual["results"] == made["results"] and len(actual["events"]) == 1
        assert call(TOOL, dict(request, base=base))["error"]["code"] == "conflict"
        assert call(body=recipe("query", view))["results"] == expected
        undo = call(body=recipe("undo", base=actual["revision"]))
        assert len(undo["events"]) == 1 and call(body=recipe("query", view))["results"] == original
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert len(redo["events"]) == 1
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert source.read_bytes() == old and direct.read_bytes() == saved.read_bytes()

    shift = {"op": "translate", "target": targets[0], "delta": [1000, 0, 0]}
    execute_cli([cli, "run", "--open", saved, "--output", moved], recipe("apply", [shift]))
    updated = native_query(cli, moved, [LABELS])[0]["items"][0]
    assert updated["paths"] == label["paths"]
    np.testing.assert_allclose(updated["anchors_m"], np.array(endpoints)+[1, 0, 0], atol=1e-6, rtol=0)


def test_version_guard_prevents_legacy_rounding_and_loss_of_dimension_links(tmp_path):
    cli, _ = binaries()
    (target, _), source, _ = prepared(cli, tmp_path)
    out, damaged = tmp_path / "30.fm", tmp_path / "downgraded.fm"
    execute_cli([cli, "run", "--open", source, "--output", out],
                recipe("apply", [rotate(target, "z", 30)]))
    original = out.read_bytes()
    # Legacy matrix conversion silently dropped endpoint b in this exact case.
    with pytest.raises(ValueError, match="v4 is newer"):
        igz.load_into(Scene(), out)
    assert original == out.read_bytes()
    assert native_query(cli, out, [LABELS])[0]["items"][0]["paths"] == [[target["id"]]] * 2
    for src, dst in [(b'"igz_format":4', b'"igz_format":1'), (b'"igz_format":4', b'"igz_format":5')]:
        damaged.write_bytes(original.replace(src, dst))
        proc = subprocess.run([cli, "run", "--open", damaged], input=json.dumps(recipe("query")).encode(),
                              capture_output=True, timeout=20)
        assert proc.returncode == 2 and b"Unsupported or damaged FORMO file" in proc.stderr

@pytest.mark.parametrize("moved,mirrored", [(False, False), (True, False), (True, True)])
def test_guest_division_reuses_an_oblique_corner_without_merging_nearby_points(tmp_path, moved, mirrored):
    from tests.test_formo_rust_sdk import guest

    cli, _ = binaries()
    source = tmp_path / "nominal.fm"
    p = {"ref": "panel"}
    base = np.array([9000, -2500, 4000] if moved else [0, 0, 0])
    steps = [{"op": "rectangle", "size": [3200, 2000], "origin": base.tolist(), "as": "panel"}]
    if mirrored:
        steps.append({"op": "mirror", "axis": "x", "target": p})
    steps.extend([rotate(p, "z", 30), read(p)])
    reply = execute_cli([cli, "run", "--output", source], recipe("apply", steps))
    mesh = reply["results"][-1]
    handle = mesh["instances"][0]["handle"]

    def point(x, y):
        # Nominal millimetres, with nine decimal places in world space.
        return np.round(base + basis("z", 30) @ [-x if mirrored else x, y, 0], 9).tolist()

    name = "formo.solid.divide"
    with connect("--open", source, "--plugin", guest(), "--allow-modeling") as call:
        version = call(body=recipe("query"))["revision"]

        def divide(x, y):
            args = {"handle": handle, "face": 0, "points_mm": [point(x, y), point(0, 1000)]}
            return call(name, dict(action="apply", arguments=args, base=version))

        for x, y in [(3199.98, 0), (3200, .02)]:
            rejected = divide(x, y)
            assert not rejected["ok"] and not rejected["events"]
        made = divide(3200, 0)
        assert made["ok"] and len(made["events"]) == 1, made.get("error")
        assert made["plugin"]["data"]["ends"][0]["parameter"] in (0, 1)
        state = call(body=recipe("query", [read({"id": handle["path"][0]})]))
        graph = state["results"][0]["definitions"][0]
        assert [len(graph[k]) for k in ("points", "edges", "faces")] == [5, 6, 2]
