# SPDX-License-Identifier: GPL-3.0-or-later
"""One checked chord, directed source edges and occurrence-scoped references."""
import json
from pathlib import Path

import pytest

from core import layers
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_attribute_plugin import ATTRS, SETUP
from tests.test_formo_model_attributes import read
from tests.test_formo_model_build_mesh import NONMANIFOLD, PANEL, TILTED
from tests.test_formo_model_component_topology import PRIVATE, change, definition
from tests.test_formo_model_edges import read as edges
from tests.test_formo_model_edit_topology import edit, matches, resolve, results
from tests.test_formo_model_files import example, native_query
from tests.test_formo_native_save import connect

COURTYARD = Path(__file__).with_name("data") / "standalone" / "painted-profile.fm"


def cut(a=0, b=2, first=0.5, second=0.5, face=0):
    return {"kind": "cut_face", "face": face, "ends": [
        {"edge": a, "parameter": first}, {"edge": b, "parameter": second}]}


def test_headless_floor_matches_the_live_batch_and_keeps_direction(document, tmp_path):
    cli, _ = binaries()
    steps = example("divide-face")
    target = {"ref": "floor"}
    steps.append(read(target))
    assert apply(document, steps, access=False)["error"]["code"] == "permission"
    preview = results(document, steps, "preview")
    assert not document.history.undo_stack and not document.scene.groups
    failed = apply(document, [*steps, edit(target, cut(b=100))])
    assert not failed["events"] and not failed["results"] and not document.scene.groups
    created = results(document, steps)
    mesh, = created[-1]["definitions"]
    assert preview[-1]["definitions"] == [mesh]
    assert [len(mesh[k]) for k in ("points", "edges", "faces")] == [6, 7, 2]
    assert [mesh["points"][i] for i in mesh["edges"][-1]] == [[3., 0., 0.], [3., 6., 0.]]
    assert created[-2]["topology"]["area_m2"] == pytest.approx(48.)
    assert document.history.undo() and not document.scene.groups
    assert document.history.redo() and len(document.scene.groups) == 1
    path = tmp_path / "分区.fm"
    native = execute_cli([cli, "run", "--output", path], recipe("apply", steps))
    assert native["results"][-1]["definitions"] == [mesh]
    uid, = native["events"][0]["changes"]["created"]
    query = [read({"id": uid})]
    opened = Document(path)
    try:
        assert results(opened, query, "query") == native_query(cli, path, query)
    finally:
        opened.close()
    with connect("--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        bad = call(body=recipe("apply", [*steps, edit(target, cut(b=100))], base))
        assert not bad["ok"] and not bad["events"] and bad["revision"] == base
        dry = call(body=recipe("preview", steps, base))
        assert dry["ok"] and not dry["events"] and dry["results"][-1]["definitions"] == [mesh]
        done = call(body=recipe("apply", steps, base))
        assert len(done["events"]) == 1 and done["results"][-1]["definitions"] == [mesh]
        stale = call(body=recipe("apply", steps, base))
        assert stale["error"]["code"] == "conflict" and not stale["events"]
        undo = call(body=recipe("undo", base=done["revision"]))
        assert call(body=recipe("query", [{"op": "list"}]))["results"][0]["total"] == 0
        assert call(body=recipe("redo", base=undo["revision"]))["ok"]


@pytest.mark.parametrize("whole", [False, True])
def test_divide_a_mirrored_panel_with_painted_hidden_and_soft_edges(document, tmp_path, whole):
    cli, _ = binaries()
    panel = {"points": [[0, 0, 0], [3000, 0, 0], [3000, 2700, 0], [0, 2700, 0]],
             "faces": [[[0, 1, 2, 3]]], "hidden": [0], "soft": [2]}
    attrs = dict(ATTRS, edges=[dict(x, edge=i) for i, x in zip([0, 2], ATTRS["edges"])])
    results(document, [*SETUP[:4], dict(SETUP[4], mesh=panel, attributes=attrs), *SETUP[5:8]])
    a, b = document.scene.groups
    targets = [{"id": g.uid} for g in (a, b)]
    before, = results(document, [read(*targets)], "query")
    handles = [i["handle"] for i in before["instances"]]
    initial, final = tmp_path / "镜像面.fm", tmp_path / "镜像分区.fm"
    igz.save_scene(document.scene, initial)
    scope = definition(2) if whole else PRIVATE
    divide = change(targets[1], cut(), handles[1], scope)
    rev = document.revision
    for layer in ("面板", "轮廓"):
        bad = apply(document, [{"op": "set_layer_state", "name": layer, "locked": True}, divide])
        assert not bad["events"] and bad["error"]["code"] == "layer"
        assert document.revision == rev and a.mesh is b.mesh
    observe = [read(*targets), *(resolve(t, h, ("face", 0), ("edge", 0), ("edge", 2))
                                 for t, h in zip(targets, handles))]
    steps = [divide, *observe]
    dry = results(document, steps, "preview")
    assert results(document, steps) == dry
    state, *remaps = dry[1:]
    assert (a.mesh is b.mesh) == whole
    assert len(state["definitions"]) == (1 if whole else 2)
    for i, refs in enumerate(remaps):
        if i == 0 and not whole:
            assert matches(refs) == [("unique", [0]), ("unique", [0]), ("unique", [2])]
            assert state["attributes"][0] == attrs
            continue
        assert matches(refs) == [("ambiguous", [0, 1]), ("ambiguous", [0, 4]), ("ambiguous", [2, 5])]
        assert state["attributes"][-1] == {
            "edges": attrs["edges"] + [dict(v, edge=j+4) for j, v in enumerate(attrs["edges"])],
            "faces": [dict(attrs["faces"][0], face=j) for j in range(2)]}
        mesh = state["definitions"][-1]
        assert mesh["hidden"] == [0, 4] and mesh["soft"] == [2, 5]
    assert document.history.undo() and a.mesh is b.mesh
    assert results(document, [read(*targets)], "query") == [before]
    assert document.history.redo() and results(document, observe, "query") == dry[1:]
    native = execute_cli([cli, "run", "--open", initial, "--output", final], recipe("apply", steps))
    assert len(native["events"]) == 1 and native["results"] == dry
    assert native_query(cli, final, observe) == dry[1:]


def test_real_courtyard_divides_between_openings_and_keeps_dimensions(tmp_path):
    cli, _ = binaries()
    source = COURTYARD
    uid = json.loads(source.read_bytes())["scene"]["groups"][0]["uid"]
    target = {"id": uid}
    reads = [read(target), {"op": "list_dimensions", "limit": 20}, {"op": "inspect", "target": target}]
    old = native_query(cli, source, reads)
    assert old[1]["items"][0]["length_m"] == 8.0
    handle = old[0]["instances"][0]["handle"]
    attrs, = old[0]["attributes"]
    snap = {"op": "snap_points", "targets": [target], "feature": "edge", "tolerance": 0.01,
            "with_handles": True, "points": [[3500, -2000, 3000], [3500, 4000, 3000]]}
    hits, = native_query(cli, source, [snap])
    assert hits["targets"] == [handle]
    assert [(h["edge"], h["parameter"]) for h in hits["items"]] == [(0, 0.3125), (4, 0.5)]
    divide = edit(target, cut(0, 4, 0.3125, 0.5), handle)
    refs = resolve(target, handle, ("face", 0), ("edge", 0), ("edge", 4), ("vertex", 1))
    path, redo = tmp_path / "两个天井.fm", tmp_path / "重做.fm"
    steps = [divide, reads[0], reads[2], refs]
    result = execute_cli([cli, "run", "--open", source, "--output", path],
                         recipe("apply", steps))
    new, inspection, mapped = result["results"][1:]
    dimensions, = native_query(cli, path, [reads[1]])
    assert dimensions == old[1]
    assert inspection["topology"]["area_m2"] == pytest.approx(37.)
    assert matches(mapped)[:3] == [("ambiguous", v) for v in ([0, 1], [0, 14], [4, 15])]
    assert matches(mapped)[3][0] == "unique"
    mesh, = new["definitions"]
    assert [len(mesh[x]) for x in ("points", "edges", "faces")] == [16, 17, 2]
    assert [len(f) for f in mesh["faces"]] == [2, 2]
    for face in mesh["faces"]:
        outer, hole = face
        xs = [mesh["points"][i][0] for i in outer]
        assert all(min(xs) < mesh["points"][i][0] < max(xs) for i in hole)
    assert new["attributes"] == [{
        "faces": [dict(attrs["faces"][0], face=i) for i in range(2)],
        "edges": [*attrs["edges"], dict(attrs["edges"][0], edge=14)]}]
    assert native_query(cli, path, [*reads, refs]) == [new, dimensions, inspection, mapped]
    with connect("--open", source, "--output", redo, "--allow-save", "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        for invalid in (cut(0, 4, 1.5/8, 0.7), cut(0, 4, 2/8, 0.6),
                        cut(0, 6), cut(7, 13), cut(1, 4, 0.95, 0.1)):
            failed = call(body=recipe("apply", [edit(target, invalid, handle)], base))
            assert not failed["ok"] and not failed["events"] and failed["revision"] == base
            assert call(body=recipe("query", reads))["results"] == old
        good = call(body=recipe("apply", steps, base))
        assert good["results"] == result["results"] and len(good["events"]) == 1
        assert call(body=recipe("query", reads))["results"] == [new, dimensions, inspection]
        undo = call(body=recipe("undo", base=good["revision"]))
        assert call(body=recipe("query", reads))["results"] == old
        bad = call(body=recipe("apply", [divide, divide], undo["revision"]))
        assert not bad["ok"] and bad["revision"] == undo["revision"]
        again = call(body=recipe("redo", base=undo["revision"]))
        assert call("save_document", {"base": again["revision"]})["saved"]
    assert redo.read_bytes() == path.read_bytes()


@pytest.mark.parametrize("shape, two, counts", [
    (NONMANIFOLD, (1, 2), [0, 3, 1, 1, 1, 1, 1, 1, 3, 1, 2]),
    (TILTED, (3, 1), [1, 1, 1, 1, 1, 1, 2]),
])
def test_dividing_a_face_updates_adjacent_loops_and_retains_free_edges(document, shape, two, counts):
    ref = {"ref": "panel"}
    steps = [dict(PANEL, mesh=shape), edit(ref, cut(*two)), edges(ref), read(ref)]
    original, change, wire, data = results(document, steps)
    graph = data["definitions"][0]
    assert len(graph["points"]) == len(shape["points"]) + 2
    assert len(graph["faces"]) == len(shape["faces"]) + 1
    assert [e["faces"] for e in wire["items"]] == counts
    assert change["handle"] == data["instances"][0]["handle"]
    assert document.history.undo() and not document.scene.groups
    assert document.history.redo()
    assert results(document, [read({"id": original["object"]["id"]})], "query") == [data]


def test_new_seam_cannot_bypass_a_locked_default_layer():
    attrs = {"edges": [{"edge": i, "layer": "外轮廓"} for i in range(4)],
             "faces": [{"face": 0, "layer": "外轮廓"}]}
    setup = [{"op": "define_layer", "name": "外轮廓"},
             dict(PANEL, mesh=TILTED, attributes=attrs),
             {"op": "assign_layer", "target": {"ref": "panel"}, "layer": "外轮廓"},
             {"op": "set_layer_state", "name": layers.DEFAULT_LAYER, "locked": True},
             read({"ref": "panel"})]
    with connect("--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        made = call(body=recipe("apply", setup, base))
        original = made["results"][-1]
        handle = original["instances"][0]["handle"]
        target = {"id": handle["path"][0]}
        cut_it = edit(target, cut(), handle)
        result = call(body=recipe("apply", [cut_it], made["revision"]))
        assert result["error"]["code"] == "layer" and not result["events"]
        assert call(body=recipe("query", [read(target)]))["results"] == [original]
        ok = call(body=recipe("apply", [dict(setup[3], locked=False), cut_it], made["revision"]))
        assert ok["ok"] and len(ok["events"]) == 1


def test_public_plugin_locates_world_picks_and_commits_the_same_fm(tmp_path):
    from tests.test_formo_rust_sdk import guest

    cli, _ = binaries()
    source = COURTYARD
    target = {"id": json.loads(source.read_bytes())["scene"]["groups"][0]["uid"]}
    old, = native_query(cli, source, [read(target)])
    handle = old["instances"][0]["handle"]
    points = [[3500, -2000, 3000], [3500, 4000, 3000]]
    args = {"handle": handle, "face": 0, "points_mm": points}
    name = "formo.solid.divide"
    flags = ["--open", source, "--plugin", guest()]
    direct, via, redo = (tmp_path / f"{label}.fm" for label in ("直接", "插件", "重做"))
    action = cut(0, 4, 0.3125, 0.5)
    native = execute_cli([cli, "run", "--open", source, "--output", direct],
                         recipe("apply", [edit(target, action, handle)]))
    result = execute_cli([cli, "run", *flags, "--command", name, "--output", via],
                         {"action": "apply", "arguments": args})
    assert result["plugin"]["data"]["ends"] == action["ends"]
    assert native["results"] == result["results"]
    assert direct.read_bytes() == via.read_bytes()
    with connect(*flags) as call:
        base = call(body=recipe("query"))["revision"]
        assert call(name, dict(action="apply", arguments=args, base=base))["error"]["code"] == "permission"
        assert call(name, dict(action="preview", arguments=args))["results"] == native["results"]
    with connect(*flags, "--allow-modeling", "--output", redo, "--allow-save") as call:
        base = call(body=recipe("query"))["revision"]
        lookup = call(name, dict(action="query", arguments=args))
        assert not lookup["events"] and not lookup["results"]
        assert lookup["plugin"]["data"] == {"ends": action["ends"], "source_revision": base}
        for invalid, expected in [
            (dict(args, handle=dict(handle, stamp="stale")), "conflict"),
            (dict(args, points_mm=[[3500, -1999.9, 3000], points[1]]), "snap"),
            (dict(args, points_mm=[[2500, -2000, 3000], [2500, 4000, 3000]]), None),
        ]:
            bad = call(name, dict(action="apply", arguments=invalid, base=base))
            assert not bad["ok"] and bad["revision"] == base and not bad["events"]
            if expected:
                assert bad["error"]["code"] == expected
        assert call(body=recipe("query", [read(target)]))["results"] == [old]
        done = call(name, dict(action="apply", arguments=args, base=base))
        assert done["results"] == native["results"] and len(done["events"]) == 1
        assert call(name, dict(action="apply", arguments=args, base=base))["error"]["code"] == "conflict"
        back = call(body=recipe("undo", base=done["revision"]))
        assert call(body=recipe("query", [read(target)]))["results"] == [old]
        again = call(body=recipe("redo", base=back["revision"]))
        assert call("save_document", {"base": again["revision"]})["saved"]
    assert direct.read_bytes() == redo.read_bytes()

def test_divide_from_a_vertex_whose_first_snap_is_a_loose_edge(tmp_path):
    from tests.test_formo_rust_sdk import guest

    cli, _ = binaries()
    source = json.loads(COURTYARD.with_name("sloped-section.json").read_bytes())
    stock, direct, plugin = [tmp_path / (s + ".fm") for s in ("斜面", "原生", "插件")]
    create = execute_cli([cli, "run", "--output", stock], recipe("apply", [
        *source["steps"], read({"ref": "slope"})]))
    graph = create["results"][-1]
    handle = graph["instances"][0]["handle"]
    target = {"id": handle["path"][0]}
    points = [[0, 0, 0], [4000, 1500, 750]]
    snap, ray = native_query(cli, stock, [
        {"op": "snap_points", "targets": [target], "points": points, "tolerance": .01},
        {"op": "cast_rays", "targets": [target], "rays": [
            {"origin": [2500, 1500, 3000], "direction": [0, 0, -1], "max_distance": 4000}]}])
    a, b = snap["items"]
    mesh, = graph["definitions"]
    face = ray["items"][0]["face"]
    ring = mesh["faces"][face][0]
    assert face != 0 and a["vertex"] in ring
    assert not set(mesh["edges"][a["edge"]]) <= set(ring)
    v = a["vertex"]
    side = {v, ring[(ring.index(v) + 1) % len(ring)]}
    edge, = [i for i, ends in enumerate(mesh["edges"]) if set(ends) == side]
    action = cut(edge, b["edge"], mesh["edges"][edge].index(v), b["parameter"], face)
    flags = ["--open", stock, "--plugin", guest()]
    name = "formo.solid.divide"
    args = {"handle": handle, "face": face, "points_mm": points}
    native = execute_cli([cli, "run", "--open", stock, "--output", direct],
                         recipe("apply", [edit(target, action, handle)]))
    via = execute_cli([cli, "run", *flags, "--command", name, "--output", plugin],
                      {"action": "apply", "arguments": args})
    assert via["plugin"]["data"]["ends"] == action["ends"]
    assert via["results"] == native["results"] and direct.read_bytes() == plugin.read_bytes()
    observe = [read(target), resolve(target, handle, ("face", face), ("edge", a["edge"]), ("vertex", v))]
    expected = native_query(cli, direct, observe)
    refs = matches(expected[1])
    assert refs[0][0] == "ambiguous" and len(refs[0][1]) == 2
    assert refs[1][0] == refs[2][0] == "unique"
    with connect(*flags, "--allow-modeling") as call:
        original = call(body=recipe("query", observe))
        base = original["revision"]
        wrong = call(name, dict(action="apply", arguments=dict(args, face=0), base=base))
        assert not wrong["ok"] and not wrong["events"] and wrong["revision"] == base
        preview = call(name, dict(action="preview", arguments=args))
        assert not preview["events"] and preview["results"] == native["results"]
        done = call(name, dict(action="apply", arguments=args, base=base))
        assert len(done["events"]) == 1 and call(body=recipe("query", observe))["results"] == expected
        undid = call(body=recipe("undo", base=done["revision"]))
        assert call(body=recipe("query", observe))["results"] == original["results"]
        call(body=recipe("redo", base=undid["revision"]))
        assert call(body=recipe("query", observe))["results"] == expected

@pytest.mark.parametrize("width,origin", [(1200, 0), (7800, 0), (1200, 3000), (16200, 0)])
def test_divide_guest_reuses_the_stored_vertex_at_a_nominal_mm_corner(tmp_path, width, origin):
    from tests.test_formo_rust_sdk import guest

    cli, _ = binaries()
    source = tmp_path / "nominal.fm"
    obj = {"ref": "outline"}
    reply = execute_cli([cli, "run", "--output", source], recipe("apply", [
        {"op": "rectangle", "size": [width, 1000], "origin": [origin, 0, 0], "as": "outline"}, read(obj)]))
    x = origin + width
    mesh = reply["results"][-1]
    handle = mesh["instances"][0]["handle"]
    args = {"handle": handle, "face": 0, "points_mm": [[x, 0, 0], [origin, 500, 0]]}
    name = "formo.solid.divide"
    with connect("--open", source, "--plugin", guest(), "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        # A real offset smaller than the weld tolerance cannot be rounded
        # to the existing vertex just because a nearby edge was hit.
        near = dict(args, points_mm=[[x - .02, 0, 0], [origin, 500, 0]])
        rejected = call(name, dict(action="apply", arguments=near, base=base))
        assert not rejected["ok"] and not rejected["events"]
        done = call(name, dict(action="apply", arguments=args, base=base))
        assert done["ok"] and len(done["events"]) == 1, done.get("error")
        location = done["plugin"]["data"]["ends"][0]
        assert location["parameter"] in (0, 1)
        state = call(body=recipe("query", [read({"id": handle["path"][0]})]))
        graph = state["results"][0]["definitions"][0]
        assert [len(graph[k]) for k in ("points", "edges", "faces")] == [5, 6, 2]

def test_joined_slope_is_one_scoped_edit_for_each_host(document, tmp_path):
    from tests.test_formo_rust_sdk import guest

    cli, _ = binaries()
    stock, direct, via = (tmp_path / f"{s}.fm" for s in ("斜面", "分界", "重做"))
    setup = example("join-wires")
    initial = execute_cli([cli, "run", "--output", stock],
                          recipe("apply", [*setup, read({"ref": "slope"})]))
    original = initial["results"][-1]
    handle = original["instances"][0]["handle"]
    target = {"id": handle["path"][0]}
    raw = cut(1, 4, face=1)
    joined = dict(raw, join_crossings=True)
    move = edit(target, joined, handle)
    refs = resolve(target, handle, ("face", 1), ("edge", 5), ("edge", 6), ("edge", 7))
    native = execute_cli([cli, "run", "--open", stock, "--output", direct], recipe("apply", [move]))
    assert len(native["events"]) == 1
    saved, report = native_query(cli, direct, [read(target), refs])
    mesh, = saved["definitions"]
    assert [len(mesh[k]) for k in ("points", "edges", "faces")] == [16, 18, 3]
    assert [len(rings[0]) for rings in mesh["faces"]] == [5, 8, 8]
    assert matches(report) == [("ambiguous", [1, 2]), ("ambiguous", [5, 13]),
                               ("unique", [6]), ("unique", [7])]
    old, = original["attributes"]
    assert saved["attributes"] == [{
        "faces": old["faces"] + [dict(old["faces"][0], face=2)],
        "edges": old["edges"] + [dict(old["edges"][0], edge=13)]}]
    for y, degree in [(.5, 4), (1., 3), (1.75, 2), (2.25, 2)]:
        vertex = mesh["points"].index([2., y, y / 2])
        assert sum(vertex in pair for pair in mesh["edges"]) == degree
        assert all(vertex in face[0] for face in mesh["faces"][1:])

    ref = {"ref": "slope"}
    fail = apply(document, [*setup, edit(ref, raw)])
    assert fail["error"]["code"] == "crossing" and not fail["events"]
    assert not document.scene.groups and not document.history.undo_stack
    locked = {"op": "set_layer_state", "name": "Dividers", "locked": True}
    hidden = dict(op="set_layer_state", name="Dividers", visible=False)
    for state in [locked, hidden]:
        rejected = apply(document, [*setup, state, edit(ref, joined)])
        assert rejected["error"]["code"] == "layer" and not rejected["events"], rejected
        assert not document.scene.groups and not document.history.undo_stack
    staged = [*setup, edit(ref, joined), read(ref)]
    for action in ["preview", "apply"]:
        result = results(document, staged, action)[-1]
        assert result["definitions"] == saved["definitions"]
        assert result["attributes"] == saved["attributes"]
    assert document.history.undo() and not document.scene.groups
    assert document.history.redo()

    name = "formo.solid.divide"
    args = {"handle": handle, "face": 1, "points_mm": [[2000, 0, 0], [2000, 3000, 1500]]}
    with connect("--open", stock, "--plugin", guest(), "--allow-modeling",
                 "--allow-save", "--output", via) as call:
        base = call(body=recipe("query"))["revision"]
        strict = call(name, dict(action="apply", arguments=args, base=base))
        assert strict["error"]["code"] == "crossing" and not strict["events"]
        fail = call(body=recipe("apply", [move, move], base))
        assert fail["error"]["code"] == "conflict" and not fail["events"]
        assert call(body=recipe("query", [read(target)]))["results"] == [original]
        args["join_crossings"] = True
        dry = call(name, dict(action="preview", arguments=args))
        assert not dry["events"] and dry["results"] == native["results"]
        done = call(name, dict(action="apply", arguments=args, base=base))
        assert done["results"] == native["results"] and len(done["events"]) == 1
        undo = call(body=recipe("undo", base=done["revision"]))
        assert call(body=recipe("query", [read(target)]))["results"] == [original]
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert call(body=recipe("query", [read(target), refs]))["results"] == [saved, report]
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert via.read_bytes() == direct.read_bytes()

@pytest.mark.parametrize("whole", [False, True])
def test_joined_wires_keep_dimension_anchors_on_the_correct_occurrence(tmp_path, whole):
    from tests.test_formo_rust_sdk import guest

    cli, _ = binaries()
    stock, noted, after = (tmp_path / f"{s}.fm" for s in ("共享斜面", "有尺寸", "已融合"))
    seed = {"ref": "slope"}
    copy = {"ref": "copy"}
    inputs = [*example("join-wires"),
              {"op": "make_component", "target": seed},
              {"op": "instance", "target": seed, "as": "copy", "origin": [5000, 0, 0]},
              {"op": "mirror", "target": copy, "axis": "x"}, read(seed, copy)]
    state = execute_cli([cli, "run", "--output", stock], recipe("apply", inputs))["results"][-1]
    mesh, = state["definitions"]
    handles = [row["handle"] for row in state["instances"]]
    targets = [{"id": h["path"][0]} for h in handles]
    bindings, anchors = [], []
    for target, handle in zip(targets, handles):
        old = []
        for edge in [5, 6, 7]:
            verts = mesh["edges"][edge]
            old.extend(("vertex", v) for v in verts)
            bindings.append({"op": "add_dimension", "target": target, "offset": [0, 0, 250],
                             "binding": {"kind": "vertices", "vertices": verts, "expected": handle}})
        anchors.append(resolve(target, handle, ("edge", 5), ("edge", 7), *old))
    dimensions = {"op": "list_dimensions", "limit": 12}
    execute_cli([cli, "run", "--open", stock, "--output", noted], recipe("apply", bindings))
    observe = [read(*targets), dimensions, *anchors]
    original = native_query(cli, noted, observe)
    assert len(original[1]["items"]) == 6
    instance = state["instances"][1]

    def world(point):
        offset = instance["object"]["translation"]
        return [1000 * t + sum(a * b for a, b in zip(axis, point))
                for t, axis in zip(offset, instance["axes"])]

    args = {"handle": handles[1], "face": 1, "scope": definition(2) if whole else PRIVATE,
            "points_mm": [world([2000, 0, 0]), world([2000, 3000, 1500])], "join_crossings": True}
    with connect("--open", noted, "--plugin", guest(), "--allow-modeling",
                 "--allow-save", "--output", after) as call:
        base = call(body=recipe("query"))["revision"]
        done = call("formo.solid.divide", dict(action="apply", base=base, arguments=args))
        assert done["ok"] and len(done["events"]) == 1, done.get("error")
        changed = call(body=recipe("query", observe))["results"]
        assert len(changed[0]["definitions"]) == (1 if whole else 2)
        assert len(changed[2:]) == len(anchors)
        for i, report in enumerate(changed[2:]):
            row = matches(report)
            assert row[0] == (("ambiguous", [5, 13]) if whole or i else ("unique", [5]))
            assert row[1] == ("unique", [7])
            assert [state for state, _ in row[2:]] == ["unique"] * 6
        for before, current in zip(original[1]["items"], changed[1]["items"], strict=True):
            assert len(before["anchors_m"]) == 2
            for key in ("anchors_m", "length_m", "paths"):
                assert before[key] == current[key]
        undo = call(body=recipe("undo", base=done["revision"]))
        assert call(body=recipe("query", observe))["results"] == original
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert native_query(cli, after, observe) == changed
