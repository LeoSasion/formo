# SPDX-License-Identifier: GPL-3.0-or-later
"""One stable drawing, open until the user explicitly closes it."""
import json
from pathlib import Path

import pytest

from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_edit_topology import edit, graph, matches, resolve, results
from tests.test_formo_model_files import example, native_query
from tests.test_formo_model_topology import meshes
from tests.test_formo_native_save import connect


def test_gable_is_one_undoable_batch_in_each_host(document, tmp_path):
    cli, _ = binaries()
    steps = example("drawn-gable")
    assert apply(document, steps, access=False)["error"]["code"] == "permission"
    base = document.revision
    bad = apply(document, [*steps[:4], steps[3]])
    assert not bad["ok"] and not bad["events"] and document.revision == base
    assert not document.history.undo_stack and not document.scene.groups
    query = [meshes({"ref": "gable"})]
    dry = results(document, steps + query, "preview")
    assert not document.history.undo_stack and not document.scene.groups
    actual = results(document, steps + query)
    expected = actual[-1]["definitions"][0]
    assert dry[-1]["definitions"][0] == expected
    assert [len(expected[k]) for k in ("points", "edges", "faces")] == [10, 15, 7]
    assert actual[-2]["topology"]["watertight"]
    assert actual[-2]["topology"]["volume_m3"] == pytest.approx(6.08)
    assert document.history.undo() and not document.scene.groups
    assert document.history.redo() and len(document.scene.groups) == 1

    saved = tmp_path / "入口山墙.fm"
    reply = execute_cli([cli, "run", "--output", saved], recipe("apply", steps))
    uid, = reply["events"][0]["changes"]["created"]
    q = [meshes({"id": uid})]
    reopened, = native_query(cli, saved, q)
    assert reopened["definitions"][0] == expected
    with connect("--open", saved) as call:
        assert call(body=recipe("query", q))["results"][0] == reopened
    with connect() as call:
        revision = call(body=recipe("query"))["revision"]
        denied = call(body=recipe("apply", steps, revision))
        assert denied["error"]["code"] == "permission" and not denied["events"]
    with connect("--allow-modeling") as call:
        revision = call(body=recipe("query"))["revision"]
        bad = call(body=recipe("apply", steps + [steps[1]], revision))
        assert not bad["ok"] and not bad["events"] and bad["revision"] == revision
        preview = call(body=recipe("preview", steps + query, revision))
        assert preview["ok"] and not preview["events"]
        applied = call(body=recipe("apply", steps + query, revision))
        assert applied["ok"] and len(applied["events"]) == 1
        for report in (preview, applied):
            assert report["results"][-1]["definitions"][0] == expected
        stale = call(body=recipe("apply", steps, revision))
        assert stale["error"]["code"] == "conflict" and not stale["events"]
        undo = call(body=recipe("undo", base=applied["revision"]))
        assert call(body=recipe("query", [{"op": "list"}]))["results"][0]["total"] == 0
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert redo["ok"] and len(redo["events"]) == 1


def test_staged_chain_handles_survive_a_close(tmp_path):
    cli, _ = binaries()
    steps = example("drawn-gable")
    saved = tmp_path / "折线.fm"
    made = execute_cli([cli, "run", "--output", saved], recipe("apply", steps[:1]))
    uid, = made["events"][0]["changes"]["created"]
    target = {"id": uid}
    doc = Document(saved)
    try:
        initial, before = graph(doc, target)
        action = edit(target, steps[1]["edit"], initial)
        bad = apply(doc, [action, action])
        assert bad["error"]["code"] == "conflict" and not bad["events"]
        assert graph(doc, target) == (initial, before)
        query = resolve(target, initial, ("edge", 1), ("vertex", 0))
        for step in steps[1:]:
            if step["op"] != "edit_topology":
                break
            expected, _ = graph(doc, target)
            report = results(doc, [edit(target, step["edit"], expected), query])[-1]
            assert matches(report) == [("unique", [1]), ("unique", [0])]
        after = graph(doc, target)
        assert doc.history.undo() and doc.history.redo()
        assert graph(doc, target) == after
        with connect("--open", saved, "--allow-modeling") as call:
            inspected = call(body=recipe("query", [meshes(target)]))
            assert inspected["results"][0]["definitions"][0] == before
    finally:
        doc.close()


def test_compact_rectangle_uses_extrude_in_both_hosts(tmp_path):
    cli, _ = binaries()
    source = tmp_path / "紧凑矩形.fm"
    made = execute_cli([cli, "run", "--output", source], recipe("apply", [
        {"op": "rectangle", "size": [3000, 2700]},
    ]))
    uid, = made["events"][0]["changes"]["created"]
    target = {"id": uid}
    doc = Document(source)
    try:
        handle, initial = graph(doc, target)
        pull = edit(target, {"kind": "pull_face", "face": 0, "distance": 200}, handle)
        stale = dict(pull, expected=dict(handle, stamp="0" * len(handle["stamp"])))
        extrusion = {"op": "extrude", "target": target, "height": 200}
        base = doc.revision
        for step in (pull, stale):
            bad = apply(doc, [step])
            assert bad["error"]["code"] == "pull_scope" and not bad["events"]
        assert doc.revision == base and graph(doc, target) == (handle, initial)
        assert not doc.history.undo_stack
        expected = results(doc, [extrusion, meshes(target)])[-1]["definitions"]
    finally:
        doc.close()
    with connect("--open", source, "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        for step in (pull, stale):
            bad = call(body=recipe("apply", [step], base))
            assert bad["error"]["code"] == "pull_scope" and bad["revision"] == base
            assert not bad["events"]
        actual = call(body=recipe("apply", [extrusion, meshes(target)], base))
        assert actual["ok"] and actual["results"][-1]["definitions"] == expected


@pytest.mark.parametrize("whole", [False, True])
@pytest.mark.parametrize("distance", [200, -200])
def test_explicit_painted_panel_pull_preserves_definition_scope(document, tmp_path, whole, distance):
    from formats import igz
    from tests.test_formo_model_attribute_plugin import ATTRS, SETUP
    from tests.test_formo_model_attributes import read
    from tests.test_formo_model_component_topology import PRIVATE, change, definition

    cli, _ = binaries()
    panel = {"points": [[0, 0, 0], [3000, 0, 0], [3000, 2700, 0], [0, 2700, 0]],
             "faces": [[[0, 1, 2, 3]]]}
    results(document, [*SETUP[:4], dict(SETUP[4], mesh=panel), *SETUP[5:8]])
    a, b = document.scene.groups
    targets = [{"id": g.uid} for g in (a, b)]
    before, = results(document, [read(*targets)], "query")
    handles = [i["handle"] for i in before["instances"]]
    initial, final = tmp_path / "镜像面.fm", tmp_path / "镜像实体.fm"
    igz.save_scene(document.scene, initial)
    scope = definition(2) if whole else PRIVATE
    lift = change(targets[1], {"kind": "pull_face", "face": 0, "distance": distance}, handles[1], scope)
    base = document.revision
    for layer in ("面板", "轮廓"):
        bad = apply(document, [{"op": "set_layer_state", "name": layer, "locked": True}, lift])
        assert not bad["events"] and bad["error"]["code"] == "layer"
        assert document.revision == base and a.mesh is b.mesh
    observe = [read(*targets), *(resolve(t, h, ("face", 0), ("edge", 0), ("vertex", 0))
                                 for t, h in zip(targets, handles))]
    steps = [lift, *observe]
    dry = results(document, steps, "preview")
    assert results(document, steps) == dry
    state, *remaps = dry[1:]
    assert (a.mesh is b.mesh) == whole
    assert len(state["definitions"]) == (1 if whole else 2)
    for i, refs in enumerate(remaps):
        lifted = i == 1 or whole
        expected = ("ambiguous", [0, 1]) if lifted else ("unique", [0])
        assert matches(refs) == [expected, ("unique", [0]), ("unique", [0])]
        attrs = state["attributes"][-1 if lifted else 0]
        assert attrs["edges"] == ATTRS["edges"]
        if lifted:
            base_paint, cap = attrs["faces"][:2]
            assert dict(cap, face=0) == ATTRS["faces"][0]
            assert base_paint["material"] == ("深蓝" if distance > 0 else "砂岩")
            assert base_paint["back_material"] == ("砂岩" if distance > 0 else "深蓝")
        else:
            assert attrs == ATTRS
    assert document.history.undo() and a.mesh is b.mesh
    assert results(document, [read(*targets)], "query") == [before]
    assert document.history.redo() and results(document, observe, "query") == dry[1:]
    native = execute_cli([cli, "run", "--open", initial, "--output", final], recipe("apply", steps))
    assert len(native["events"]) == 1 and native["results"] == dry
    assert native_query(cli, final, observe) == dry[1:]


def test_public_gable_guest_uses_a_single_ordered_outline(tmp_path):
    cli, guest = binaries()
    name = "formo.example.gable_wall"
    args = {"length_mm": 8000, "thickness_mm": 200, "eaves_mm": 3000, "ridge_mm": 4600,
            "origin_mm": [0, 10000, 0], "name": "入口山墙"}
    spec = {"action": "apply", "arguments": args}
    with connect("--plugin", guest) as call:
        base = call(body=recipe("query"))["revision"]
        denied = call(name, dict(spec, base=base))
        assert denied["error"]["code"] == "permission" and not denied["events"]
        assert call(body=recipe("query"))["revision"] == base
    with connect("--plugin", guest, "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        failed = call(name, dict(spec, base=base, arguments=dict(args, thickness_mm=0.01)))
        assert failed["error"]["step"] == 2 and failed["error"]["code"] == "size"
        assert not failed["events"] and failed["revision"] == base
        for key, value in (("ridge_x_mm", 8000), ("ridge_mm", 2500)):
            invalid = call(name, dict(spec, base=base, arguments={**args, key: value}))
            assert not invalid["ok"] and call(body=recipe("query"))["revision"] == base
        shifted = call(name, dict(spec, base=base, action="preview",
                                  arguments=dict(args, ridge_x_mm=2500)))
        assert not shifted["events"] and shifted["revision"] == base
        assert shifted["results"][-1]["topology"]["volume_m3"] == pytest.approx(6.08)
        angled = call(name, dict(spec, base=base, arguments=dict(args, ridge_x_mm=2500)))
        wall, = angled["events"][0]["changes"]["created"]
        mesh = call(body=recipe("query", [meshes({"id": wall})]))["results"][0]["definitions"][0]
        ridge = [x for x, _, z in mesh["points"] if z == pytest.approx(4.6)]
        assert ridge == [2.5, 2.5]
        base = call(body=recipe("undo", base=angled["revision"]))["revision"]
        made = call(name, dict(spec, base=base))
        event, = made["events"]
        uid, = event["changes"]["created"]
        assert event["source"] == {"entry": "mcp", "plugin_command": name}
        assert call(name, dict(spec, base=base))["error"]["code"] == "conflict"
        query = recipe("query", [meshes({"id": uid})])
        geometry = call(body=query)["results"][0]["definitions"]
        undo = call(body=recipe("undo", base=made["revision"]))
        assert call(body=recipe("query", [{"op": "list"}]))["results"][0]["total"] == 0
        assert call(body=recipe("redo", base=undo["revision"]))["ok"]
        assert call(body=query)["results"][0]["definitions"] == geometry
    direct = example("drawn-gable") + [meshes({"ref": "gable"})]
    assert execute_cli([cli, "run"], recipe("apply", direct))["results"][-1]["definitions"] == geometry
    path = tmp_path / "插件山墙.fm"
    saved = execute_cli([cli, "run", "--plugin", guest, "--command", name, "--output", path], spec)
    other, = saved["events"][0]["changes"]["created"]
    assert native_query(cli, path, [meshes({"id": other})])[0]["definitions"] == geometry


def test_locked_default_layer_blocks_new_segments_even_when_existing_edges_are_writable():
    from core import layers

    steps = [
        {"op": "define_layer", "name": "折线"},
        {"op": "build_mesh", "as": "line",
         "mesh": {"points": [[0, 0, 0], [1000, 0, 0], [1000, 2000, 0]],
                  "edges": [[0, 1], [1, 2]], "faces": []},
         "attributes": {"edges": [{"edge": i, "layer": "折线"} for i in range(2)]}},
        {"op": "assign_layer", "layer": "折线", "target": {"ref": "line"}},
        {"op": "set_layer_state", "name": layers.DEFAULT_LAYER, "locked": True},
        meshes({"ref": "line"}),
    ]
    with connect("--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        made = call(body=recipe("apply", steps, base))
        old = made["results"][-1]
        handle = old["instances"][0]["handle"]
        target = {"id": handle["path"][0]}
        unlock = dict(steps[3], locked=False)
        changed = call(body=recipe("apply", [unlock], made["revision"]))
        revert = call(body=recipe("undo", base=changed["revision"]))
        base = revert["revision"]
        for kind in ({"kind": "extend_path", "point": [0, 2000, 0]}, {"kind": "close_path"}):
            failed = call(body=recipe("apply", [edit(target, kind, handle)], base))
            assert failed["error"]["code"] == "layer"
            assert not failed["events"] and failed["revision"] == base
            assert call(body=recipe("query", [meshes(target)]))["results"] == [old]
        redo = call(body=recipe("redo", base=base))
        closed = call(body=recipe("apply", [edit(target, {"kind": "close_path"}, handle)],
                                  redo["revision"]))
        assert redo["ok"] and closed["ok"] and len(closed["events"]) == 1

DESKTOP = Path(__file__).parent / "data" / "standalone"


def test_replay_desktop_closed_outline_after_reopen(tmp_path):
    # L, undo one segment, keep drawing, close, then relaunch without a plugin.
    cli, _ = binaries()
    source = DESKTOP / "drawn-profile.fm"
    saved = DESKTOP / "drawn-floor.fm"
    group, = json.loads(source.read_bytes())["scene"]["groups"]
    target = {"id": group["uid"]}
    query = [meshes(target), {"op": "inspect", "target": target}]
    graph, _ = native_query(cli, source, query)
    assert len(graph["definitions"][0]["faces"]) == 1
    pull = edit(target, {"kind": "pull_face", "face": 0, "distance": 200},
                graph["instances"][0]["handle"])
    path = tmp_path / "楼板.fm"
    execute_cli([cli, "run", "--open", source, "--output", path], recipe("apply", [pull]))
    assert path.read_bytes() == saved.read_bytes()
    expected = native_query(cli, saved, query)
    assert expected[1]["topology"]["volume_m3"] == pytest.approx(2.29467541665)
    assert expected[1]["topology"]["watertight"]
    with connect("--open", source, "--allow-modeling") as call:
        revision = call(body=recipe("query"))["revision"]
        applied = call(body=recipe("apply", [pull, *query], revision))
        assert len(applied["events"]) == 1 and applied["results"][1:] == expected


def test_desktop_gable_reopens_as_ordinary_geometry_without_the_guest():
    cli, guest = binaries()
    path = DESKTOP / "gable.fm"
    group, = json.loads(path.read_bytes())["scene"]["groups"]
    assert group["name"] == "偏脊山墙"

    def read(uid):
        target = {"id": uid}
        return [meshes(target), {"op": "inspect", "target": target}]

    with connect("--open", path) as call:
        saved, inspect = call(body=recipe("query", read(group["uid"])))["results"]
    assert inspect["topology"]["watertight"]
    assert inspect["topology"]["volume_m3"] == pytest.approx(6.08)
    args = {"length_mm": 8000, "thickness_mm": 200, "eaves_mm": 3000, "ridge_mm": 4600,
            "origin_mm": [0, 10000, 0], "name": group["name"], "ridge_x_mm": 2500}
    with connect("--plugin", guest, "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        r = call("formo.example.gable_wall", {"action": "apply", "arguments": args, "base": base})
        uid, = r["events"][0]["changes"]["created"]
        new, check = call(body=recipe("query", read(uid)))["results"]
    assert new["definitions"] == saved["definitions"]
    assert check["topology"] == inspect["topology"]
