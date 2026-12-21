# SPDX-License-Identifier: GPL-3.0-or-later
"""The local extrusion direction travels with a profile and its paint."""
import json
from pathlib import Path

import pytest

from core.group import world_mesh
from core.scene import Scene
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_files import native_query
from tests.test_formo_model_fill import LIFT
from tests.test_formo_model_linework import as_json
from tests.test_formo_model_painted_profiles import boundary
from tests.test_formo_native_save import connect
from tests.test_pushpull_ux import _push


def _oriented_paint(mesh):
    # Compare directed loops up to cyclic rotation, including every hole.
    def ring(points):
        corners = [p.toTuple() for p in points]
        return min(tuple(corners[i:] + corners[:i]) for i in range(len(corners)))
    return {(ring(f.vertices), tuple(sorted(ring(h) for h in f.holes))): as_json(f.attrs)
            for f in mesh.faces}


@pytest.mark.parametrize("reverse", [False, True])
def test_desktop_fixture_against_free_push_and_rust_sdk(tmp_path, reverse):
    cli, wall = binaries()
    src = Path(__file__).with_name("data") / "standalone" / "painted-profile.fm"
    uid = json.loads(src.read_bytes())["scene"]["groups"][0]["uid"]
    target = {"id": uid}
    operations = [{"op": "extrude", "target": target, "height": 250, "reverse": reverse}]
    query = [{"op": "list_dimensions", "limit": 10}, {"op": "inspect", "target": target}]
    dst, other = tmp_path / "有向拉伸.fm", tmp_path / "插件.fm"
    r = execute_cli([cli, "run", "--open", src, "--output", dst], recipe("apply", operations))
    event, = r["events"]
    assert ("placements" in event["changes"]["topics"]) is reverse
    args = {"ids": [uid], "height_mm": 250, "reverse": reverse}
    with connect("--open", src, "--allow-modeling", "--plugin", wall,
                 "--allow-save", "--output", other) as call:
        old = call(body=recipe("query", query))
        base = old["revision"]
        for distance in (0, -250):
            wrong = [dict(operations[0], height=distance)]
            fail = call(body=recipe("apply", wrong, base))
            assert fail["error"]["code"] == "size" and not fail["events"]
        assert call(body=recipe("query", query)) == old
        reply = call(LIFT, {"action": "apply", "base": base, "arguments": args})
        assert reply["ok"] and len(reply["events"]) == 1, reply.get("error")
        after = call(body=recipe("query", query))
        assert after["results"][0] == old["results"][0]
        assert after["results"][1]["topology"]["volume_m3"] == pytest.approx(9.25)
        assert call("save_document", {"base": reply["revision"]})["saved"]
    assert dst.read_bytes() == other.read_bytes()
    flat, solid = Document(src), Document(dst)
    try:
        scene = Scene()
        scene.mesh = world_mesh(flat.scene.groups[0])
        scene.layers = flat.scene.layers
        scene.materials = flat.scene.materials
        _push(scene, scene.mesh.faces[0], -0.25 if reverse else 0.25)
        actual = world_mesh(solid.scene.groups[0])
        assert len(scene.mesh.edges) == len(actual.edges) == 42
        assert boundary(scene.mesh) == boundary(actual)
        assert len(_oriented_paint(actual)) == 16
        assert _oriented_paint(scene.mesh) == _oriented_paint(actual)
    finally:
        flat.close()
        solid.close()


@pytest.mark.parametrize("axis,reflection", [("x", False), ("y", True), ("z", False)])
def test_reverse_extrusion_uses_local_frame_in_all_hosts(document, tmp_path, axis, reflection):
    cli, _ = binaries()
    target = {"ref": "loop"}
    prepared = [{"op": "rectangle", "as": "loop", "size": [1800, 700], "origin": [1000, 2000, 3000]},
                {"op": "rotate", "target": target, "axis": axis, "degrees": 90}]
    if reflection:
        prepared.append({"op": "mirror", "target": target, "axis": "x"})
    assert apply(document, prepared)["ok"]
    group, = document.scene.groups
    src, dst = tmp_path / "放置后.fm", tmp_path / "反向.fm"
    igz.save_scene(document.scene, src)
    target = {"id": group.uid}
    operations = [{"op": "extrude", "target": target, "height": 250, "reverse": True}]
    query = [{"op": op, "target": target} for op in ["measure", "inspect", "get"]]
    request = recipe("apply", [*operations, *query])
    reply = execute_cli([cli, "run", "--open", src, "--output", dst], request)
    assert reply["ok"], reply.get("error")
    expected = reply["results"][1:]
    assert native_query(cli, dst, query) == expected
    # A plain unpainted negative pull must match the original placement
    # convention including a previous reflection about the same world axis.
    world_axis = {"x": "y", "y": "x", "z": "z"}[axis]
    control = [dict(operations[0], reverse=False),
               {"op": "mirror", "target": target, "axis": world_axis}, *query]
    mirror = execute_cli([cli, "run", "--open", src], recipe("preview", control))
    assert mirror["results"][2:] == expected
    live = apply(document, [*operations, *query])
    assert live["ok"] and as_json(live["results"]) == reply["results"], live.get("error")
    assert as_json(apply(document, query, action="query")["results"]) == expected
    assert document.history.undo()
    assert len(group.mesh.faces) == 1
    assert document.history.redo()
    assert as_json(apply(document, query, action="query")["results"]) == expected

def test_cached_measurements_follow_a_tilted_painted_floor_in_one_batch_and_across_revisions(tmp_path):
    cli, _ = binaries()
    src = Path(__file__).with_name("data") / "standalone" / "painted-profile.fm"
    target = {"id": json.loads(src.read_bytes())["scene"]["groups"][0]["uid"]}
    query = [{"op": op, "target": target} for op in ("measure", "inspect", "get")]
    check = [*query, {"op": "list_dimensions", "limit": 10}]
    pose = [{"op": "rotate", "axis": "x", "degrees": 90, "target": target},
            {"op": "mirror", "axis": "z", "target": target}]
    pull = [{"op": "extrude", "height": 250, "reverse": True, "target": target}]
    thicken = [{"op": "set_height", "height": 375, "target": target}]
    one, many = tmp_path / "一次.fm", tmp_path / "分次.fm"
    with connect("--open", src, "--allow-modeling", "--allow-save", "--output", many) as call:
        state = call(body=recipe("query", check))
        expected = state["results"][:-1]
        for edits in (pose, pull, thicken):
            part = call(body=recipe("apply", [*edits, *query], state["revision"]))
            assert part["ok"], part.get("error")
            expected.extend(part["results"])
            current = call(body=recipe("query", check))
            assert current["results"][:-1] == part["results"][-len(query):]
            if edits is not pose:
                assert current["results"][-1] == state["results"][-1]
            state = current
        assert call("save_document", {"base": state["revision"]})["saved"]
    steps = [*query, *pose, *query, *pull, *query, *thicken, *query]
    together = execute_cli([cli, "run", "--open", src, "--output", one], recipe("apply", steps))
    assert len(together["events"]) == 1 and together["results"] == expected
    assert one.read_bytes() == many.read_bytes()
    assert native_query(cli, one, check) == state["results"]
