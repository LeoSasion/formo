# SPDX-License-Identifier: GPL-3.0-or-later
"""Shared columns: exterior corners, sloping junctions and an existing facade."""
import pytest

from tests.test_formo_model_api import binaries, execute_cli, recipe
from tests.test_formo_model_attribute_plugin import ATTRS, SETUP
from tests.test_formo_model_attributes import assign, read
from tests.test_formo_model_connected import DIMENSIONS, EAST, ROOM, SOUTH, edges, picks, point_index, rays
from tests.test_formo_model_edit_topology import edit, matches, resolve
from tests.test_formo_model_files import example, native_query
from tests.test_formo_model_local_pull import PULL, pulling, ray, sight
from tests.test_formo_model_panel_pull import PAINT
from tests.test_formo_model_terrace import compare_routes
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import guest

CELLS = ([1875, 3000], [625, 1500], [1875, 1500])


def built(cli, folder, name, steps, source=None):
    path = folder / f"{name}.fm"
    args = ["--open", source] if source else []
    made = execute_cli([cli, "run", *args, "--output", path], recipe("apply", steps))
    assert len(made["events"]) == 1
    return path, made


def seed_column(cli, folder, mm, *, reverse=False, locked=False):
    seed, = example("inclined-grid")
    for point in seed["mesh"]["points"]:
        point[2] = 0
    if reverse:
        for edge in seed["mesh"]["edges"]:
            edge.reverse()
        for face in seed["mesh"]["faces"]:
            face[0] = face[0][1:] + face[0][:1]
    seed["attributes"] = {"faces": [dict(PAINT, face=i) for i in (3, 4, 7)]}
    ref = {"ref": "grid"}
    plain, batch = built(cli, folder, "共角", [*SETUP[:4], seed,
        edit(ref, {"kind": "pull_face", "face": 7, "distance": mm}), read(ref)])
    table = batch["results"][-1]
    h = table["instances"][0]["handle"]
    t = {"id": h["path"][0]}
    mesh, = table["definitions"]
    attrs, = table["attributes"]
    vertices = [point_index(mesh, [1250, 2000, z]) for z in (0, mm)]
    edge, = [i for i, e in enumerate(mesh["edges"]) if set(e) == set(vertices)]
    walls = [i for i, (ring,) in enumerate(mesh["faces"]) if set(vertices) <= set(ring)]
    assert len(walls) == 2
    wall, = [i for i in walls if all(mesh["points"][v][1] == 2 for v in mesh["faces"][i][0])]
    change = assign(edges=[dict(ATTRS["edges"][0], edge=edge)],
                    faces=[dict(PAINT, face=wall) if f["face"] == wall else f for f in attrs["faces"]])
    tinted, updated = built(cli, folder, "共棱上色", [edit(t, change, h), read(t)], plain)
    h = updated["results"][-1]["instances"][0]["handle"]
    label = {"op": "add_dimension", "target": t, "offset": [-200, 0, 0],
             "binding": {"kind": "vertices", "vertices": vertices, "expected": h}}
    commands = [label]
    if locked:
        commands.append(dict(op="set_layer_state", name="轮廓", locked=True))
    source, _ = built(cli, folder, "标注", commands, tinted)
    old = resolve(t, h, ("edge", edge), ("face", wall), *[("vertex", v) for v in vertices])
    return t, source, [read(t), old, DIMENSIONS, sight(t, *CELLS)]


def check_column(rows, levels, walls):
    table, refs, labels, _ = rows
    mesh, = table["definitions"]
    attrs, = table["attributes"]
    by_edge = {v["edge"]: v for v in attrs["edges"]}
    by_face = {v["face"]: v for v in attrs["faces"]}
    stations = [point_index(mesh, [1250, 2000, mm]) for mm in levels]
    segments = {i for i, e in enumerate(mesh["edges"]) if set(e) <= set(stations)}
    assert len(segments) == len(stations) - 1
    edge, wall, *ends = matches(refs)
    assert edge == ("unique" if len(segments) == 1 else "ambiguous", sorted(segments))
    assert {tuple(sorted(mesh["edges"][k])) for k in segments} == {
        tuple(sorted(pair)) for pair in zip(stations, stations[1:])}
    for k in segments:
        assert by_edge[k] == dict(ATTRS["edges"][0], edge=k)
    assert wall[0] == ("ambiguous" if walls == 2 else "unique")
    assert len(wall[1]) == walls
    for i in wall[1]:
        assert by_face[i] == dict(PAINT, face=i)
    label, = labels["items"]
    assert label["length_m"] == pytest.approx(levels[-1] / 1000)
    for p, v, ref in zip(label["anchors_m"], (stations[0], stations[-1]), ends, strict=True):
        assert ref == ("unique", [v]) and mesh["points"][v] == p


@pytest.mark.parametrize("reverse", [False, True])
def test_two_successive_cuts_of_one_painted_spine_and_both_anchors(tmp_path, reverse):
    cli, _ = binaries()
    t, source, view = seed_column(cli, tmp_path, 450, reverse=reverse)
    before = native_query(cli, source, view)
    check_column(before, [0, 450], 1)
    for i, mm, levels in [(1, 250, [0, 250, 450]), (2, 150, [0, 150, 250, 450])]:
        h, = before[-1]["targets"]
        cmd = pulling(t, h, before[-1]["items"][i]["face"], mm)
        direct, made = built(cli, tmp_path, f"直接{i}", [cmd], source)
        after = native_query(cli, direct, view)
        check_column(after, levels, i)
        params = dict(handle=h, ray_mm=ray(CELLS[i]), distance_mm=mm)
        saved = tmp_path / f"来宾{i}.fm"
        compare_routes(source, direct, saved, view, before, after, cmd, params, made, -mm,
                       permissions=i == 1)
        before, source = after, saved


def test_a_locked_station_cannot_be_split_by_a_diagonal_edit(tmp_path):
    cli, _ = binaries()
    t, source, view = seed_column(cli, tmp_path, 450, locked=True)
    with connect("--open", source, "--allow-modeling", "--plugin", guest()) as call:
        before = call(body=recipe("query", view))
        target, = before["results"][-1]["targets"]
        params = dict(handle=target, ray_mm=ray(CELLS[1]), distance_mm=250)
        for action in ("preview", "apply"):
            denied = call(PULL, dict(action=action, arguments=params, base=before["revision"]))
            assert not denied["events"] and denied["error"]["code"] == "layer", denied
            assert call(body=recipe("query", view)) == before

def facade(cli, folder):
    steps = picks()
    # A vertical cut hits one original face, each cross stroke hits four.
    for start, end, probes in [
        *(([x, 0, 0], [x, 0, 3000], [(x, 1500)]) for x in (4000, 6000, 5000, 7000)),
        *(([4000, 0, z], [8000, 0, z], [(x, z) for x in (4500, 5500, 6500, 7500)])
          for z in (1500, 750, 2250)),
    ]:
        probe = [edges(ROOM, start, end), rays(ROOM, *[front(p) for p in probes])]
        preview = execute_cli([cli, "run"], recipe("preview", [*steps, *probe]))
        snaps, hits = preview["results"][-2:]
        path = [hit["face"] for hit in hits["items"]]
        ends = [{k: hit[k] for k in ("edge", "parameter")} for hit in snaps["items"]]
        rule = dict(kind="cut_across", faces=path) if len(path) > 1 else dict(kind="cut_face", face=path[0])
        steps.append(edit(ROOM, dict(rule, ends=ends, join_crossings=True)))
    return built(cli, folder, "分割立面", [*steps, read(ROOM)])


def front(p):
    return ([p[0], -800, p[1]], [0, 1, 0])


RELIEF = [(5500, 1875), (6500, 1125), (5500, 1125)]


def test_same_room_through_door_and_window_survive_three_touching_lifts(tmp_path):
    cli, _ = binaries()
    source, made = facade(cli, tmp_path)
    t = {"id": made["events"][0]["changes"]["created"][0]}
    paths = [*map(front, RELIEF), SOUTH, EAST, ([7400, 1600, 500], [0, 0, -1])]
    view = [read(t), {"op": "inspect", "target": t}, rays(t, *paths)]

    def verify_room(rows, offsets):
        table, stats, sighted = rows
        mesh, = table["definitions"]
        h, = sighted["targets"]
        assert h["path"] == [t["id"]]
        assert table["instances"][0]["handle"] == h
        n = sum(mm > 0 for mm in offsets)
        a, b, c = offsets
        seams = int(a == c != 0) + int(b == c != 0)
        corner = int(a == b != 0 and a != c)
        assert [len(mesh[k]) for k in ("points", "edges", "faces")] == [
            55 + 4*n - 2*seams - corner, 88 + 8*n - 3*seams - corner, 34 + 4*n - seams]
        items = sighted["items"]
        assert items[3:5] == [None, None]
        assert items[5]["point"] == pytest.approx([7.4, 1.6, 0])
        for hit, (x, z), mm in zip(items[:3], RELIEF, offsets, strict=True):
            assert hit["id"] == t["id"] and hit["normal"] == [0, -1, 0]
            assert hit["point"] == pytest.approx([x/1000, -mm/1000, z/1000])
        topology = stats["topology"]
        assert topology["shells"] == 1 and not topology["loose_edges"] and not topology["degenerate_faces"]
        assert topology["volume_m3"] is None
        # Each rectangular lift adds 3.5 times its depth. A shared wall
        # is present exactly once over the common part of two intervals.
        assert topology["area_m2"] == pytest.approx(209.98 + (3.5*sum(offsets) - min(a,c) - .75*min(b,c))/1000)
        column = [point_index(mesh, [6000, -mm, 1500]) for mm in sorted({0, *offsets})]
        assert sorted(sorted(e) for e in mesh["edges"] if set(e) <= set(column)) == sorted(
            sorted(e) for e in zip(column, column[1:]))
        return h

    offsets = [0, 0, 0]
    state = native_query(cli, source, view)
    for step, (cell, delta) in enumerate([
            (0, 400), (1, 250), (2, 200), (0, 50),  # original wall
            (2, 50), (2, 200), (2, 100), (2, -400),  # both levels, pass and reverse
            (0, -200), (2, 100), (2, 250),  # diagonal contact, equal fan, leave it
    ]):
        handle = verify_room(state, offsets)
        hit = state[-1]["items"][cell]
        direct_cmd = pulling(t, handle, hit["face"], delta)
        direct, reply = built(cli, tmp_path, f"命令{step}", [direct_cmd], source)
        offsets[cell] += delta
        expected = native_query(cli, direct, view)
        verify_room(expected, offsets)
        args = dict(handle=handle, ray_mm=view[-1]["rays"][cell])
        ref = next((i for i, z in enumerate(offsets) if cell != i and z == offsets[cell]), None)
        if ref is None:
            args["distance_mm"] = delta
        else:
            args["level_face"] = state[-1]["items"][ref]["face"]
        saved = tmp_path / f"重开{step}.fm"
        with connect("--open", source, "--allow-modeling", "--allow-save", "--plugin", guest(),
                     "--output", saved) as call:
            before = call(body=recipe("query", view))
            assert before["results"] == state
            base = before["revision"]
            failed = call(body=recipe("apply", [direct_cmd, direct_cmd], base))
            assert failed["error"]["code"] == "conflict" and not failed["events"]
            dry = call(PULL, dict(action="preview", arguments=args))
            assert dry["ok"] and not dry["events"], dry
            assert call(body=recipe("query", view)) == before
            made = call(PULL, dict(action="apply", arguments=args, base=base))
            assert made["results"] == dry["results"] == reply["results"]
            assert made["plugin"]["data"]["face"] == hit["face"]
            if ref is not None:
                level = made["plugin"]["data"]["level"]
                assert level["face"] == args["level_face"]
                assert level["distance_m"] == pytest.approx(delta / 1000, abs=1e-7)
                stale = call(PULL, dict(action="apply", arguments=args, base=made["revision"]))
                assert stale["error"]["code"] == "conflict" and not stale["events"]
            assert len(made["events"]) == 1
            assert call(body=recipe("query", view))["results"] == expected
            undo = call(body=recipe("undo", base=made["revision"]))
            assert call(body=recipe("query", view))["results"] == state
            redo = call(body=recipe("redo", base=undo["revision"]))
            assert call("save_document", {"base": redo["revision"]})["saved"]
        assert direct.read_bytes() == saved.read_bytes()
        state, source = expected, saved

@pytest.mark.parametrize("cell", [0, 2])
@pytest.mark.parametrize("delta", [-50, 50])
def test_level_corner_keeps_original_top_anchors_and_side_paint(tmp_path, cell, delta):
    cli, _ = binaries()
    t, source, view = seed_column(cli, tmp_path, 300)
    rows = native_query(cli, source, view)
    for i in (1, 2):
        h, = rows[-1]["targets"]
        step = pulling(t, h, rows[-1]["items"][i]["face"], 300)
        source, _ = built(cli, tmp_path, f"接平{i}", [step], source)
        rows = native_query(cli, source, view)
    check_column(rows, [0, 300], 1)
    mesh = rows[0]["definitions"][0]
    a, b = [point_index(mesh, [x, 2000, 300]) for x in (1250, 2500)]
    edge, = [i for i, e in enumerate(mesh["edges"]) if set(e) == {a, b}]
    h, = rows[-1]["targets"]
    view.append(resolve(t, h, ("edge", edge), ("vertex", a), ("vertex", b)))
    before = native_query(cli, source, view)
    request = pulling(t, h, before[3]["items"][cell]["face"], delta)
    direct, made = built(cli, tmp_path, "分离", [request], source)
    after = native_query(cli, direct, view)
    table, _, dims, hits, seam = after
    assert dims["items"][0]["anchors_m"] == before[2]["items"][0]["anchors_m"]
    graph, = table["definitions"]
    attrs, = table["attributes"]
    top, *vertices = matches(seam)
    assert top == ("unique", [edge])
    for original, (kind, ids) in zip((a,b), vertices, strict=True):
        assert kind == "unique" and ids[0] in graph["edges"][edge]
        assert graph["points"][ids[0]] == mesh["points"][original]
    for i, hit in enumerate(hits["items"]):
        assert hit["point"][2]*1000 == pytest.approx(300 + (delta if i == cell else 0), abs=.05)
    faces = {r["face"]: r for r in attrs["faces"]}
    panels = sorted((max(graph["points"][v][2] for v in ring), i)
                    for i, (ring,) in enumerate(graph["faces"])
                    if all(graph["points"][v][1] == 2 and 1.25 <= graph["points"][v][0] <= 2.5 for v in ring))
    (_, low), (_, high) = panels
    assert faces[low] == dict(PAINT, face=low)
    if delta < 0:
        upper = dict(PAINT, face=high)
        if cell == 0:
            upper["material"], upper["back_material"] = upper["back_material"], upper["material"]
        assert faces[high] == upper
    else:
        assert faces[high] == {"face": high, "material": PAINT["material"]}
    params = dict(handle=h, ray_mm=ray(CELLS[cell]), distance_mm=delta)
    compare_routes(source, direct, tmp_path / "共享标注.fm", view, before, after, request,
                   params, made, -400)

def test_hidden_shoulder_on_a_diagonal_neighbor_is_not_a_free_contact(tmp_path):
    cli, _ = binaries()
    t, source, view = seed_column(cli, tmp_path, 450)
    table, _, _, hits = native_query(cli, source, view)
    h, = hits["targets"]
    graph, = table["definitions"]
    common = {point_index(graph, [1250, 2000, z]) for z in [0, 450]}
    shoulder, = [i for i, (ring,) in enumerate(graph["faces"])
                 if common <= set(ring) and all(graph["points"][k][0] == 1.25 for k in ring)]
    change = assign(faces=[dict(face=shoulder, hidden=True)])
    hidden, _ = built(cli, tmp_path, "隐藏背侧", [edit(t, change, h)], source)
    with connect("--open", hidden, "--allow-modeling") as call:
        before = call(body=recipe("query", view))
        current, = before["results"][-1]["targets"]
        stroke = pulling(t, current, hits["items"][1]["face"], 250)
        for mode in ("preview", "apply"):
            fail = call(body=recipe(mode, [stroke], before["revision"]))
            assert fail["error"]["code"] == "hidden" and not fail["events"]
            assert call(body=recipe("query", view)) == before
