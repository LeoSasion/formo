# SPDX-License-Identifier: GPL-3.0-or-later
"""Free geometry must survive every host as the original, editable object."""

import pytest

from core import layers
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_attribute_plugin import ATTRS, SETUP
from tests.test_formo_model_attributes import read
from tests.test_formo_model_component_topology import PRIVATE, change, definition
from tests.test_formo_model_edit_topology import edit, matches, resolve, results
from tests.test_formo_model_files import example, native_query
from tests.test_formo_native_save import connect


STEPS = example("free-window")
INSET, PUNCH, WIDEN = [step["edit"] for step in STEPS[2:5]]
BLOCK = {"ref": "block"}
DIMENSIONS = {"op": "list_dimensions", "limit": 16}


def check_void(result, volume=1.95):
    mesh, = result[-1]["definitions"]
    assert [len(mesh[k]) for k in ("points", "edges", "faces")] == [16, 24, 10]
    assert sum(len(f) - 1 for f in mesh["faces"]) == 2
    info = result[-3]["topology"]
    assert info["watertight"] and info["consistent_winding"]
    assert info["volume_m3"] == pytest.approx(volume)
    thru, wall, jamb = result[-2]["items"]
    assert thru is None and wall["face"] == 2
    assert jamb["normal"] == [-1., 0., 0.]
    assert jamb["point"][0] == pytest.approx(2.9)
    return mesh


def test_free_window_matches_live_cli_and_mcp_as_one_undoable_edit(document, tmp_path):
    cli, _ = binaries()
    steps = [*STEPS, read(BLOCK)]
    bad = [*steps, edit(BLOCK, dict(WIDEN, distance=-1500))]
    assert apply(document, steps, access=False)["error"]["code"] == "permission"
    old = document.revision
    denied = apply(document, bad)
    assert not denied["ok"] and not denied["events"] and not denied["results"]
    assert old == document.revision and not document.scene.groups
    dry = results(document, steps, "preview")
    assert not document.history.undo_stack and not document.scene.groups
    mesh = check_void(results(document, steps))
    assert mesh == check_void(dry)
    assert len(document.scene.groups) == 1 and document.history.undo() and not document.scene.groups
    assert document.history.redo() and len(document.scene.groups) == 1

    path = tmp_path / "自由开窗.fm"
    native = execute_cli([cli, "run", "--output", path], recipe("apply", steps))
    assert check_void(native["results"]) == mesh
    assert len(native["events"]) == 1
    uid, = native["events"][0]["changes"]["created"]
    query = [read({"id": uid})]
    opened = Document(path)
    try:
        assert results(opened, query, "query") == native_query(cli, path, query)
    finally:
        opened.close()

    with connect("--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        refused = call(body=recipe("apply", bad, base))
        assert not refused["ok"] and refused["revision"] == base and not refused["events"]
        preview = call(body=recipe("preview", steps, base))
        assert not preview["events"] and check_void(preview["results"]) == mesh
        good = call(body=recipe("apply", steps, base))
        assert len(good["events"]) == 1 and check_void(good["results"]) == mesh
        stale = call(body=recipe("apply", steps, base))
        assert not stale["events"] and stale["error"]["code"] == "conflict"
        back = call(body=recipe("undo", base=good["revision"]))
        assert call(body=recipe("query", [{"op": "list"}]))["results"][0]["total"] == 0
        again = call(body=recipe("redo", base=back["revision"]))
        assert len(again["events"]) == 1
        assert call(body=recipe("query", [read({"id": good["events"][0]["changes"]["created"][0]})]))[
            "results"][0] == good["results"][-1]


@pytest.mark.parametrize("whole", [False, True])
@pytest.mark.parametrize("second", [None, "through", "recess", "resume"])
def test_mirrored_painted_block_is_scoped_and_every_reveal_inherits_the_panel(document, tmp_path, whole, second):
    cli, _ = binaries()
    cuboid, = results(document, [*STEPS[:2], read(BLOCK)], "preview")[-1]["definitions"]
    stock_mm = dict(cuboid, points=[[x * 1000 for x in p] for p in cuboid["points"]])
    front = dict(ATTRS["faces"][0], face=2)
    back = dict(front, face=3, material=front["back_material"], back_material=front["material"])
    attrs = dict(ATTRS, faces=[front, back])
    results(document, [*SETUP[:4], dict(SETUP[4], mesh=stock_mm, attributes=attrs), *SETUP[5:8]])
    original, reflected = document.scene.groups
    source, final = tmp_path / "原件.fm", tmp_path / "开窗.fm"
    igz.save_scene(document.scene, source)
    targets = [{"id": g.uid} for g in (original, reflected)]
    read_both = read(*targets)
    before, = results(document, [read_both], "query")
    old = [item["handle"] for item in before["instances"]]
    assert len(before["definitions"]) == 1
    scope = definition(2) if whole else PRIVATE
    select = targets[1]
    inset = change(select, INSET, old[1], scope)
    batch = [inset]
    follow = [PUNCH, WIDEN]
    if second:
        follow.extend([dict(INSET, face=3, corners=[[200, 200, 900], [1000, 200, 2400]]),
                       dict(PUNCH, face=10, distance=-200 if second == "through" else -80)])
        if second == "resume":
            follow.append(dict(PUNCH, face=10, distance=-120))
    for op in follow:
        previous = results(document, batch, "preview")[-1]["handle"]
        batch.append(change(select, op, previous, scope))
    refs = [resolve(target, handle, ("face", 2), ("face", 3), ("edge", 0))
            for target, handle in zip(targets, old)]
    checks = [read_both, *refs]
    rev = document.revision
    for layer in ("面板", "轮廓", layers.DEFAULT_LAYER):
        denied = apply(document, [{"op": "set_layer_state", "name": layer, "locked": True}, *batch])
        expected = "locked" if layer == layers.DEFAULT_LAYER else "layer"
        assert denied["error"]["code"] == expected and not denied["events"], layer
        assert document.revision == rev and reflected.mesh is original.mesh
    current = results(document, batch, "preview")[-1]["handle"]
    invalid = apply(document, [*batch, change(select, dict(WIDEN, distance=1200), current, scope)])
    assert invalid["error"]["code"] == "opening_size"
    assert not invalid["ok"] and not invalid["events"] and document.revision == rev
    assert results(document, checks[:1], "query") == [before]
    steps = [*batch, *checks]
    dry = results(document, steps, "preview")
    actual = results(document, steps)
    assert actual == dry
    assert (original.mesh is reflected.mesh) == whole
    state, *remaps = actual[-3:]
    assert len(state["definitions"]) == (1 if whole else 2)
    if not whole:
        assert state["definitions"][0] == cuboid and state["attributes"][0] == attrs
    paints = [front, back, *(dict(front, face=i) for i in range(6, 10))]
    if second:
        paints.extend(dict(back, face=i) for i in range(10, 15 if second == "recess" else 14))
    assert state["attributes"][-1] == dict(attrs, faces=paints)
    for index, report in enumerate(remaps):
        # The original back face still has two successors while the cap
        # survives. It becomes unique only after that cap is consumed.
        cap = second == "recess" and (whole or index == 1)
        back_match = ("ambiguous", [3, 10]) if cap else ("unique", [3])
        assert matches(report) == [("unique", [2]), back_match, ("unique", [0])]
    assert document.history.undo() and reflected.mesh is original.mesh
    assert results(document, [read_both], "query") == [before]
    assert document.history.redo() and results(document, checks, "query") == actual[-3:]
    native = execute_cli([cli, "run", "--open", source, "--output", final], recipe("apply", steps))
    assert len(native["events"]) == 1 and native["results"] == actual
    assert native_query(cli, final, checks) == actual[-3:]


def test_window_dimensions_follow_both_corners_across_punch_move_undo_and_reload(document, tmp_path):
    cli, _ = binaries()
    paths = [tmp_path / f"{name}.fm" for name in ("定位", "带尺寸", "原件", "改宽", "历史", "服务")]
    blank, measured, initial, final, via, service = paths
    wall = tmp_path / "标注整墙.fm"
    before = execute_cli([cli, "run", "--output", wall], recipe("apply", [
        *STEPS[:2], {"op": "add_dimension", "target": BLOCK,
                     "binding": {"kind": "span", "axis": "x"}, "offset": [0, -300, 0]},
        read(BLOCK)]))["results"][-1]
    observed = before["instances"][0]["handle"]
    target = {"id": observed["path"][0]}
    pick = execute_cli([cli, "run", "--open", wall, "--output", blank], recipe(
        "apply", [edit(target, INSET, observed), read(target)]))["results"][-1]
    handle = pick["instances"][0]["handle"]
    graph = pick["definitions"][0]
    ends = sorted((i for i in graph["faces"][2][1] if graph["points"][i][2] < 1),
                  key=lambda i: graph["points"][i][0])
    assert len(ends) == 2
    add = {"op": "add_dimension", "target": target,
           "binding": {"kind": "vertices", "vertices": ends, "expected": handle},
           "offset": [0, -300, 0]}
    execute_cli([cli, "run", "--open", blank, "--output", measured], recipe("apply", [add]))
    igz.load_into(document.scene, measured)
    igz.save_scene(document.scene, initial)
    query = [read(target), DIMENSIONS, resolve(target, handle, ("face", 6), *(("vertex", i) for i in ends))]
    original = native_query(cli, initial, query)

    def dimensions(state, width):
        items = state[1]["items"]
        assert [d["length_m"] for d in items] == pytest.approx([4., width])
        assert all(d["paths"] == [handle["path"], handle["path"]] for d in items)
        assert [v[0] for v in items[1]["anchors_m"]] == pytest.approx([1.4, 1.4 + width])
        assert all(v[2] == pytest.approx(.9) for v in items[1]["anchors_m"])
        assert [s for s, _ in matches(state[2])[1:]] == ["unique"] * len(ends)

    dimensions(original, 1.2)
    punch = edit(target, PUNCH, handle)
    drilled = results(document, [punch], "preview")[0]["handle"]
    move = edit(target, WIDEN, drilled)
    steps = [punch, move]
    direct = execute_cli([cli, "run", "--open", initial, "--output", final], recipe("apply", steps))
    assert len(direct["events"]) == 1
    expected = native_query(cli, final, query)
    dimensions(expected, 1.5)
    assert matches(expected[2])[0] == ("removed", [])
    assert results(document, steps) == direct["results"]
    igz.save_scene(document.scene, service)
    assert native_query(cli, service, query) == expected
    assert document.history.undo()
    assert document.scene.dimensions[-1].anchor_b.alive()
    assert document.history.redo()
    assert document.scene.dimensions[-1].anchor_b.alive()
    with connect("--open", initial, "--output", via, "--allow-modeling", "--allow-save") as call:
        before = call(body=recipe("query", query))
        assert before["results"] == original
        rev = before["revision"]
        for wrong, code in ((edit(target, WIDEN, handle), "conflict"),
                            (edit(target, dict(WIDEN, distance=-1200), drilled), "opening_size")):
            failure = call(body=recipe("apply", [punch, wrong], rev))
            assert not failure["events"] and failure["error"]["code"] == code
            assert call(body=recipe("query", query)) == before
        good = call(body=recipe("apply", steps, rev))
        assert good["results"] == direct["results"] and len(good["events"]) == 1
        assert call(body=recipe("query", query))["results"] == expected
        undo = call(body=recipe("undo", base=good["revision"]))
        assert call(body=recipe("query", query))["results"] == original
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert final.read_bytes() == via.read_bytes()


@pytest.mark.parametrize("rear", [False, True])
def test_plugin_resizes_from_either_side_in_world_mm_without_a_whole_mesh(tmp_path, rear):
    from tests.test_formo_rust_sdk import guest

    cli, _ = binaries()
    source, direct, wasm, saved = [tmp_path / f"{k}.fm" for k in ("初稿", "内核", "插件", "恢复")]
    # Rotate the block about the origin before the pick.
    steps = [*STEPS[:4], {"op": "rotate", "axis": "z", "degrees": 90,
                          "pivot": [0, 0, 0], "target": BLOCK}, read(BLOCK)]
    state = execute_cli([cli, "run", "--output", source], recipe("apply", steps))["results"][-1]
    handle = state["instances"][0]["handle"]
    target = {"id": handle["path"][0]}
    x = -200 if rear else 0
    pick = {"handle": handle, "point_mm": [x, 2600, 1650], "distance_mm": 300}
    command = "formo.solid.resize_opening"
    flags = ["--open", source, "--plugin", guest()]
    with connect(*flags) as call:
        rev = call(body=recipe("query"))["revision"]
        blocked = call(command, dict(action="apply", arguments=pick, base=rev))
        assert blocked["error"]["code"] == "permission" and not blocked["events"]
        dry = call(command, dict(action="preview", arguments=pick))
        assert dry["ok"] and not dry["events"], dry.get("error")
        hit = dry["plugin"]["data"]["hit"]
        assert hit["parameter"] == pytest.approx(.5, abs=1e-6)
        assert (hit["edge"] != WIDEN["edge"]) == rear
    step = edit(target, dict(WIDEN, edge=hit["edge"]), handle)
    expected = execute_cli([cli, "run", "--open", source, "--output", direct],
                           recipe("apply", [step]))
    done = execute_cli([cli, "run", *flags, "--command", command, "--output", wasm],
                       {"action": "apply", "arguments": pick})
    assert expected["results"] == done["results"] == dry["results"]
    assert direct.read_bytes() == wasm.read_bytes()
    with connect(*flags, "--allow-modeling", "--allow-save", "--output", saved) as call:
        body = recipe("query", [read(target)])
        original = call(body=body)
        rev = original["revision"]
        lookup = call(command, dict(action="query", arguments=pick))
        assert not lookup["events"] and not lookup["results"]
        assert lookup["plugin"]["data"] == {"source_revision": rev, "hit": hit}
        for invalid, code in (
                (dict(pick, handle=dict(handle, stamp="stale")), "conflict"),
                (dict(pick, point_mm=[x, 2600, 900]), "snap"),
                (dict(pick, point_mm=[x, 2599.96, 900.04]), "snap"),
                (dict(pick, point_mm=[x, 2600, 2399.915]), "snap"),
                (dict(pick, point_mm=[x, 4000, 1500]), "opening_scope"),
                (dict(pick, distance_mm=1500), "opening_size")):
            bad = call(command, dict(action="apply", arguments=invalid, base=rev))
            assert not bad["ok"] and bad["error"]["code"] == code, (code, bad.get("plugin", {}).get("data"))
            assert not bad["events"] and call(body=body) == original
        applied = call(command, dict(action="apply", arguments=pick, base=rev))
        assert applied["results"] == expected["results"] and len(applied["events"]) == 1
        back = call(body=recipe("undo", base=applied["revision"]))
        assert call(body=body)["results"] == original["results"]
        again = call(body=recipe("redo", base=back["revision"]))
        assert call("save_document", {"base": again["revision"]})["saved"]
    assert saved.read_bytes() == direct.read_bytes()


@pytest.mark.parametrize("name,y", [("北墙", [0, 900, 2400, 3200]), ("南墙", [0, 2100, 3200])])
def test_existing_preset_keeps_its_prism_controls_in_each_host(document, tmp_path, name, y):
    cli, _ = binaries()
    src, after = tmp_path / "参数墙.fm", tmp_path / "改厚.fm"
    results(document, example("standalone-building")[:16])
    wall, = (g for g in document.scene.groups if g.name == name)
    t = {"id": wall.uid}
    query = [read(t)]
    old, = results(document, query, "query")
    handle = old["instances"][0]["handle"]
    igz.save_scene(document.scene, src)
    bad = edit(t, dict(WIDEN, edge=12, distance=100), handle)
    extra = edit(t, dict(INSET, face=0, corners=[[100, 100, 0], [1100, 1600, 0]]), handle)
    mesh, = old["definitions"]
    cap = [i for i, (ring, *_) in enumerate(mesh["faces"])
           if all(mesh["points"][v][1] == max(p[1] for p in mesh["points"]) for v in ring)]
    top, = cap
    ring, = mesh["faces"][top]
    end = [{"edge": i, "parameter": .5} for i, (a, b) in enumerate(mesh["edges"])
           if a in ring and b in ring and mesh["points"][a][2] == mesh["points"][b][2]]
    assert len(end) == 2
    divide = edit(t, {"kind": "cut_face", "face": top, "ends": end, "join_crossings": True}, handle)
    resize = {"op": "resize_prism", "target": t, "height": 210,
              "x": [0, 2400, 5500, 8000], "y": y}
    rev = document.revision
    for invalid in [bad, extra, divide]:
        refused = apply(document, [invalid])
        assert refused["error"]["code"] == "opening_scope" and not refused["events"]
    assert rev == document.revision and results(document, query, "query") == [old]
    adjusted = results(document, [resize, *query])[-1]
    with connect("--open", src, "--allow-save", "--allow-modeling", "--output", after) as call:
        initial = call(body=recipe("query", query))
        base = initial["revision"]
        for invalid in [bad, extra, divide]:
            blocked = call(body=recipe("apply", [invalid], base))
            assert blocked["error"]["code"] == "opening_scope" and not blocked["events"]
        assert call(body=recipe("query", query)) == initial
        normal = call(body=recipe("apply", [resize, *query], base))
        assert normal["results"][-1] == adjusted
        assert call("save_document", {"base": normal["revision"]})["saved"]
    assert native_query(cli, after, query) == [adjusted]
    again = execute_cli([cli, "run", "--open", after],
                        recipe("apply", [dict(resize, height=220)]))
    assert len(again["events"]) == 1


@pytest.mark.parametrize("rear", [False, True])
def test_two_windows_resolve_handles_and_dimensions_without_swapping_jambs(document, tmp_path, rear):
    from tests.test_formo_rust_sdk import guest

    cli, _ = binaries()
    steps = example("two-windows")
    one, two, annotated = [tmp_path / f"{name}.fm" for name in ("单窗", "加窗", "带标注")]
    data = execute_cli([cli, "run", "--output", one],
                       recipe("apply", [*steps[:4], read(BLOCK)]))["results"][-1]
    current = data["instances"][0]["handle"]
    target = {"id": current["path"][0]}

    def dimension(snapshot, ring_index):
        graph = snapshot["definitions"][0]
        ring = graph["faces"][2][ring_index]
        points = graph["points"]
        ends = sorted((i for i in ring if points[i][2] < 1.), key=lambda i: points[i][0])
        assert len(ends) == 2
        bind = {"kind": "vertices", "vertices": ends, "expected": snapshot["instances"][0]["handle"]}
        return {"op": "add_dimension", "target": target, "binding": bind, "offset": [0, -300, 0]}

    # Create the dimensions in the native host. The transitional host must
    # keep their anchors when a subsequent command moves either window.
    first_width = tmp_path / "第一扇宽度.fm"
    execute_cli([cli, "run", "--open", one, "--output", first_width],
                recipe("apply", [dimension(data, 1)]))
    panel = edit(target, steps[4]["edit"], current)
    pending = execute_cli([cli, "run", "--open", first_width],
                          recipe("preview", [panel]))["results"][0]["handle"]
    punch = edit(target, steps[5]["edit"], pending)
    observations = [read(target), DIMENSIONS, resolve(target, current, ("edge", 13), ("face", 6))]
    # Dimensions describe committed geometry. Check them separately, including
    # after opening the FM in a fresh process.
    execute_cli([cli, "run", "--open", first_width, "--output", two],
                recipe("apply", [panel, punch]))
    both = native_query(cli, two, observations)
    assert matches(both[-1]) == [("unique", [13]), ("unique", [6])]
    assert both[1]["items"][0]["length_m"] == pytest.approx(1.2)
    execute_cli([cli, "run", "--open", two, "--output", annotated],
                recipe("apply", [dimension(both[0], 2)]))
    igz.load_into(document.scene, annotated)
    src, expected, actual = [tmp_path / f"{name}.fm" for name in ("双窗", "内核", "插件")]
    igz.save_scene(document.scene, src)
    snapshot, dims, _ = native_query(cli, src, observations)
    assert [row["length_m"] for row in dims["items"]] == pytest.approx([1.2, 0.8])
    plugin = "formo.solid.resize_opening"
    handle = snapshot["instances"][0]["handle"]
    pick = {"handle": handle, "point_mm": [1000, 200 if rear else 0, 1650], "distance_mm": 100}
    flags = ["--open", src, "--plugin", guest(), "--allow-modeling", "--allow-save", "--output", actual]
    with connect(*flags) as call:
        original = call(body=recipe("query", observations))
        base = original["revision"]
        invalid = call(plugin, dict(action="apply", arguments=dict(pick, distance_mm=399.95), base=base))
        assert invalid["error"]["code"] == "opening_gap" and not invalid["events"]
        assert call(body=recipe("query", observations)) == original
        dry = call(plugin, dict(action="preview", arguments=pick))
        assert not dry["events"] and dry["ok"]
        edge = dry["plugin"]["data"]["hit"]["edge"]
        done = call(plugin, dict(action="apply", arguments=pick, base=base))
        assert done["results"] == dry["results"] and len(done["events"]) == 1
        check = call(body=recipe("query", observations))["results"]
        back = call(body=recipe("undo", base=done["revision"]))
        assert call(body=recipe("query", observations))["results"] == original["results"]
        again = call(body=recipe("redo", base=back["revision"]))
        assert call("save_document", {"base": again["revision"]})["saved"]
    edit_step = edit(target, dict(WIDEN, edge=edge, distance=100), handle)
    direct = execute_cli([cli, "run", "--open", src, "--output", expected],
                         recipe("apply", [edit_step, observations[0], observations[2]]))
    assert expected.read_bytes() == actual.read_bytes()
    assert native_query(cli, actual, observations) == check
    assert direct["results"][1:] == [check[0], check[2]]
    assert results(document, [edit_step, observations[0], observations[2]])[1:] == [check[0], check[2]]
    service = tmp_path / "保留两个标注.fm"
    igz.save_scene(document.scene, service)
    assert native_query(cli, service, observations) == check
    first, second = check[1]["items"]
    assert first == dims["items"][0]
    assert second["length_m"] == pytest.approx(.9)
    assert [a[0] for a in second["anchors_m"]] == pytest.approx([.2, 1.1])
    assert matches(check[2]) == [("unique", [13]), ("unique", [6])]


def test_recess_and_through_cut_keep_dimension_anchors_and_face_lineage(document, tmp_path):
    cli, _ = binaries()
    blank, labeled, source, direct, via, service = [
        tmp_path / f"{name}.fm" for name in ("凹面", "标注", "交接", "直通", "远程", "过渡")]
    data = execute_cli([cli, "run", "--output", blank], recipe(
        "apply", [*example("window-niche")[:6], read(BLOCK)]))["results"][-1]
    handle = data["instances"][0]["handle"]
    target = {"id": handle["path"][0]}
    mesh = data["definitions"][0]
    cap = mesh["faces"][10][0]
    front = mesh["faces"][2][2]
    ends = [min(seq, key=lambda i: mesh["points"][i][0] + mesh["points"][i][2]) for seq in (front, cap)]
    assert [mesh["points"][v][1] for v in ends] == pytest.approx([0., .08])
    add = {"op": "add_dimension", "target": target, "offset": [-100, 0, 0],
           "binding": {"kind": "vertices", "vertices": ends, "expected": handle}}
    execute_cli([cli, "run", "--open", blank, "--output", labeled], recipe("apply", [add]))
    igz.load_into(document.scene, labeled)
    igz.save_scene(document.scene, source)
    observe = [read(target), DIMENSIONS,
               resolve(target, handle, ("face", 10), ("face", 11), *(("vertex", v) for v in ends))]
    original = native_query(cli, source, observe)
    assert original[1]["items"][0]["length_m"] == pytest.approx(.08)
    first = edit(target, dict(PUNCH, face=10, distance=-40), handle)
    stage = results(document, [first, observe[2]], "preview")
    assert matches(stage[-1])[:2] == [("unique", [10]), ("unique", [11])]
    current = stage[0]["handle"]
    finish = edit(target, dict(PUNCH, face=10, distance=-80), current)
    invalid = edit(target, dict(PUNCH, face=10, distance=-90), current)
    assert apply(document, [first, invalid])["error"]["code"] == "pull_depth"
    assert not document.history.undo_stack
    assert results(document, [observe[0], observe[2]], "query") == [original[0], original[2]]
    steps = [first, finish]
    success = execute_cli([cli, "run", "--open", source, "--output", direct], recipe("apply", steps))
    check = native_query(cli, direct, observe)
    dim, = check[1]["items"]
    assert dim["length_m"] == pytest.approx(.2)
    assert [v[1] for v in dim["anchors_m"]] == pytest.approx([0., .2])
    assert matches(check[2])[:2] == [("removed", []), ("unique", [10])]
    assert [k for k, _ in matches(check[2])[2:]] == ["unique"] * len(ends)
    assert results(document, steps) == success["results"]
    igz.save_scene(document.scene, service)
    assert native_query(cli, service, observe) == check
    assert document.history.undo() and document.scene.dimensions[0].anchor_b.alive()
    assert document.history.redo() and document.scene.dimensions[0].anchor_b.alive()
    with connect("--open", source, "--allow-modeling", "--allow-save", "--output", via) as call:
        state = call(body=recipe("query", observe))
        assert state["results"] == original
        base = state["revision"]
        refused = call(body=recipe("apply", [first, invalid], base))
        assert refused["error"]["code"] == "pull_depth" and not refused["events"]
        dry = call(body=recipe("preview", steps, base))
        assert not dry["events"] and dry["results"] == success["results"]
        assert call(body=recipe("query", observe)) == state
        made = call(body=recipe("apply", steps, base))
        assert len(made["events"]) == 1
        assert call(body=recipe("query", observe))["results"] == check
        stale = call(body=recipe("apply", steps, base))
        assert stale["error"]["code"] == "conflict" and not stale["events"]
        back = call(body=recipe("undo", base=made["revision"]))
        assert call(body=recipe("query", observe))["results"] == original
        again = call(body=recipe("redo", base=back["revision"]))
        assert call("save_document", {"base": again["revision"]})["saved"]
    assert via.read_bytes() == direct.read_bytes()


@pytest.mark.parametrize("whole", [False, True])
def test_recess_reveals_keep_distinct_paint_and_mirrored_depth_labels(document, tmp_path, whole):
    from tests.test_formo_model_attributes import assign

    cli, _ = binaries()
    created, labeled, before, after, via = [tmp_path / f"{name}.fm" for name in (
        "原始壁龛", "壁龛标深", "两份壁龛", "已打通", "过渡宿主")]
    source = results(document, [*example("window-niche")[:6], read(BLOCK)], "preview")[-1]["definitions"][0]
    raw = dict(source, points=[[v * 1000 for v in p] for p in source["points"]])
    results(document, [*SETUP[:4], dict(SETUP[4], mesh=raw), *SETUP[5:8]])
    targets = [{"id": g.uid} for g in document.scene.groups]
    query = read(*targets)
    base, = results(document, [query], "query")
    upright = base["instances"][0]["handle"]
    cap = {"face": 10, "layer": "面板", "material": "砂岩", "back_material": "深蓝"}
    walls = [
        dict(cap, face=11, layer="轮廓"),
        dict(cap, face=12, material="深蓝", back_material="砂岩"),
        {"face": 13, "layer": "面板", "material": "深蓝"},
        {"face": 14, "layer": "轮廓", "material": "砂岩"},
    ]
    paint = change(targets[0], assign(faces=[cap, *walls]), upright, definition(2))
    _, data = results(document, [paint, query])
    assert data["attributes"] == [dict(ATTRS, faces=[*ATTRS["faces"], cap, *walls])]
    handles = [i["handle"] for i in data["instances"]]
    graph = data["definitions"][0]
    ends = [min(loop, key=lambda v: graph["points"][v][0] + graph["points"][v][2])
            for loop in (graph["faces"][2][2], graph["faces"][10][0])]
    add = [{"op": "add_dimension", "target": target,
            "binding": {"kind": "vertices", "vertices": ends, "expected": handle}, "offset": [-100, 0, 0]}
           for target, handle in zip(targets, handles)]
    igz.save_scene(document.scene, created)
    execute_cli([cli, "run", "--open", created, "--output", labeled], recipe("apply", add))
    igz.load_into(document.scene, labeled)
    igz.save_scene(document.scene, before)
    refs = [resolve(t, h, *(("face", f) for f in range(10, 15))) for t, h in zip(targets, handles)]
    observations = [query, DIMENSIONS, *refs]
    initial = native_query(cli, before, observations)
    assert initial[0] == data
    assert [d["length_m"] for d in initial[1]["items"]] == pytest.approx([.08, .08])
    scope = definition(2) if whole else PRIVATE
    push = change(targets[1], dict(PUNCH, face=10, distance=-120), handles[1], scope)
    for name in ("轮廓", "面板"):
        denied = apply(document, [{"op": "set_layer_state", "name": name, "locked": True}, push])
        assert denied["error"]["code"] == "layer" and not denied["events"]
    checked = results(document, [push, query, *refs], "preview")
    actual = results(document, [push, query, *refs])
    assert actual == checked
    moved = dict(ATTRS, faces=[*ATTRS["faces"], *(dict(w, face=w["face"] - 1) for w in walls)])
    assert actual[1]["attributes"] == ([moved] if whole else [data["attributes"][0], moved])
    for i, report in enumerate(actual[2:]):
        expected = ([("removed", [])] + [("unique", [j]) for j in range(10, 14)]
                    if whole or i else [("unique", [j]) for j in range(10, 15)])
        assert matches(report) == expected
    igz.save_scene(document.scene, via)
    assert document.history.undo() and results(document, [query], "query") == [data]
    assert document.history.redo() and results(document, [query], "query") == [actual[1]]
    native = execute_cli([cli, "run", "--open", before, "--output", after],
                         recipe("apply", [push, query, *refs]))
    assert native["results"] == actual and len(native["events"]) == 1
    reopened = native_query(cli, after, observations)
    assert reopened == native_query(cli, via, observations)
    assert reopened[0] == actual[1]
    dims = reopened[1]["items"]
    assert [row["length_m"] for row in dims] == pytest.approx([.2 if whole else .08, .2])
    for row, handle in zip(dims, handles, strict=True):
        assert len(row["anchors_m"]) == 2
        assert row["paths"] == [handle["path"], handle["path"]]
    if not whole:
        assert dims[0] == initial[1]["items"][0]
        assert reopened[0]["instances"][0] == data["instances"][0]

def test_dividing_a_reveal_must_not_disable_all_opening_edits(tmp_path):
    from tests.test_formo_rust_sdk import guest

    cli, _ = binaries()
    src = tmp_path / "开窗.fm"
    made = execute_cli([cli, "run", "--output", src], recipe("apply", [*STEPS, read(BLOCK)]))
    old = made["results"][-1]
    handle = old["instances"][0]["handle"]
    target = {"id": handle["path"][0]}
    jamb = made["results"][-2]["items"][-1]["face"]
    points = [[2900, 0, 1650], [2900, 200, 1650]]
    locate = {"op": "snap_points", "points": points, "feature": "midpoint",
              "targets": [target], "tolerance": .05}
    with connect("--open", src, "--allow-modeling", "--plugin", guest()) as call:
        initial = call(body=recipe("query", [read(target), locate]))
        base = initial["revision"]
        hits = initial["results"][1]["items"]
        ends = [dict(edge=v["edge"], parameter=v["parameter"]) for v in hits]
        cut = {"kind": "cut_face", "ends": ends, "face": jamb, "join_crossings": True}
        for action in ("preview", "apply"):
            invalid = call(body=recipe(action, [edit(target, cut, handle)], base))
            assert invalid["error"]["code"] == "opening_controls" and not invalid["events"]
        plugin = call("formo.solid.divide", dict(action="apply", base=base, arguments={
            "handle": handle, "points_mm": points, "face": jamb, "join_crossings": True}))
        assert plugin["error"]["code"] == "opening_controls" and not plugin["events"]
        assert call(body=recipe("query", [read(target)]))["results"] == [old]
        grow = edit(target, dict(WIDEN, edge=hits[0]["edge"], distance=100), handle)
        adjusted = call(body=recipe("apply", [grow], base))
        assert adjusted["ok"] and len(adjusted["events"]) == 1
        back = call(body=recipe("undo", base=adjusted["revision"]))
        assert len(back["events"]) == 1 and call(body=recipe("query", [read(target)]))["results"] == [old]
