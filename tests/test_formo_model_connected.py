# SPDX-License-Identifier: GPL-3.0-or-later
"""Edit one connected perimeter. Resolve every new pick on the current model."""

import pytest

from core import layers
from formats import igz
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_attribute_plugin import ATTRS, SETUP
from tests.test_formo_model_attributes import read
from tests.test_formo_model_component_topology import PRIVATE, change, definition
from tests.test_formo_model_edit_topology import edit, matches, resolve, results
from tests.test_formo_model_files import example, native_query
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import guest


ROOM = {"ref": "room"}
BASE = example("perimeter-walls")[:3]
SOUTH = ([2000, -200, 1500], [0, 1, 0])
EAST = ([8200, 1650, 1050], [-1, 0, 0])
DIMENSIONS = {"op": "list_dimensions", "limit": 16}


def rays(target, *paths):
    return {"op": "cast_rays", "targets": [target], "with_handles": True, "rays": [
        {"origin": origin, "direction": direction, "max_distance": 1000}
        for origin, direction in paths]}


def edges(target, *points):
    return {"op": "snap_points", "targets": [target], "points": points, "feature": "edge",
            "tolerance": 0.05, "with_handles": True}


def picks(divisions=()):
    """Refetch the face under each cursor even when the object is unchanged."""
    cli, _ = binaries()
    steps = list(BASE)

    def under(query):
        reply = execute_cli([cli, "run"], recipe("preview", [*steps, query]))
        assert not reply["events"]
        hit, = reply["results"][-1]["items"]
        return hit

    for x, y in divisions:
        hit = under(edges(ROOM, [x, y, 0]))
        steps.append(edit(ROOM, dict(kind="split_edge", edge=hit["edge"], parameter=hit["parameter"])))

    for path, corners in [(SOUTH, [[1400, 0, 900], [2600, 0, 2400]]),
                          (EAST, [[8000, 1200, 0], [8000, 2100, 2100]])]:
        outer = under(rays(ROOM, path))
        steps.append(edit(ROOM, dict(kind="inset_rectangle", face=outer["face"], corners=corners,
                                     join_boundary=True)))
        panel = under(rays(ROOM, path))
        assert outer["face"] != panel["face"] and outer["normal"] == panel["normal"]
        steps.append(edit(ROOM, dict(kind="pull_face", face=panel["face"], distance=-200)))
        assert under(rays(ROOM, path)) is None
    for point, size in [([2600, 0, 1500], 300), ([8000, 2100, 1500], 100)]:
        jamb = under(edges(ROOM, point))
        steps.append(edit(ROOM, dict(kind="move_opening_edge", edge=jamb["edge"], distance=size)))
    return steps


def checks(target):
    return [read(target), {"op": "inspect", "target": target},
            rays(target, SOUTH, EAST,
                 ([2750, -200, 1100], [0, 1, 0]), ([8200, 2150, 10], [-1, 0, 0]),
                 ([7900, 1600, 500], [0, 0, -1]), ([7400, 1600, 500], [0, 0, -1]),
                 ([3000, -200, 1100], [0, 1, 0]), ([8200, 2300, 1000], [-1, 0, 0]),
                 ([2000, 100, 1000], [1, 0, 0]), ([7900, 1600, 500], [0, 1, 0]),
                 ([2750, 600, 1100], [0, -1, 0]), ([7400, 2150, 10], [1, 0, 0]),
                 ([7700, -200, 1500], [0, 1, 0]), ([8200, 300, 1500], [-1, 0, 0]))]


def verify(rows, retained=0):
    state, info, hits = rows[-3:]
    graph, = state["definitions"]
    obj, = state["instances"]
    assert hits["targets"] == [obj["handle"]]
    assert [len(graph[k]) for k in ("points", "edges", "faces")] == [32 + retained, 49 + retained, 18]
    topo = info["topology"]
    # The room floor ends at the doorway. Five remaining inside seams
    # each join a wall, the base of the band and the room floor.
    assert [topo[k] for k in ("boundary_edges", "non_manifold_edges", "loose_edges",
                              "degenerate_faces", "shells")] == [1 + retained, 5, 0, 0, 1]
    assert topo["area_m2"] == pytest.approx(209.98)
    assert topo["volume_m3"] is None
    a = hits["items"]
    assert all(a[i] is None for i in (0, 1, 2, 3, 4, 10, 11))
    for i, at, normal in [
        (5, [7.4, 1.6, 0], [0, 0, 1]),
        (6, [3, 0, 1.1], [0, -1, 0]), (7, [8, 2.3, 1], [1, 0, 0]),
        (8, [2.9, .1, 1], [-1, 0, 0]), (9, [7.9, 2.2, .5], [0, -1, 0]),
        (12, [7.7, 0, 1.5], [0, -1, 0]), (13, [8, .3, 1.5], [1, 0, 0]),
    ]:
        assert a[i]["point"] == pytest.approx(at) and a[i]["normal"] == normal
        assert a[i]["id"] == info["id"] == obj["handle"]["path"][0]
    return graph


def test_one_room_across_live_core_cli_mcp_and_reload(document, tmp_path):
    cli, _ = binaries()
    batch = picks()
    before = document.revision
    assert apply(document, batch, access=False)["error"]["code"] == "permission"
    for index, updates, code in [(5, {"join_boundary": False}, "opening_size"),
                                 (6, {"distance": -100}, "boundary_depth"),
                                 (8, {"distance": -900}, "opening_size")]:
        bad = list(batch)
        bad[index] = edit(ROOM, dict(batch[index]["edit"], **updates))
        blocked = apply(document, bad)
        assert blocked["error"]["code"] == code and not blocked["events"] and not blocked["results"]
        assert document.revision == before and not document.scene.groups
    steps = [*batch, *checks(ROOM)]
    mesh = verify(results(document, steps, "preview"))
    assert not document.history.undo_stack and not document.scene.groups
    done = apply(document, steps)
    assert done["ok"] and len(done["events"]) == 1
    assert len(document.scene.groups) == 1 and document.history.undo() and not document.scene.groups
    assert document.history.redo() and len(document.scene.groups) == 1
    live = tmp_path / "原墙圈.fm"
    igz.save_scene(document.scene, live)
    assert verify(native_query(cli, live, checks({"id": document.scene.groups[0].uid}))) == mesh
    path = tmp_path / "门窗同一墙圈.fm"
    direct = execute_cli([cli, "run", "--output", path], recipe("apply", steps))
    assert verify(direct["results"]) == mesh and len(direct["events"]) == 1
    uid, = direct["events"][0]["changes"]["created"]
    assert native_query(cli, path, checks({"id": uid})) == direct["results"][-3:]

    with connect() as call:
        rev = call(body=recipe("query"))["revision"]
        no_write = call(body=recipe("apply", batch, rev))
        assert no_write["error"]["code"] == "permission" and not no_write["events"]
        dry = call(body=recipe("preview", steps, rev))
        assert dry["ok"] and not dry["events"] and verify(dry["results"]) == mesh
    with connect("--allow-modeling") as call:
        rev = call(body=recipe("query"))["revision"]
        failed = call(body=recipe("apply", bad, rev))
        assert not failed["ok"] and failed["revision"] == rev and not failed["events"]
        ok = call(body=recipe("apply", steps, rev))
        assert verify(ok["results"]) == mesh and len(ok["events"]) == 1
        one, = ok["events"][0]["changes"]["created"]
        stale = call(body=recipe("apply", batch, rev))
        assert stale["error"]["code"] == "conflict" and not stale["events"]
        undo = call(body=recipe("undo", base=ok["revision"]))
        assert call(body=recipe("query", [{"op": "list"}]))["results"][0]["total"] == 0
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert len(undo["events"]) == len(redo["events"]) == 1
        current = call(body=recipe("query", checks({"id": one})))
        assert current["results"] == ok["results"][-3:]


def point_index(mesh, point_mm):
    v, = [i for i, p in enumerate(mesh["points"])
          if max(abs(a * 1000 - b) for a, b in zip(p, point_mm)) < .05]
    return v


@pytest.mark.parametrize("divisions", [
    (), ((8000, 1200), (7800, 2100), (7800, 1800), (7800, 1500)),
])
def test_open_door_does_not_orphan_dimensions_and_the_rust_guest_uses_the_same_rims(tmp_path, divisions):
    cli, _ = binaries()
    steps = picks(divisions)
    draw, push_step, window, door = steps[:-3], *steps[-3:]
    pending, dimensioned, through, direct, plugin, recovered = [
        tmp_path / f"{title}.fm" for title in ("贴边", "标注", "贯通", "移边", "插件", "回放")]

    draft = execute_cli([cli, "run", "--output", pending], recipe("apply", [
        *draw, read(ROOM), edges(ROOM, [8000, 1650, 0])]))
    state, edge = draft["results"][-2:]
    handle = state["instances"][0]["handle"]
    target = {"id": handle["path"][0]}
    mesh, = state["definitions"]
    sill = edge["items"][0]["edge"]
    cap = push_step["edit"]["face"]
    anchor_pairs = [
        ([[1400, 0, 900], [2600, 0, 900]], [0, -300, 0]),
        ([[8000, 1200, 0], [8000, 2100, 0]], [300, 0, 0]),
    ]
    if divisions:
        anchor_pairs.append(([[7800, 1500, 0], [7800, 1800, 0]], [-300, 0, 0]))
    add, anchors = [], []
    for points, offset in anchor_pairs:
        ends = [point_index(mesh, p) for p in points]
        anchors.extend(("vertex", i) for i in ends)
        binding = {"kind": "vertices", "vertices": ends, "expected": handle}
        add.append({"op": "add_dimension", "target": target, "binding": binding, "offset": offset})
    execute_cli([cli, "run", "--open", pending, "--output", dimensioned], recipe("apply", add))
    refs = resolve(target, handle, ("edge", sill), ("face", cap), *anchors)
    query = [read(target), DIMENSIONS, refs]

    def check_dimensions(data, widths):
        drawing, dimensions, resolved = data
        assert matches(resolved)[:2] == [("removed", []), ("removed", [])]
        assert [s for s, _ in matches(resolved)[2:]] == ["unique"] * len(anchors)
        widths = widths + ([.3] if divisions else [])
        assert [d["length_m"] for d in dimensions["items"]] == pytest.approx(widths)
        for d, (points, _), axis, size in zip(dimensions["items"], anchor_pairs, (0, 1, 1), widths):
            assert d["paths"] == [handle["path"]] * 2
            a = [v / 1000 for v in points[0]]
            b = list(a)
            b[axis] += size
            for actual, expected in zip(d["anchors_m"], (a, b), strict=True):
                assert actual == pytest.approx(expected)
        return drawing["instances"][0]["handle"]

    push = edit(target, push_step["edit"], handle)
    punch = execute_cli([cli, "run", "--open", dimensioned, "--output", through],
                        recipe("apply", [push]))
    assert len(punch["events"]) == 1
    after = native_query(cli, through, query)
    observed = check_dimensions(after, [1.2, .9])
    commands = [edit(target, window["edit"], observed)]
    middle = execute_cli([cli, "run", "--open", through],
                         recipe("preview", [*commands, edges(target, [8000, 2100, 1050])]))
    snap = middle["results"][-1]
    commands.append(edit(target, dict(door["edit"], edge=snap["items"][0]["edge"]), snap["targets"][0]))
    expected = execute_cli([cli, "run", "--open", through, "--output", direct],
                           recipe("apply", [*commands, *checks(target)]))
    verify(expected["results"], retained=2 if divisions else 0)
    final = native_query(cli, direct, query)
    check_dimensions(final, [1.5, 1.])
    command = "formo.solid.resize_opening"
    with connect("--open", through, "--plugin", guest(), "--output", plugin,
                 "--allow-save", "--allow-modeling") as call:
        before = call(body=recipe("query", query))
        assert before["results"] == after
        rev = before["revision"]
        current = observed
        for i, (point, distance, widths) in enumerate([
            ([2600, 0, 1650], 300, [1.5, .9]), ([8000, 2100, 1050], 100, [1.5, 1.])
        ]):
            params = {"handle": current, "point_mm": point, "distance_mm": distance}
            preview = call(command, dict(action="preview", arguments=params))
            assert not preview["events"] and preview["ok"]
            actual = call(command, dict(action="apply", arguments=params, base=rev))
            assert actual["ok"] and len(actual["events"]) == 1
            assert actual["results"] == [expected["results"][i]] == preview["results"]
            old = call(command, dict(action="apply", arguments=params, base=actual["revision"]))
            assert not old["events"] and old["error"]["code"] == "conflict"
            moved = list(point)
            moved[i] += distance
            stale = call(command, dict(action="apply", arguments=dict(params, point_mm=moved),
                                       base=actual["revision"]))
            assert not stale["events"] and stale["error"]["code"] == "conflict"
            changed = call(body=recipe("query", query))
            current = check_dimensions(changed["results"], widths)
            missed = call(command, dict(action="apply", arguments=dict(params, handle=current),
                                        base=actual["revision"]))
            assert not missed["events"] and missed["error"]["code"] == "snap"
            assert missed["revision"] == actual["revision"]
            undo = call(body=recipe("undo", base=actual["revision"]))
            assert call(body=recipe("query", query))["results"] == before["results"]
            redo = call(body=recipe("redo", base=undo["revision"]))
            rev = redo["revision"]
            before = call(body=recipe("query", query))
            assert before["results"] == changed["results"]
        assert before["results"] == final
        assert call("save_document", {"base": rev})["saved"]
    # Same revisions may not share a session. Resume from the saved occurrence.
    assert native_query(cli, plugin, query) == final
    pick = {"handle": current, "point_mm": [7800, 2200, 800], "distance_mm": -50}
    reply = execute_cli([cli, "run", "--open", plugin, "--plugin", guest(),
                         "--command", command, "--output", recovered],
                        {"action": "apply", "arguments": pick})
    assert len(reply["events"]) == 1
    check_dimensions(native_query(cli, recovered, query), [1.5, .95])


@pytest.mark.parametrize("shared", [True, False])
@pytest.mark.parametrize("divided", [False, True])
def test_mirrored_component_seam_lineage_paints_and_layers(document, tmp_path, shared, divided):
    cli, _ = binaries()
    steps = picks(((7800, 1800), (7800, 1500)) if divided else ())
    *prefix, part, punch, _, move = steps
    # Choose original material boundaries on the already punched stock.
    ys = [1000, 1600, 2300] if divided else [1600]
    state, snaps, faces = results(document, [*prefix, read(ROOM),
        edges(ROOM, [8000, 1600, 0], *[[7800, y, 0] for y in ys], [2600, 0, 1200]),
        rays(ROOM, EAST, ([7400, 1650, 1050], [1, 0, 0]), ([7900, 1600, -400], [0, 0, 1]))],
        "preview")[-3:]
    source_edges = [h["edge"] for h in snaps["items"]]
    outer, *inside, window = source_edges
    front, back, foot = [h["face"] for h in faces["items"]]
    source = state["definitions"][0]
    stock = dict(source, points=[[x * 1000 for x in p] for p in source["points"]],
                 soft=sorted([inside[0], window]), hidden=sorted([*inside[1:2], window]))
    if divided:
        for i in (inside[0], inside[-1]):
            stock["edges"][i].reverse()
    paint = ATTRS["faces"][0]
    reverse = dict(paint, material=paint["back_material"], back_material=paint["material"])
    faces = [dict(paint, face=front), dict(reverse, face=back), dict(reverse, face=foot)]
    colors = ("深蓝", "砂岩", "朱红") if divided else ("深蓝",)
    ink = {outer: "深蓝", window: "深蓝", **dict(zip(inside, colors))}
    strokes = [dict(ATTRS["edges"][0], edge=e, material=ink[e]) for e in sorted(ink)]
    stamps = {"faces": sorted(faces, key=lambda f: f["face"]), "edges": strokes}
    results(document, [*SETUP[:4], {"op": "define_material", "name": "朱红", "rgb": [201, 50, 12]},
                       dict(SETUP[4], mesh=stock, attributes=stamps),
                       SETUP[5], dict(SETUP[6], origin=[18000, 0, 0]), SETUP[7]])
    first, twin = document.scene.groups
    original, selected = ({"id": g.uid} for g in (first, twin))
    both = read(original, selected)
    before, = results(document, [both], "query")
    refs = [i["handle"] for i in before["instances"]]
    start, result = tmp_path / "镜像前.fm", tmp_path / "镜像后.fm"
    igz.save_scene(document.scene, start)
    scope = definition(2) if shared else PRIVATE
    edits = []
    current = refs[1]
    for s in (part, punch, move):
        edits.append(change(selected, s["edit"], current, scope))
        current = results(document, edits, "preview")[-1]["handle"]
    elements = [("edge", n) for n in source_edges] + [("face", n) for n in (front, back, foot)]
    checks = [both, resolve(original, refs[0], *elements), resolve(selected, refs[1], *elements)]
    rev = document.revision
    for layer in ("轮廓", "面板", layers.DEFAULT_LAYER):
        fail = apply(document, [dict(op="set_layer_state", name=layer, locked=True), *edits])
        assert fail["error"]["code"] in ("locked", "layer") and not fail["events"]
        assert first.mesh is twin.mesh and document.revision == rev
    for bad in (change(selected, move["edit"], refs[1], scope),
                change(selected, dict(move["edit"], distance=-1000), current, scope)):
        fail = apply(document, [*edits, bad])
        assert not fail["ok"] and not fail["events"] and not fail["results"]
        assert document.revision == rev and first.mesh is twin.mesh
        assert results(document, [both], "query") == [before]
    batch = [*edits, *checks]
    dry = results(document, batch, "preview")
    live = results(document, batch)
    assert dry == live and (first.mesh is twin.mesh) == shared
    data, base, copy = live[-3:]
    assert len(data["definitions"]) == (1 if shared else 2)
    if shared:
        assert matches(base) == matches(copy)
    else:
        assert data["definitions"][0] == before["definitions"][0]
        assert data["attributes"][0] == stamps
        assert matches(base) == [("unique", [n]) for _, n in elements]
    old = matches(copy)
    assert old[-3:] == [("unique", [n]) for n in (front, back, foot)]
    counts = [2, 2, 1, 2, 1] if divided else [2, 3, 1]
    assert [len(m[1]) for m in old[:-3]] == counts
    assert [m[0] for m in old[:-3]] == ["ambiguous" if n > 1 else "unique" for n in counts]
    successors = {e: match[1] for e, match in zip(source_edges, old)}
    mesh = data["definitions"][-1]
    for flag in ("soft", "hidden"):
        assert mesh[flag] == sorted(i for e in stock[flag] for i in successors[e])
    actual = data["attributes"][-1]
    expected = [dict(row, edge=i) for row in strokes for i in successors[row["edge"]]]
    assert actual["edges"] == sorted(expected, key=lambda r: r["edge"])
    additions = [dict(paint, face=i) for i in range(len(source["faces"]), len(mesh["faces"]))]
    assert len(additions) == 3 and actual["faces"] == stamps["faces"] + additions
    assert document.history.undo() and first.mesh is twin.mesh
    assert results(document, [both], "query") == [before]
    assert document.history.redo() and results(document, checks, "query") == live[-3:]
    done = execute_cli([cli, "run", "--open", start, "--output", result], recipe("apply", batch))
    assert done["results"] == live and len(done["events"]) == 1
    assert native_query(cli, result, checks) == live[-3:]


def test_orthogonal_flat_outline_is_not_a_parameterized_wall(document, tmp_path):
    shape = {"op": "polygon", "as": "room",
             "vertices": [[0, 0], [4000, 0], [4000, 1000], [1000, 1000], [1000, 3000], [0, 3000]]}
    partition = edit(ROOM, dict(kind="inset_rectangle", face=0, corners=[[200, 200, 0], [800, 800, 0]]))
    steps = [shape, partition, read(ROOM)]
    old = results(document, steps)[-1]["definitions"]
    assert len(old[0]["faces"]) == 2
    file = tmp_path / "平面分区.fm"
    cli, _ = binaries()
    new = execute_cli([cli, "run", "--output", file], recipe("apply", steps))
    uid, = new["events"][0]["changes"]["created"]
    after, = native_query(cli, file, [read({"id": uid})])
    assert after["definitions"] == old


@pytest.mark.parametrize("reverse", [False, True])
def test_one_painted_support_splits_in_two_without_swapping_its_sides(document, tmp_path, reverse):
    cli, _ = binaries()
    points = [[x, y, z] for y in (0, 200) for x, z in ((0, 0), (4000, 0), (4000, 3000), (0, 3000))]
    faces = [[[0, 1, 2, 3]], [[5, 4, 7, 6]], [[1, 0, 4, 5]], [[1, 5, 6, 2]],
             [[3, 2, 6, 7]], [[3, 7, 4, 0]]]
    sides = [[0, 1], [5, 4]]
    if reverse:
        sides = [e[::-1] for e in reversed(sides)]
        faces.reverse()
    bottom = faces.index([[1, 0, 4, 5]])
    front = faces.index([[0, 1, 2, 3]])
    # The split support must inherit its own paint, independent of the panel.
    skin = dict(ATTRS["faces"][0], face=front)
    sole = dict(skin, face=bottom, layer="轮廓", material=skin["back_material"], back_material=skin["material"])
    strokes = [dict(ATTRS["edges"][0], edge=i, material=mat) for i, mat in enumerate(("深蓝", "砂岩"))]
    stock = dict(points=points, edges=sides, faces=faces)
    attrs = dict(edges=strokes, faces=sorted([skin, sole], key=lambda p: p["face"]))
    results(document, [*SETUP[:4], dict(SETUP[4], mesh=stock, attributes=attrs)])
    target = {"id": document.scene.groups[0].uid}
    state, = results(document, [read(target)], "query")
    handle = state["instances"][0]["handle"]
    before, after = tmp_path / "带色底面.fm", tmp_path / "两片底面.fm"
    igz.save_scene(document.scene, before)
    cuts = [edit(target, dict(kind="inset_rectangle", face=front, join_boundary=True,
                              corners=[[1400, 0, 0], [2600, 0, 2100]]), handle)]
    hit = results(document, [*cuts, rays(target, SOUTH)], "preview")[-1]
    panel = hit["items"][0]["face"]
    pending, = hit["targets"]
    cuts.append(edit(target, dict(kind="pull_face", face=panel, distance=-200), pending))
    review = [read(target), resolve(target, handle, ("face", bottom), ("edge", 0), ("edge", 1)),
              resolve(target, pending, ("face", panel)), {"op": "inspect", "target": target}]
    reply = results(document, [*cuts, *review])
    now, split, cap, audit = reply[-4:]
    assert audit["topology"]["watertight"] and audit["topology"]["consistent_winding"]
    assert audit["topology"]["volume_m3"] == pytest.approx(1.896)
    assert matches(cap) == [("removed", [])]
    old = matches(split)
    assert all(s == "ambiguous" and len(items) == 2 for s, items in old)
    actual, = now["attributes"]
    expected_edges = [dict(strokes[i], edge=e) for i, (_, rows) in enumerate(old[1:]) for e in rows]
    assert actual["edges"] == sorted(expected_edges, key=lambda p: p["edge"])
    supports = old[0][1]
    assert len(actual["faces"]) == 6
    for f in actual["faces"]:
        assert f == dict(sole if f["face"] in supports else skin, face=f["face"])
    assert document.history.undo() and results(document, [read(target)], "query") == [state]
    assert document.history.redo() and results(document, review, "query") == reply[-4:]
    applied = execute_cli([cli, "run", "--open", before, "--output", after],
                          recipe("apply", [*cuts, *review]))
    assert len(applied["events"]) == 1 and applied["results"] == reply
    assert native_query(cli, after, review) == reply[-4:]
