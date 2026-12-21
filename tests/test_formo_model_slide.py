# SPDX-License-Identifier: GPL-3.0-or-later
"""Move a through edge on the original skins through the public modeling entry points."""
import math

import pytest

from tests.test_formo_model_api import binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_attributes import read
from tests.test_formo_model_connected import edges
from tests.test_formo_model_edit_topology import edit, matches, resolve, results
from tests.test_formo_model_files import example, native_query
from tests.test_formo_model_local_pull import measure, pulling, sight
from tests.test_formo_model_punch import BENT, THICKNESS, TRI, inset, start
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import guest

RESIZE = "formo.solid.resize_opening"
SHEET = {"ref": "panel"}


@pytest.mark.parametrize("reverse", [False, True])
def test_acute_corner_never_selects_a_different_edge_by_storage_order(tmp_path, reverse):
    cli, _ = binaries()
    path = tmp_path / "acute.fm"
    base = example("sloped-through")[0]
    base["mesh"]["points"] = [[0, 0, 0], [5000, 0, 0], [5000, 4000, 0], [0, 4000, 0]]
    tips = [[1000, 1000, 200], [2000, 750, 200], [2000, 1250, 200]]
    if reverse:
        tips = tips[1:] + tips[:1]
    ops = [base, pulling(SHEET, None, 0, 200), inset(SHEET, None, 1, tips),
           pulling(SHEET, None, 6, -200), read(SHEET)]
    graph = execute_cli([cli, "run", "--output", path], recipe("apply", ops))["results"][-1]
    handle = graph["instances"][0]["handle"]
    t = {"id": handle["path"][0]}
    # Outside the corner exclusion radius, but only 0.0364 mm from
    # each of two edges. An ordinal tie-break would edit the wrong wall.
    point = [1000.15, 1000, 200]
    with connect("--plugin", guest(), "--open", path, "--allow-modeling") as call:
        initial = call(body=recipe("query", [edges(t, point), read(t)]))
        assert initial["results"][0]["items"][0]["multiple_edges"]
        args = dict(handle=handle, point_mm=point, distance_mm=10)
        for action in ("query", "preview", "apply"):
            denied = call(RESIZE, dict(action=action, arguments=args, base=initial["revision"]))
            assert not denied["ok"], denied.get("plugin")
            assert denied["error"]["code"] == "snap" and not denied["events"]
        assert call(body=recipe("query", [edges(t, point), read(t)])) == initial
        clear = dict(args, point_mm=[1500, 875, 200])
        moved = call(RESIZE, dict(action="apply", arguments=clear, base=initial["revision"]))
        assert moved["ok"] and len(moved["events"]) == 1, moved.get("error")


def pierced(cli):
    steps = [*start(), pulling(SHEET, None, 0, THICKNESS)]

    def face(at):
        result = execute_cli([cli, "run"], recipe("preview", [*steps, sight(SHEET, at)]))
        return result["results"][-1]["items"][0]["face"]

    for xy, ring in [([1000, 900], TRI), ([2500, 1800], BENT)]:
        steps.append(inset(SHEET, None, face(xy), ring))
        steps.append(pulling(SHEET, None, face(xy), -THICKNESS))
    return steps


def resize(t, h, edge, d):
    return edit(t, {"kind": "move_opening_edge", "edge": edge, "distance": d}, h)


@pytest.mark.parametrize("back", [False, True])
def test_slide_across_two_hosts_updates_both_rims_but_only_one_dimension(document, tmp_path, back):
    from formats import igz

    cli, _ = binaries()
    seed, pinned, direct, saved, by_host = [tmp_path / f"{i}.fm" for i in range(5)]
    probes = [[1100, 400, 450], [1100, 500, 250], [3100, 1800, 1150]]
    initial = execute_cli([cli, "run", "--output", seed],
                          recipe("apply", [*pierced(cli), read(SHEET), edges(SHEET, *probes)]))
    graph, hits = initial["results"][-2:]
    source, = hits["targets"]
    t = {"id": source["path"][0]}
    assert len(graph["attributes"][0]["faces"]) == 15
    near, far, other = [hit["edge"] for hit in hits["items"]]
    mesh, = graph["definitions"]
    anchors = [mesh["edges"][edge] for edge in [near, other]]
    dimensions = [{"op": "add_dimension", "target": t, "offset": [0, -250, 0],
                   "binding": {"kind": "vertices", "vertices": v, "expected": source}} for v in anchors]
    execute_cli([cli, "run", "--open", seed, "--output", pinned], recipe("apply", dimensions))
    graph, = native_query(cli, pinned, [read(t)])
    handle = graph["instances"][0]["handle"]
    origin = [("edge", i) for i in (near, far, other)] + [("vertex", v) for v in anchors[0]]
    look = [read(t), measure(t), sight(t, [1000, 380], [3250, 2000]), resolve(t, handle, *origin)]
    labels = {"op": "list_dimensions", "limit": 4}
    distance = 170 * math.sqrt(1.25)
    args = {"handle": handle, "distance_mm": distance, "point_mm": probes[int(back)]}
    plugin = ["--plugin", guest(), "--open", pinned, "--allow-modeling", "--allow-save", "--output", saved]
    command = resize(t, handle, far if back else near, distance)
    with connect(*plugin) as call:
        def observe():
            reply = call(body=recipe("query", [*look, labels]))
            assert reply["ok"] and not reply["events"]
            return reply["revision"], reply["results"]

        base, before = observe()
        expected = call(RESIZE, dict(action="preview", arguments=args, base=base))
        assert expected["ok"] and expected["plugin"]["data"]["hit"]["edge"] == command["edit"]["edge"]
        new = expected["results"][0]["handle"]
        rejected = call(body=recipe("apply", [command, resize(t, new, near, -2200)], base=base))
        assert not rejected["ok"] and rejected["error"]["step"] == 1 and not rejected["events"]
        assert observe() == (base, before)
        moved = call(RESIZE, dict(action="apply", arguments=args, base=base))
        assert moved["results"] == expected["results"] and len(moved["events"]) == 1
        rev, current = observe()
        stale = call(RESIZE, dict(action="apply", arguments=args, base=rev))
        assert stale["error"]["code"] == "conflict" and not stale["events"]
        undo = call(body=recipe("undo", base=rev))
        assert observe()[1] == before
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert observe()[1] == current
        assert call("save_document", {"base": redo["revision"]})["saved"]

    execute_cli([cli, "run", "--open", pinned, "--output", direct], recipe("apply", [command]))
    assert saved.read_bytes() == direct.read_bytes()
    assert native_query(cli, saved, [*look, labels]) == current
    mesh_after = current[0]["definitions"][0]
    assert mesh_after["faces"] == mesh["faces"] and mesh_after["edges"] == mesh["edges"]
    assert current[0]["attributes"] == before[0]["attributes"]
    assert matches(current[3]) == [("unique", [i]) for _, i in origin]
    assert current[2]["items"][0] is None and current[2]["items"][1] is not None
    assert current[1]["topology"]["volume_m3"] == pytest.approx((20 - 1.43*1.87/2 - 2.93)*.25)
    width, fixed = current[4]["items"]
    assert fixed == before[4]["items"][1]
    assert width["length_m"] == pytest.approx(1.43) and width["paths"] == before[4]["items"][0]["paths"]

    igz.load_into(document.scene, pinned)
    same = results(document, [command, *look])[1:]
    assert same == current[:-1]
    assert document.history.undo() and results(document, look, "query") == before[:-1]
    assert document.history.redo()
    igz.save_scene(document.scene, by_host)
    assert native_query(cli, by_host, [*look, labels]) == current

    # Continue in the other hole. Opposite end of the triangle is untouched.
    again = resize(t, current[0]["instances"][0]["handle"], other, 200)
    next_file = tmp_path / "继续修改.fm"
    execute_cli([cli, "run", "--open", saved, "--output", next_file], recipe("apply", [again]))
    final = native_query(cli, next_file, [*look, labels])
    assert final[2]["items"] == [None, None]
    assert final[4]["items"][0] == width
    assert final[1]["topology"]["volume_m3"] == pytest.approx(3.8682375)


@pytest.mark.parametrize("shared", [False, True])
def test_inclined_opening_on_mirrored_component_respects_the_chosen_scope(tmp_path, shared):
    from tests.test_formo_model_component_topology import PRIVATE, definition

    cli, _ = binaries()
    seed, direct, wasm = [tmp_path / (name + ".fm") for name in ("assembly", "one", "two")]
    mirror = {"ref": "reverse"}
    pick = [7100, 400, -450]
    batch = [*pierced(cli), {"op": "make_component", "target": SHEET},
             {"op": "instance", "as": "reverse", "origin": [6000, 0, 0], "target": SHEET},
             {"op": "mirror", "target": mirror, "axis": "z"}, read(SHEET, mirror), edges(mirror, pick)]
    graph, hits = execute_cli([cli, "run", "--output", seed], recipe("apply", batch))["results"][-2:]
    a, b = [row["handle"] for row in graph["instances"]]
    assert hits["targets"] == [b] and a["owner"] == b["owner"]
    left, right = [{"id": h["path"][0]} for h in (a, b)]
    scope = definition(2) if shared else PRIVATE
    distance = 170 * math.sqrt(1.25)
    command = dict(resize(right, b, hits["items"][0]["edge"], distance), scope=scope)
    execute_cli([cli, "run", "--open", seed, "--output", direct], recipe("apply", [command]))
    flags = [cli, "run", "--command", RESIZE, "--plugin", guest(), "--open", seed, "--output", wasm]
    args = dict(handle=b, point_mm=pick, distance_mm=distance, scope=scope)
    executed = execute_cli(flags, dict(action="apply", arguments=args))
    assert len(executed["events"]) == 1
    query = [read(left, right), measure(left), measure(right)]
    after = native_query(cli, wasm, query)
    assert after == native_query(cli, direct, query)
    assert len(after[0]["definitions"]) == (1 if shared else 2)
    for i, item in enumerate(after[1:]):
        v = (20 - 1.43*1.87/2 - 2.93)*.25 if shared or i == 1 else 3.99125
        assert item["topology"]["volume_m3"] == pytest.approx(v)
        assert item["topology"]["watertight"] and item["topology"]["consistent_winding"]


def test_linear_and_indexed_edge_queries_flag_a_second_edge_even_if_farther(document):
    # A different feature order in the BVH and in a short query must
    # preserve the same nearest hit and the same edit ambiguity.
    lines = [[[0, 0, 0], [2000, 0, 0]], [[0, -1000, 0], [2000, 1000, 0]]]
    lines.extend([[[-500, 2000+i, 0], [1500, 2000+i, 0]] for i in range(110)])
    source = {"op": "build_mesh", "as": "panel", "mesh": {
        "points": [point for line in lines for point in line],
        "edges": [[2*i, 2*i+1] for i in range(len(lines))]}}
    probes = [[1000.04, 0, 0], [1000.2, 0, 0], [1000, 0, 0]]
    basic = edges(SHEET, *probes)
    indexed = edges(SHEET, *(probes*16))
    for handles in [False, True]:
        first, many = results(document, [source, dict(basic, with_handles=handles),
                                         dict(indexed, with_handles=handles)], "preview")[-2:]
        assert many["items"] == first["items"]*16
        assert [x.get("multiple_edges", False) for x in first["items"]] == [True, False, True]
        assert first["items"][0]["edge"] == 0 and first["items"][0]["distance_m"] < 1e-10
