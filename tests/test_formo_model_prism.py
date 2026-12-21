# SPDX-License-Identifier: GPL-3.0-or-later
"""Reshape existing architectural extrusions through the shared Rust path."""
import json

import pytest

from formats import igz
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_files import example, native_query
from tests.test_formo_model_linework import as_json
from tests.test_formo_model_painted_primitives import painted
from tests.test_formo_native_save import connect


@pytest.mark.parametrize("wall, x, y", [
    ("北墙", [0, 2200, 5400, 8500], [0, 620, 2540, 3550]),
    ("南墙", [0, 3400, 4650, 7800], [0, 2310, 3400]),
    ("东墙", [0, 5700], [0, 3750]),
])
@pytest.mark.parametrize("reflected", [False, True])
def test_wall_revisions_and_queries_match_native_cli_mcp_and_service(document, tmp_path, wall, x, y, reflected):
    cli, _ = binaries()
    # Dimension commands belong to native sessions. Load their result into
    # the transitional host and compare edits of the same measured mesh.
    source = tmp_path / "尺寸源.fm"
    alias = {"ref": {"北墙": "north", "南墙": "south", "东墙": "east"}[wall]}
    build = example("standalone-building")
    if reflected:
        build.append({"op": "mirror", "target": alias, "axis": "x", "at": 4150})
    build.append({"op": "add_dimension", "target": alias,
                  "binding": {"kind": "span", "axis": "z"}, "offset": [400, 0, 0]})
    execute_cli([cli, "run", "--output", source], recipe("apply", build))
    igz.load_into(document.scene, source)
    group, = (g for g in document.scene.groups if g.name == wall)
    target = {"id": group.uid}
    src, output, live, mcp = [tmp_path / f"{k}.fm" for k in ("源", "命令行", "工作台", "MCP")]
    igz.save_scene(document.scene, src)
    query = [{"op": "measure", "target": target}, {"op": "inspect", "target": target},
             {"op": "read_meshes", "targets": [target]}, {"op": "list_dimensions", "limit": 10}]
    before = native_query(cli, src, query)
    previous = before[2]["instances"][0]["handle"]
    follow = [{"op": "resolve_elements", "target": target, "from": previous,
               "elements": [{"kind": "edge", "index": 0}]}]
    edit = {"op": "resize_prism", "target": target, "x": x, "y": y, "height": 240}
    steps = [edit, *query[:3]]
    assert apply(document, [edit], access=False)["error"]["code"] == "permission"
    preview = apply(document, steps, action="preview")
    assert preview["ok"], preview.get("error")
    result = apply(document, steps)
    assert result["ok"] and result["results"] == preview["results"], result.get("error")
    assert result["events"][0]["changes"]["updated"] == [group.uid]
    igz.save_scene(document.scene, live)
    after = native_query(cli, live, query)
    assert as_json(apply(document, query[:3], action="query")["results"]) == after[:3]
    assert after[-1]["items"][-1]["paths"] == [[group.uid], [group.uid]]
    assert after[-1]["items"][-1]["length_m"] == pytest.approx(y[-1] / 1000, abs=5e-7)
    assert after[1]["topology"]["watertight"]
    current = after[2]["instances"][0]["handle"]
    assert current["path"] == previous["path"] == [group.uid]
    assert current["stamp"] != previous["stamp"]
    assert apply(document, [], action="undo")["ok"]
    assert as_json(apply(document, query[:3], action="query")["results"]) == before[:3]
    assert apply(document, [], action="redo")["ok"]
    assert as_json(apply(document, query[:3], action="query")["results"]) == after[:3]
    changed = execute_cli([cli, "run", "--open", src, "--output", output], recipe("apply", steps))
    assert changed["results"] == as_json(result["results"])
    assert json.loads(output.read_bytes()) == json.loads(live.read_bytes())
    with connect("--open", src, "--allow-modeling", "--allow-save", "--output", mcp) as call:
        check = recipe("query", query)
        initial = call(body=check)
        base = initial["revision"]
        assert initial["results"] == before
        bad = call(body=recipe("apply", [edit, dict(edit, x=[0, 0])], base))
        assert bad["error"]["code"] == "profile_planes" and not bad["events"]
        assert call(body=check) == initial
        done = call(body=recipe("apply", steps, base))
        assert done["results"] == changed["results"] and len(done["events"]) == 1
        assert call(body=recipe("apply", [edit], base))["error"]["code"] == "conflict"
        assert call(body=check)["results"] == after
        resolved = call(body=recipe("query", follow))["results"]
        assert resolved[0]["matches"][0]["state"] == "stale"
        back = call(body=recipe("undo", base=done["revision"]))
        assert call(body=check)["results"] == before
        assert call(body=recipe("query", follow))["results"][0]["matches"][0]["state"] == "unique"
        redo = call(body=recipe("redo", base=back["revision"]))
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert output.read_bytes() == mcp.read_bytes()
    assert native_query(cli, mcp, query) == after
    assert native_query(cli, mcp, follow) == resolved


def test_multiple_openings_and_locked_edge_or_face_assignments(document, tmp_path):
    cli, _ = binaries()
    targets, query = painted(document, "courtyard")
    src, dst = tmp_path / "带材质.fm", tmp_path / "调整后.fm"
    igz.save_scene(document.scene, src)
    edit = {"op": "resize_prism", "target": targets[0],
            "x": [0, 900, 2100, 3000, 4200, 5400, 8200],
            "y": [0, 800, 2100, 3000, 4200, 5100, 6400], "height": 375}
    with connect("--open", src, "--allow-modeling", "--allow-save", "--output", dst) as call:
        initial = call(body=recipe("query", query))
        base = initial["revision"]
        for layer in [{"name": "边线", "locked": True}, {"name": "内饰", "visible": False}]:
            steps = [edit, {"op": "set_layer_state", **layer}, dict(edit, height=420)]
            failed = call(body=recipe("apply", steps, base))
            assert failed["error"]["code"] == "layer" and not failed["events"]
            assert call(body=recipe("query", query)) == initial
        changed = call(body=recipe("apply", [edit], base))
        assert changed["ok"], changed.get("error")
        assert call("save_document", {"base": changed["revision"]})["saved"]
    result = native_query(cli, dst, query)
    assert result[0]["definitions"] == initial["results"][0]["definitions"]
    assert result[1:] == initial["results"][1:]
    after = json.loads(dst.read_bytes())["scene"]
    assert len(after["protos"][0]["faces"][0]["holes"]) == 2
    assert after["materials"] == json.loads(src.read_bytes())["scene"]["materials"]
