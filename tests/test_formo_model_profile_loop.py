# SPDX-License-Identifier: GPL-3.0-or-later
"""A closed local stroke through the shared topology and desktop contracts."""
import math

import pytest

from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_attributes import read
from tests.test_formo_model_component_topology import PRIVATE, change, definition
from tests.test_formo_model_edit_topology import edit, matches, resolve, results
from tests.test_formo_model_files import example, native_query
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import guest


INSET = "formo.solid.inset"


def test_sloped_concave_profile_is_one_transaction_across_hosts(document, tmp_path):
    cli, _ = binaries()
    source = example("raised-profile")
    target = {"ref": "panel"}
    steps = [*source, read(target)]
    assert apply(document, steps, access=False)["error"]["code"] == "permission"
    local = results(document, steps, "preview")
    assert not document.scene.groups and not document.history.undo_stack
    assert local[-2]["topology"]["area_m2"] == pytest.approx(
        20 * math.sqrt(1.25) + .3 * (6 + 5 * math.sqrt(1.25)))
    assert [len(local[-1]["definitions"][0][k]) for k in ("points", "edges", "faces")] == [16, 22, 8]
    fail = [*steps, edit(target, {"kind": "pull_face", "face": 1000, "distance": 100})]
    for action in ("preview", "apply"):
        bad = apply(document, fail, action=action)
        assert not bad["ok"] and not bad["events"] and bad["error"]["step"] == len(steps)
        assert not document.scene.groups and not document.history.undo_stack
    assert results(document, steps)[-1]["definitions"] == local[-1]["definitions"]
    assert document.history.undo() and not document.scene.groups
    assert document.history.redo()
    dst = tmp_path / "斜面分区抬升.fm"
    reply = execute_cli([cli, "run", "--output", dst], recipe("apply", steps))
    assert len(reply["events"]) == 1
    actual = reply["results"][-1]
    assert actual["definitions"] == local[-1]["definitions"]
    uid, = reply["events"][0]["changes"]["created"]
    assert native_query(cli, dst, [read({"id": uid})]) == [actual]
    with connect("--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        bad = call(body=recipe("apply", fail, base))
        assert not bad["ok"] and bad["revision"] == base and not bad["events"]
        for action in ("preview", "apply"):
            out = call(body=recipe(action, steps, base))
            assert out["ok"] and len(out["events"]) == int(action == "apply")
            assert out["results"][-1]["definitions"] == actual["definitions"]
        undo = call(body=recipe("undo", base=out["revision"]))
        assert call(body=recipe("query", [{"op": "list"}]))["results"][0]["total"] == 0
        assert call(body=recipe("redo", base=undo["revision"]))["ok"]


def painted_stroke():
    sheet, stroke = example("raised-profile")[:2]
    mesh = sheet["mesh"]
    mesh["points"].extend([[250, 1000, 500], [4750, 1000, 500]])
    mesh["edges"] = [[0, 1], [1, 2], [2, 3], [3, 0], [4, 5]]
    sheet["attributes"] = {
        "edges": [{"edge": 4, "material": "Ink", "layer": "Dividers"}],
        "faces": [{"face": 0, "material": "Clay", "back_material": "Ink"}],
    }
    return [*example("join-wires")[:3], sheet], dict(stroke["edit"], join_crossings=True)


def test_loop_cannot_implicitly_join_hidden_locked_or_unrequested_wires(document):
    setup, stroke = painted_stroke()
    ref = {"ref": "panel"}
    layer = {"op": "set_layer_state", "name": "Dividers"}
    for state, command, why in [
            ([], dict(stroke, join_crossings=False), "crossing"),
            ([dict(layer, visible=False)], stroke, "layer"),
            ([dict(layer, locked=True)], stroke, "layer")]:
        for action in ("preview", "apply"):
            fail = apply(document, [*setup, *state, edit(ref, command)], action=action)
            assert fail["error"]["code"] == why and not fail["events"], fail
            assert not document.scene.groups and not document.history.undo_stack
    state = results(document, [*setup, edit(ref, stroke), read(ref)])[-1]
    assert len(state["attributes"][0]["edges"]) == 3
    assert document.history.undo() and not document.scene.groups


@pytest.mark.parametrize("whole", [False, True])
def test_mirrored_stroke_splits_one_coloured_wire_twice_and_keeps_anchors(tmp_path, whole):
    cli, _ = binaries()
    setup, stroke = painted_stroke()
    seed, copy = {"ref": "panel"}, {"ref": "copy"}
    stock, noted, direct, plugin = [tmp_path / (s + ".fm") for s in ("斜板", "锚点", "内核", "插件")]
    inputs = [*setup, {"op": "make_component", "target": seed},
              {"op": "instance", "target": seed, "as": "copy", "origin": [6000, 0, 0]},
              {"op": "mirror", "target": copy, "axis": "x"}, read(seed, copy)]
    state = execute_cli([cli, "run", "--output", stock], recipe("apply", inputs))["results"][-1]
    handles = [row["handle"] for row in state["instances"]]
    targets = [{"id": h["path"][0]} for h in handles]
    labels, refs = [], []
    for t, h in zip(targets, handles, strict=True):
        labels.append({"op": "add_dimension", "target": t, "offset": [0, 0, 250],
                       "binding": {"kind": "vertices", "vertices": [4, 5], "expected": h}})
        refs.append(resolve(t, h, ("face", 0), ("edge", 4), ("vertex", 4), ("vertex", 5)))
    execute_cli([cli, "run", "--open", stock, "--output", noted], recipe("apply", labels))
    query = [read(*targets), {"op": "list_dimensions", "limit": 3}, *refs]
    original = native_query(cli, noted, query)
    instance = state["instances"][1]

    def world(point):
        offset = instance["object"]["translation"]
        return [1000 * t + sum(a * b for a, b in zip(axis, point))
                for t, axis in zip(offset, instance["axes"])]

    scope = definition(2) if whole else PRIVATE
    operation = change(targets[1], stroke, handles[1], scope)
    args = {"handle": handles[1], "face": 0, "scope": scope, "join_crossings": True,
            "points_mm": [world(p) for p in stroke["points"]]}
    command = [cli, "run", "--open", noted, "--output", direct]
    applied = execute_cli(command, recipe("apply", [operation]))
    assert len(applied["events"]) == 1
    expected = native_query(cli, direct, query)
    assert len(expected[0]["definitions"]) == (1 if whole else 2)
    assert len(expected[1]["items"]) == 2
    for before, after in zip(original[1]["items"], expected[1]["items"], strict=True):
        for key in ("anchors_m", "length_m", "paths"):
            assert before[key] == after[key]
    for i, report in enumerate(expected[2:]):
        face, edge, a, b = matches(report)
        if whole or i:
            assert face == ("ambiguous", [0, 1])
            assert edge[0] == "ambiguous" and sorted(edge[1]) == [4, 5, 6]
        else:
            assert face == ("unique", [0]) and edge == ("unique", [4])
        current = expected[0]["definitions"][expected[0]["instances"][i]["definition"]]
        for match, pos in zip((a, b), state["definitions"][0]["points"][4:6], strict=True):
            assert match == ("unique", [current["points"].index(pos)])
    index, = [i for i, m in enumerate(expected[0]["definitions"]) if len(m["faces"]) == 2]
    graph = expected[0]["definitions"][index]
    assert [len(graph[k]) for k in ("points", "edges", "faces")] == [14, 15, 2]
    for x in (.5, 3.5):
        v = graph["points"].index([x, 1., .5])
        assert sum(v in pair for pair in graph["edges"]) == 4
        assert v in graph["faces"][0][1] and v in graph["faces"][1][0]
    original_paint, = state["attributes"]
    paint = expected[0]["attributes"][index]
    assert paint["faces"] == [dict(original_paint["faces"][0], face=i) for i in (0, 1)]
    assert paint["edges"] == [dict(original_paint["edges"][0], edge=i) for i in (4, 5, 6)]
    flags = ["--open", noted, "--plugin", guest()]
    with connect(*flags) as call:
        check = call(INSET, dict(action="query", arguments=args))
        assert check["ok"], check.get("error")
        assert check["plugin"]["data"]["corners"] == 6 and check["plugin"]["data"]["source_loops"] == 1
        assert call(INSET, dict(action="apply", arguments=args))["error"]["code"] == "permission"
        assert call(body=recipe("query", query))["results"] == original
    with connect(*flags, "--allow-modeling", "--allow-save", "--output", plugin) as call:
        base = call(body=recipe("query"))["revision"]
        bad = call(body=recipe("apply", [operation, operation], base))
        assert bad["error"]["code"] == "conflict" and not bad["events"]
        strict = call(INSET, dict(action="apply", arguments=dict(args, join_crossings=False), base=base))
        assert strict["error"]["code"] == "crossing" and not strict["events"]
        preview = call(INSET, dict(action="preview", arguments=args))
        assert preview["ok"] and not preview["events"], preview.get("error")
        assert call(body=recipe("query", query))["results"] == original
        done = call(INSET, dict(action="apply", arguments=args, base=base))
        assert done["ok"] and len(done["events"]) == 1, done.get("error")
        stale = call(INSET, dict(action="apply", arguments=args, base=base))
        assert stale["error"]["code"] == "conflict" and not stale["events"]
        changed = call(body=recipe("query", query))["results"]
        assert changed == expected
        undo = call(body=recipe("undo", base=done["revision"]))
        assert call(body=recipe("query", query))["results"] == original
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert native_query(cli, plugin, query) == expected


def test_plugin_rejects_hidden_face_before_any_geometry_or_event(tmp_path):
    cli, _ = binaries()
    source = tmp_path / "hidden.fm"
    panel, stroke = example("raised-profile")[:2]
    panel["attributes"] = {"faces": [{"face": 0, "hidden": True}]}
    out = execute_cli([cli, "run", "--output", source],
                      recipe("apply", [panel, read({"ref": "panel"})]))
    before = out["results"][-1]
    handle = before["instances"][0]["handle"]
    args = {"face": 0, "handle": handle, "points_mm": stroke["edit"]["points"]}
    with connect("--open", source, "--plugin", guest(), "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        for action in ("preview", "apply"):
            denied = call(INSET, dict(action=action, arguments=args, base=base))
            assert denied["error"]["code"] == "hidden" and not denied["events"], denied
        after = call(body=recipe("query", [read({"id": handle["path"][0]})]))
        assert after["revision"] == base and after["results"] == [before]


def test_plugin_uses_world_frame_of_only_the_selected_nested_occurrence(document, tmp_path):
    from formats import igz
    from tests.test_formo_model_place_assembly import single

    cli, _ = binaries()
    source, dest = tmp_path / "nested.fm", tmp_path / "changed.fm"
    sheet, stroke = example("raised-profile")[:2]
    seed, block = {"ref": "panel"}, {"ref": "block"}
    results(document, [sheet, {"op": "make_component", "target": seed}, single(seed),
                       {"op": "mirror", "target": block, "axis": "x"}])
    owner, root = document.scene.groups
    branch = root.children[1]
    a, b = ({"root_id": root.uid, "path": [branch.uid, child.uid]} for child in branch.children)
    igz.save_scene(document.scene, source)
    reads = [read(a, b, {"id": owner.uid})]
    original, = native_query(cli, source, reads)
    chosen = original["instances"][0]
    handle = chosen["handle"]
    assert handle["path"] == [root.uid, *a["path"]]
    assert chosen["axes"][0][0] == -1 and chosen["object"]["translation"][2] == 5
    assert len(original["definitions"]) == 1
    points = [[1000 * t + sum(x * y for x, y in zip(axis, p))
               for t, axis in zip(chosen["object"]["translation"], chosen["axes"])]
              for p in stroke["edit"]["points"]]
    args = {"face": 0, "handle": handle, "points_mm": points, "scope": PRIVATE}
    with connect("--open", source, "--plugin", guest(), "--allow-modeling",
                 "--allow-save", "--output", dest) as call:
        base = call(body=recipe("query"))["revision"]
        made = call(INSET, dict(action="apply", arguments=args, base=base))
        assert made["ok"] and len(made["events"]) == 1, made
        after, = call(body=recipe("query", reads))["results"]
        assert call("save_document", {"base": made["revision"]})["saved"]
    assert native_query(cli, dest, reads) == [after]
    assert len(after["definitions"]) == 2
    for n, item in enumerate(after["instances"]):
        assert original["instances"][n]["handle"]["path"] == item["handle"]["path"]
        mesh = after["definitions"][item["definition"]]
        if n:
            assert mesh == original["definitions"][0]
        else:
            assert len(mesh["faces"]) == 2
            assert mesh["points"][4:] == [[c / 1000 for c in p] for p in stroke["edit"]["points"]]
