# SPDX-License-Identifier: GPL-3.0-or-later
"""Open a real inclined sheet from hits, including separate processes and histories."""
import math

import pytest

from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_attributes import read
from tests.test_formo_model_edit_topology import edit, matches, resolve, results
from tests.test_formo_model_files import example, native_query
from tests.test_formo_model_local_pull import PULL, measure, pulling, ray, sight
from tests.test_formo_model_profile_loop import INSET
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import guest


THICKNESS = 100 * math.sqrt(5)
TRI = [[500, 400, 450], [1800, 400, 450], [1000, 2100, 1300]]
BENT = [[2200, 500, 500], [4400, 500, 500], [4400, 1300, 900],
        [3100, 1300, 900], [3100, 2600, 1550], [2200, 2600, 1550]]
A, B = [1000, 900], [2500, 1800]
PROBES = [A, B, [3900, 1100], [4000, 2200], [2900, 3500]]
CUTS = [(A, TRI), (B, BENT)]


def start():
    sheet = example("raised-profile")[0]
    sheet["attributes"] = {"faces": [
        {"face": 0, "material": "Clay", "back_material": "Ink", "layer": "Dividers"}]}
    return [*example("join-wires")[:3], sheet]


def final_read(target):
    return [read(target), measure(target), dict(sight(target, *PROBES), op="trace_rays", limit=8)]


def check_punch(rows, cut_count=2):
    graph, report, stacks = rows
    shape = graph["definitions"][0]
    counts = [len(shape[k]) for k in ("points", "edges", "faces")]
    assert counts == ([14, 21, 9] if cut_count == 1 else [26, 39, 15])
    assert [i["total"] for i in stacks["items"]] == ([0, 2, 2, 2, 2] if cut_count == 1 else [0, 0, 0, 2, 2])
    topology = report["topology"]
    assert topology["watertight"] and topology["consistent_winding"], topology
    removed = .5 * 1.3 * 1.7 + (0 if cut_count == 1 else 2.2 * .8 + .9 * 1.3)
    assert topology["volume_m3"] == pytest.approx((20 - removed) * .25)
    # The bottom paint is reversed when the sheet first becomes a solid.
    paints = graph["attributes"][0]["faces"]
    assert paints[0]["material"] == "Ink" and paints[0]["back_material"] == "Clay"
    assert len(paints) == counts[2]
    for row in paints[6:]:
        assert row["material"] == "Clay" and row["back_material"] == "Ink"
        assert row["layer"] == "Dividers"


def inset(target, handle, face, points):
    return edit(target, {"kind": "inset_loop", "face": face, "points": points}, handle)


def test_picked_inclined_cuts_one_batch_checks_raw_cli_and_live_rollback(document, tmp_path):
    cli, _ = binaries()
    target = {"ref": "panel"}
    steps = start()

    def hit(xy):
        out = results(document, [*steps, sight(target, xy)], "preview")[-1]
        return out["items"][0]["face"]

    steps.append(pulling(target, None, hit(A), THICKNESS))
    for point, points in CUTS:
        steps.append(inset(target, None, hit(point), points))
        panel = hit(point)
        for d in (-THICKNESS - .1, -THICKNESS + .09):
            rejected = [*steps, pulling(target, None, panel, d)]
            for action in ("preview", "apply"):
                fail = apply(document, rejected, action=action)
                assert fail["error"]["code"] == "pull_contact" and not fail["events"], fail
                assert not document.history.undo_stack and not document.scene.groups
        steps.append(pulling(target, None, panel, -THICKNESS))
    steps.extend(final_read(target))
    reply = results(document, steps)
    check_punch(reply[-3:])
    assert document.history.undo() and not document.scene.groups and document.history.redo()
    saved = tmp_path / "斜面双孔.fm"
    direct = execute_cli([cli, "run", "--output", saved], recipe("apply", steps))
    assert len(direct["events"]) == 1
    uid, = direct["events"][0]["changes"]["created"]
    fresh = native_query(cli, saved, final_read({"id": uid}))
    check_punch(fresh)
    for key in ("definitions", "attributes"):
        assert fresh[0][key] == reply[-3][key]


@pytest.mark.parametrize("through", [False, True])
def test_original_face_resolution_after_both_guest_punches_and_reopening(tmp_path, through):
    cli, _ = binaries()
    flags = ["--plugin", guest()]
    seed, first, final = [tmp_path / (name + ".fm") for name in ("seed", "first", "both")]
    initial = execute_cli([cli, "run", "--output", seed], recipe("apply", start()))
    uid, = initial["events"][0]["changes"]["created"]
    target = {"id": uid}
    for i, (src, dst) in enumerate(((seed, first), (first, final))):
        pick, points = CUTS[i]
        with connect(*flags, "--open", src, "--output", dst, "--allow-save", "--allow-modeling") as call:
            def locate():
                frame = call(body=recipe("query", [sight(target, pick)]))
                result, = frame["results"]
                return frame["revision"], result["targets"][0], result["items"][0]["face"]

            base, handle, host = locate()
            if i == 0:
                up = dict(handle=handle, ray_mm=ray(pick), distance_mm=THICKNESS)
                done = call(PULL, dict(action="apply", arguments=up, base=base))
                assert done["ok"] and len(done["events"]) == 1, done
                base, handle, host = locate()
            else:
                check_punch(call(body=recipe("query", final_read(target)))["results"], 1)
            stroke = dict(handle=handle, face=host, points_mm=points)
            added = call(INSET, dict(action="apply", arguments=stroke, base=base))
            assert added["ok"] and len(added["events"]) == 1, added
            base, observed, panel = locate()
            assert observed != handle and panel != host
            refs = resolve(target, observed, ("face", host), ("face", panel))
            before = call(body=recipe("query", [read(target), refs]))["results"]
            args = dict(handle=observed, ray_mm=ray(pick), distance_mm=-THICKNESS)
            for wrong, reason in [(dict(handle=handle), "conflict"),
                                  (dict(distance_mm=-THICKNESS - .1), "pull_contact")]:
                fail = call(PULL, dict(action="apply", arguments={**args, **wrong}, base=base))
                assert fail["error"]["code"] == reason and not fail["events"], fail
            probe = {"op": "pull_target", "target": target, "face": panel, "expected": observed}
            state = call(body=recipe("query", [probe], base=base))
            hint, = state["results"]
            assert not state["events"] and hint["handle"] == observed and hint["face"] == panel
            assert hint["stop"]["depth_m"] == pytest.approx(THICKNESS / 1000)
            if through:
                args = dict(handle=observed, ray_mm=ray(pick), through=True)
                for invalid in (dict(args, keep_base=True), dict(args, distance_mm=-50),
                                dict(args, through=False)):
                    fail = call(PULL, dict(action="apply", arguments=invalid, base=base))
                    assert not fail["ok"] and not fail["events"], fail
                info = call(PULL, dict(action="query", arguments=args))
                assert info["plugin"]["data"]["stop"] == hint["stop"], info
            preview = call(PULL, dict(action="preview", arguments=args))
            assert preview["ok"] and preview["plugin"]["data"]["face"] == panel
            assert call(body=recipe("query", [read(target), refs]))["results"] == before
            done = call(PULL, dict(action="apply", arguments=args, base=base))
            assert done["ok"] and len(done["events"]) == 1, done
            # Same ray no longer hits the mesh. A stale target is still
            # identified as stale before interpreting a geometric miss.
            current = call(body=recipe("query", [sight(target, pick)]))["results"][0]["targets"][0]
            for handle, reason in ((observed, "conflict"), (current, "miss")):
                lost = call(PULL, dict(action="apply", arguments=dict(args, handle=handle), base=done["revision"]))
                assert lost["error"]["code"] == reason and not lost["events"], lost
            readback = [*final_read(target), refs]
            after = call(body=recipe("query", readback))["results"]
            check_punch(after[:3], i + 1)
            assert matches(after[-1]) == [("unique", [host]), ("removed", [])]
            undone = call(body=recipe("undo", base=done["revision"]))
            assert call(body=recipe("query", [read(target), refs]))["results"] == before
            redone = call(body=recipe("redo", base=undone["revision"]))
            assert call(body=recipe("query", readback))["results"] == after
            assert call("save_document", {"base": redone["revision"]})["saved"]
        assert native_query(cli, dst, readback) == after


@pytest.mark.parametrize("open_first", [True, False])
def test_earlier_triangle_retirement_preserves_later_window_controls_and_dimensions(tmp_path, open_first):
    cli, _ = binaries()
    free = example("free-window")
    source = {"ref": "block"}
    triangle = [[250, 0, 1000], [1000, 0, 1000], [500, 0, 2000]]

    def front(target):
        return dict(sight(target), rays=[{"origin": [x, -1000, 1400], "direction": [0, 1, 0]}
                                         for x in (500, 2000, 2700, 2900)])

    def handle(graph):
        return graph["instances"][0]["handle"]

    def window_edge(graph):
        mesh, = graph["definitions"]
        matches = [i for i, pair in enumerate(mesh["edges"])
                   if all(math.dist(mesh["points"][v][:2], [2.6, 0]) < .00005 for v in pair)]
        edge, = matches
        return edge

    raw, pin, cut, both, changed = [tmp_path / f"{i}.fm" for i in range(5)]
    hit = execute_cli([cli, "run"], recipe("preview", [*free[:2], front(source)]))
    host = hit["results"][-1]["items"][0]["face"]
    window = edit(source, dict(free[2]["edit"], face=host))
    steps = [*free[:2], inset(source, None, host, triangle), window, front(source)]
    if open_first:
        stage = execute_cli([cli, "run"], recipe("preview", steps))["results"][-1]
        steps.insert(-1, pulling(source, None, stage["items"][1]["face"], -200))
    reply = execute_cli([cli, "run", "--output", raw], recipe("apply", steps))
    uid, = reply["events"][0]["changes"]["created"]
    target = {"id": uid}
    query = [read(target), front(target), {"op": "list_dimensions", "limit": 4}]
    raw_mesh, hits, _ = native_query(cli, raw, query)
    panel = hits["items"][0]["face"]
    original = handle(raw_mesh)
    if not open_first:
        waiting = hits["items"][1]["face"]
        assert panel < waiting
    edge = window_edge(raw_mesh)
    pts = raw_mesh["definitions"][0]["points"]
    vertices = [pts.index(v) for v in ([.25, 0, 1], [1, 0, 1])]
    dim = {"op": "add_dimension", "target": target, "offset": [0, 0, -80],
           "binding": {"kind": "vertices", "vertices": vertices, "expected": original}}
    execute_cli([cli, "run", "--open", raw, "--output", pin], recipe("apply", [dim]))
    saved, _, labels = native_query(cli, pin, query)
    h = handle(saved)
    refs = resolve(target, h, ("face", panel), ("edge", edge), ("face", host))
    punch = pulling(target, h, panel, -200)
    execute_cli([cli, "run", "--open", pin, "--output", cut], recipe("apply", [punch]))
    graph, opened, attached, change = native_query(cli, cut, [*query, refs])
    assert opened["items"][0] is None
    assert matches(change) == [("removed", []), ("unique", [edge]), ("unique", [host])]
    assert attached["items"] == labels["items"]
    intermediate = cut
    if not open_first:
        face = opened["items"][1]["face"]
        assert face == waiting - 1
        op = pulling(target, handle(graph), face, -200)
        execute_cli([cli, "run", "--open", cut, "--output", both], recipe("apply", [op]))
        graph, opened, _ = native_query(cli, both, query)
        intermediate = both
    assert opened["items"][1] is None and opened["items"][2] is not None
    assert window_edge(graph) == edge
    op = edit(target, {"kind": "move_opening_edge", "edge": edge, "distance": 200}, handle(graph))
    execute_cli([cli, "run", "--open", intermediate, "--output", changed], recipe("apply", [op]))
    _, resized, anchors, report = native_query(cli, changed, [*query, measure(target)])
    assert [item is None for item in resized["items"]] == [True, True, True, False]
    assert anchors["items"] == labels["items"] and report["topology"]["watertight"]
    assert report["topology"]["volume_m3"] == pytest.approx((4 * 3 - 1.4 * 1.5 - .75 * .5) * .2)


@pytest.mark.parametrize("shared", [False, True])
def test_through_on_mirrored_occurrence_respects_definition_scope(tmp_path, shared):
    from tests.test_formo_model_component_topology import PRIVATE, definition

    cli, _ = binaries()
    seed, direct, wasm = [tmp_path / (name + ".fm") for name in ("pair", "native", "guest")]
    panel, mirror = {"ref": "panel"}, {"ref": "reverse"}
    setup = [*example("sloped-through"), {"op": "make_component", "target": panel},
             {"op": "instance", "as": "reverse", "origin": [6000, 0, 0], "target": panel},
             {"op": "mirror", "target": mirror, "axis": "z"}, read(panel, mirror)]
    graph = execute_cli([cli, "run", "--output", seed], recipe("apply", setup))["results"][-1]
    a, b = [row["handle"] for row in graph["instances"]]
    assert a["owner"] == b["owner"] and a["path"] != b["path"]
    original, mirrored = [{"id": item["path"][0]} for item in (a, b)]
    up = {"origin": [6000 + A[0], A[1], -5000], "direction": [0, 0, 1]}
    cast = dict(sight(mirrored), rays=[up])
    query = [sight(original, A, B), cast, read(original, mirrored), measure(original), measure(mirrored)]
    before = native_query(cli, seed, query)
    hit, = before[1]["items"]
    assert hit["normal"][2] < 0 and before[1]["targets"] == [b]
    check = {"op": "pull_target", "target": mirrored, "face": hit["face"], "expected": b}
    result, = native_query(cli, seed, [check])
    assert result["handle"] == b
    depth = result["stop"]["depth_m"]
    assert depth == pytest.approx(THICKNESS / 1000)
    scope = definition(2) if shared else PRIVATE
    op = dict(pulling(mirrored, b, hit["face"], -1000 * depth), scope=scope)
    execute_cli([cli, "run", "--open", seed, "--output", direct], recipe("apply", [op]))
    command = [cli, "run", "--open", seed, "--output", wasm, "--plugin", guest(), "--command", PULL]
    args = {"handle": b, "scope": scope, "ray_mm": up, "through": True}
    done = execute_cli(command, dict(action="apply", arguments=args))
    assert len(done["events"]) == 1 and done["plugin"]["data"]["stop"] == result["stop"]
    after = native_query(cli, wasm, query)
    assert after == native_query(cli, direct, query)
    assert (after[0]["items"][0] is None) == shared and after[0]["items"][1] is not None
    assert after[1]["items"] == [None]
    assert len(after[2]["definitions"]) == (1 if shared else 2)
    for i, inspect in enumerate(after[3:]):
        topo = inspect["topology"]
        assert topo["watertight"] and topo["consistent_winding"]
        assert topo["volume_m3"] == pytest.approx(4.72375 if i or shared else 5)


@pytest.mark.parametrize("repaint", [False, True])
def test_finish_a_reopened_recess_preserves_wall_attributes_and_history(tmp_path, repaint):
    from tests.test_formo_model_attributes import assign
    cli, _ = binaries()
    seed, direct, recess, partial = [tmp_path / (name + ".fm") for name in ("seed", "one", "first", "two")]
    target = {"ref": "panel"}
    setup = [*start(), pulling(target, None, 0, THICKNESS), sight(target, A)]
    host = execute_cli([cli, "run"], recipe("preview", setup))["results"][-1]["items"][0]["face"]
    setup = [*setup[:-1], inset(target, None, host, TRI), sight(target, A)]
    hit = execute_cli([cli, "run", "--output", seed], recipe("apply", setup))["results"][-1]
    handle = hit["targets"][0]
    target = {"id": handle["path"][0]}
    cap = hit["items"][0]["face"]
    for distance, path in ((-THICKNESS, direct), (-75, recess)):
        execute_cli([cli, "run", "--open", seed, "--output", path],
                    recipe("apply", [pulling(target, handle, cap, distance)]))
    expected = native_query(cli, direct, final_read(target))
    check_punch(expected, 1)
    with connect("--plugin", guest(), "--open", recess, "--output", partial,
                 "--allow-save", "--allow-modeling") as call:
        def query(steps):
            reply = call(body=recipe("query", steps))
            assert reply["ok"] and not reply["events"], reply
            return reply["revision"], reply["results"]

        base, (snapshot, frame) = query([read(target), sight(target, A)])
        faces = snapshot["attributes"][0]["faces"]
        assert len(faces) == 10
        assert all((f["material"], f["back_material"], f["layer"]) ==
                   ("Clay", "Ink", "Dividers") for f in faces[-3:])
        if repaint:
            changed = {**faces[-1], "material": "Ink", "back_material": "Clay"}
            change = edit(target, assign(faces=[*faces[:-1], changed]), frame["targets"][0])
            assert call(body=recipe("apply", [change], base=base))["ok"]
        base, (before, frame) = query([read(target), sight(target, A)])
        handle = frame["targets"][0]
        floor = frame["items"][0]["face"]
        refs = resolve(target, handle, ("face", floor), ("face", len(faces) - 1))
        args = dict(handle=handle, ray_mm=ray(A), through=True)
        info = call(PULL, dict(action="preview", arguments=args, base=base))
        depth = info["plugin"]["data"]["stop"]["depth_m"]
        assert 1000 * depth == pytest.approx(THICKNESS - 75, abs=.0005)
        assert query([read(target)]) == (base, [before])
        done = call(PULL, dict(action="apply", arguments=args, base=base))
        assert done["ok"] and len(done["events"]) == 1
        new, data = query([*final_read(target), refs])
        assert matches(data[-1]) == [("removed", []), ("unique", [len(faces) - 2])]
        assert data[0]["definitions"] == expected[0]["definitions"]
        paints = expected[0]["attributes"]
        if repaint:
            paints[0]["faces"][-1].update(material="Ink", back_material="Clay")
        assert data[0]["attributes"] == paints
        undo = call(body=recipe("undo", base=new))
        assert query([read(target)])[1] == [before]
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert query([*final_read(target), refs])[1] == data
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert native_query(cli, partial, [*final_read(target), refs]) == data


@pytest.mark.parametrize("hidden", [False, True])
def test_no_stop_when_a_side_is_hidden_or_only_a_rim_edge_is_locked(tmp_path, hidden):
    from tests.test_formo_model_attributes import assign

    cli, _ = binaries()
    raw = tmp_path / "protected.fm"
    target = {"ref": "block"}
    *base, inset_rect = example("free-window")[:3]
    seed = [*base, inset_rect, pulling(target, None, 6, -120)]
    ask = {"op": "pull_target", "target": target, "face": 6}
    if hidden:
        gate = [edit(target, assign(faces=[{"face": 8, "hidden": True}]))]
    else:
        gate = [{"op": "define_layer", "name": "Rim"},
                edit(target, assign(edges=[{"edge": 13, "layer": "Rim"}])),
                {"op": "set_layer_state", "name": "Rim", "locked": True}]
    setup = [*seed, ask, *gate, ask]
    result = execute_cli([cli, "run", "--output", raw], recipe("apply", setup))["results"]
    assert result[len(seed)]["stop"]["depth_m"] == pytest.approx(.08)
    assert result[-1]["stop"] is None
    handle = result[-1]["handle"]
    target = {"id": handle["path"][0]}
    check = dict(ask, target=target, expected=handle)
    with connect("--plugin", guest(), "--open", raw, "--allow-modeling") as call:
        initial = call(body=recipe("query", [check]))
        assert initial["results"][0]["stop"] is None
        shot = {"origin": [2000, -500, 1400], "direction": [0, 1, 0]}
        for values, code in [({"through": True}, "pull_target"),
                             ({"distance_mm": -80}, "hidden" if hidden else "layer")]:
            args = dict(handle=handle, ray_mm=shot, **values)
            fail = call(PULL, dict(action="apply", arguments=args, base=initial["revision"]))
            assert fail["error"]["code"] == code and not fail["events"], fail
            assert call(body=recipe("query", [check]))["revision"] == initial["revision"]


@pytest.mark.parametrize("reverse", [False, True])
def test_world_axis_tracks_the_support_instead_of_a_slightly_tilted_rounded_cap(tmp_path, reverse):
    cli, _ = binaries()
    saved = tmp_path / "axis.fm"
    sheet = example("sloped-through")[0]
    sheet["mesh"]["points"] = [[0, 0, 0], [5000, 0, 0], [5000, 4000, 0], [0, 4000, 0]]
    t = {"ref": "panel"}
    corners = [[500, 500, 200], [520, 500, 200], [500, 520, 200]]
    base = [sheet, pulling(t, None, 0, 200), inset(t, None, 1, corners), pulling(t, None, 6, -75)]
    graph = execute_cli([cli, "run"], recipe("preview", [*base, read(t)]))["results"][-1]
    mesh = graph["definitions"][0]
    top = next(i for i in mesh["faces"][6][0] if mesh["points"][i][1] > .51)
    correction = {"kind": "move_vertices", "positions": [{"vertex": top, "point": [500, 520, 125.04]}]}
    sign = -1 if reverse else 1
    shot = {"origin": [505, 505, sign * 800], "direction": [0, 0, -sign]}
    setup = [*base, edit(t, correction)]
    if reverse:
        setup.append({"op": "mirror", "target": t, "axis": "z"})
    setup.extend([dict(sight(t), rays=[shot]), {"op": "pull_target", "target": t, "face": 6}])
    hit, probe = execute_cli([cli, "run", "--output", saved], recipe("apply", setup))["results"][-2:]
    assert abs(hit["items"][0]["normal"][1]) > .001
    assert probe["axis"] == [0, 0, sign]
    assert probe["stop"]["depth_m"] == pytest.approx(.12502, abs=1e-7)
    for mode in (dict(distance_mm=20), dict(through=True)):
        args = dict(handle=hit["targets"][0], ray_mm=shot, **mode)
        answer = execute_cli([cli, "run", "--plugin", guest(), "--command", PULL, "--open", saved],
                             dict(action="preview", arguments=args))
        data = answer["plugin"]["data"]
        assert data["normal"] == hit["items"][0]["normal"] and data["axis"] == probe["axis"]
        if "through" in mode:
            assert data["stop"] == probe["stop"]


def test_depth_dimension_tracks_existing_vertices_across_two_hosts_and_a_final_cut(document, tmp_path):
    from formats import igz

    cli, _ = binaries()
    seed, pinned, adjusted, opened = [tmp_path / (s + ".fm") for s in ("cap", "measure", "plus", "full")]
    target = {"ref": "panel"}
    source = example("sloped-through")
    face = execute_cli([cli, "run"], recipe("preview", source))["results"][-1]["items"][1]["face"]
    result = execute_cli([cli, "run", "--output", seed],
                         recipe("apply", [*source, pulling(target, None, face, -100), read(target)]))
    graph = result["results"][-1]
    handle = graph["instances"][0]["handle"]
    target = {"id": handle["path"][0]}
    mesh, = graph["definitions"]
    top = mesh["faces"][face][0]
    pairs = [(v, w) for row in mesh["edges"] for v, w in (row, row[::-1]) if v in top and w not in top]
    assert len(pairs) == 6
    tip, origin = pairs[0]
    edge = next(i for i, pair in enumerate(mesh["edges"]) if set(pair) == {tip, origin})
    dim = {"op": "add_dimension", "target": target, "offset": [150, 0, 0],
           "binding": {"kind": "vertices", "vertices": [origin, tip], "expected": handle}}
    execute_cli([cli, "run", "--open", seed, "--output", pinned], recipe("apply", [dim]))
    query = [read(target), {"op": "list_dimensions", "limit": 2}, sight(target, B)]
    graph, first, hit = native_query(cli, pinned, query)
    igz.load_into(document.scene, pinned)
    anchor, = first["items"]
    assert anchor["length_m"] == pytest.approx(.1, abs=1e-6)
    fixed = anchor["anchors_m"][0]
    ref = resolve(target, hit["targets"][0], ("vertex", origin), ("vertex", tip), ("edge", edge))
    pull = pulling(target, hit["targets"][0], hit["items"][0]["face"], 40)
    # Dimensions live in the native document. Verify the transitional edit
    # against its own history and inspect the saved bindings in a fresh process.
    observations = [read(target), sight(target, B), ref]
    before = results(document, observations, "query")
    results(document, [pull])
    current = results(document, observations, "query")
    assert document.history.undo() and results(document, observations, "query") == before
    assert document.history.redo() and results(document, observations, "query") == current
    igz.save_scene(document.scene, adjusted)
    fresh = native_query(cli, adjusted, [*query, ref])
    assert fresh[1]["items"][0]["length_m"] == pytest.approx(.06, abs=1e-6)
    assert fresh[1]["items"][0]["anchors_m"][0] == fixed
    assert fresh[0]["definitions"] == current[0]["definitions"]
    assert matches(fresh[3]) == [("unique", [i]) for i in (origin, tip, edge)]
    op = [cli, "run", "--plugin", guest(), "--command", PULL, "--open", adjusted, "--output", opened]
    args = dict(handle=fresh[2]["targets"][0], ray_mm=ray(B), through=True)
    execute_cli(op, dict(action="apply", arguments=args))
    _, final, gone, kept = native_query(cli, opened, [*query, ref])
    assert gone["items"] == [None] and matches(kept) == matches(fresh[3])
    label, = final["items"]
    assert label["length_m"] == pytest.approx(THICKNESS / 1000, abs=1e-6)
    assert label["anchors_m"][0] == fixed and label["paths"] == anchor["paths"]


def test_partially_covered_sheet_keeps_the_same_side_paint_from_any_starting_corner(document):
    t = {"ref": "panel"}
    for i in range(len(TRI)):
        # A connected return covers only part of the profile. No stop or
        # two-sided reveal can be inferred just from the first vertex.
        setup = start()
        setup[-1]["mesh"] = {
            "points": [[0, 0, 0], [5000, 0, 0], [5000, 4000, 0], [0, 4000, 0],
                       [0, 0, -200], [5000, 0, -200], [5000, 1000, -200], [0, 1000, -200]],
            "faces": [[[0, 1, 2, 3]], [[1, 0, 4, 5]], [[5, 4, 7, 6]]],
        }
        points = [[x, y, 0] for x, y, _ in TRI[i:] + TRI[:i]]
        info, state = results(document, [*setup, inset(t, None, 0, points),
                                         {"op": "pull_target", "target": t, "face": 3},
                                         pulling(t, None, 3, -50), read(t)], "preview")[-3::2]
        assert info["stop"] is None
        assert state["attributes"][0]["faces"][-3:] == [
            {"face": at, "material": "Clay"} for at in (4, 5, 6)]
