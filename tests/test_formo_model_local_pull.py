# SPDX-License-Identifier: GPL-3.0-or-later
"""Two independent local pulls through real queries, FM, WASM, CLI and MCP."""
import math

import pytest

from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_attributes import read
from tests.test_formo_model_edit_topology import edit, matches, resolve, results
from tests.test_formo_model_files import example, native_query
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import guest


PULL = "formo.solid.pull"
FIRST = [1250, 1250]
SECOND = [4200, 2850]
STROKE = [[3750, 2500, 1250], [4650, 2500, 1250], [4200, 3500, 1750]]


def profile_setup():
    sheet, concave = example("raised-profile")[:2]
    sheet["attributes"] = {"faces": [
        {"face": 0, "material": "Clay", "back_material": "Ink", "layer": "Dividers"}]}
    panel = {"ref": "panel"}
    second = edit(panel, {"kind": "inset_loop", "face": 0, "points": STROKE})
    return [*example("join-wires")[:3], sheet, concave, second]


def ray(xy):
    return {"origin": [*xy, 5000], "direction": [0, 0, -1], "max_distance": 6000}


def sight(target, *probes):
    return {"op": "cast_rays", "targets": [target], "rays": [ray(pos) for pos in probes],
            "with_handles": True}


def measure(target):
    return {"op": "inspect", "target": target}


def pulling(target, picked, face, delta):
    return edit(target, {"kind": "pull_face", "face": face, "distance": delta}, picked)


def test_disjoint_lifts_on_sloped_sheet_preserve_area_and_limits_in_one_transaction(document, tmp_path):
    cli, _ = binaries()
    panel = {"ref": "panel"}
    setup = profile_setup()
    staged = results(document, [*setup, sight(panel, FIRST, SECOND)], "preview")[-1]
    a, b = [v["face"] for v in staged["items"]]
    assert len({a, b}) == 2
    steps = [*setup, pulling(panel, None, a, 300), pulling(panel, None, b, -150),
             read(panel), measure(panel), sight(panel, FIRST, SECOND, [2500, 3000])]
    # The cap used to be uneditable after the first stroke. A further
    # 25 mm now moves its own six corners and a return past the seam must
    # still roll back the whole batch, including both independent lifts.
    extend = [*steps, pulling(panel, None, a, 25), read(panel), sight(panel, FIRST)]
    dry = results(document, extend, "preview")
    assert dry[-2]["definitions"][0]["faces"] == dry[-6]["definitions"][0]["faces"]
    assert dry[-2]["attributes"] == dry[-6]["attributes"]
    _, y, z = dry[-1]["items"][0]["point"]
    assert (z - y * .5) / math.sqrt(1.25) == pytest.approx(.325, abs=.00005)
    for action in ("preview", "apply"):
        denied = apply(document, [*extend, pulling(panel, None, a, -350)], action=action)
        assert denied["error"]["code"] == "pull_depth" and not denied["events"], denied
        assert not document.history.undo_stack and not document.scene.groups
    result = results(document, steps)
    graph = result[-3]
    shape = graph["definitions"][0]
    assert [len(shape[k]) for k in ("points", "edges", "faces")] == [22, 31, 12]
    assert result[-2]["topology"]["area_m2"] == pytest.approx(
        20 * math.sqrt(1.25) + .3 * (6 + 5 * math.sqrt(1.25))
        + .15 * (.9 + 2 * math.sqrt(.45 ** 2 + 1.25)))
    for v, height in zip(result[-1]["items"], (.30, -.15, 0.), strict=True):
        _, y, z = v["point"]
        assert (z - y * .5) / math.sqrt(1.25) == pytest.approx(height, abs=.00005)
    assert document.history.undo() and not document.scene.groups and document.history.redo()
    saved = tmp_path / "两块独立分区.fm"
    cli_out = execute_cli([cli, "run", "--output", saved], recipe("apply", steps))
    assert len(cli_out["events"]) == 1
    uid, = cli_out["events"][0]["changes"]["created"]
    data, = native_query(cli, saved, [read({"id": uid})])
    for k in ("definitions", "attributes"):
        assert data[k] == graph[k]
    assert len(data["attributes"][0]["faces"]) == 12


def test_guest_pulls_picked_panels_across_reopen_and_rejects_seams_and_stale_ids(tmp_path):
    cli, _ = binaries()
    seed, first, saved, direct = [tmp_path / (s + ".fm") for s in ("prepared", "raised", "both", "cli")]
    setup = execute_cli([cli, "run", "--output", seed], recipe("apply", profile_setup()))
    uid, = setup["events"][0]["changes"]["created"]
    target = {"id": uid}
    before, = native_query(cli, seed, [sight(target, FIRST, SECOND)])
    handle, = before["targets"]
    a, b = [v["face"] for v in before["items"]]
    original = resolve(target, handle, ("face", a), ("face", b))
    inspect = [read(target), original, sight(target, FIRST, SECOND)]
    lift = pulling(target, handle, a, 300)
    preview = execute_cli([cli, "run", "--open", seed],
                          recipe("preview", [lift, sight(target, SECOND)]))
    hit = preview["results"][-1]
    observed, = hit["targets"]
    assert observed != handle and hit["items"][0]["face"] == b
    steps = [lift, pulling(target, observed, b, -150)]
    execute_cli([cli, "run", "--open", seed, "--output", direct], recipe("apply", steps))
    expected = native_query(cli, direct, inspect)
    assert matches(expected[1]) == [("unique", [a]), ("unique", [b])]
    args = {"handle": handle, "ray_mm": ray(FIRST), "distance_mm": 300}
    flags = ["--plugin", guest()]
    with connect(*flags, "--open", seed) as call:
        measured = call(PULL, dict(action="query", arguments=args))
        assert measured["ok"] and measured["plugin"]["data"]["face"] == a, measured
        assert call(PULL, dict(action="apply", arguments=args))["error"]["code"] == "permission"
    with connect(*flags, "--open", seed, "--output", first, "--allow-save", "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        for p, reason in [([500, 1250], "ambiguous"), ([0, 1350], "ambiguous"), ([-750, 1250], "miss")]:
            fail = call(PULL, dict(action="apply", arguments=dict(args, ray_mm=ray(p)), base=base))
            assert fail["error"]["code"] == reason and not fail["events"], fail
        old = call(body=recipe("query", inspect))["results"]
        assert call(PULL, dict(action="preview", arguments=args))["ok"]
        assert old == call(body=recipe("query", inspect))["results"]
        made = call(PULL, dict(action="apply", arguments=args, base=base))
        assert made["ok"] and len(made["events"]) == 1, made
        late = dict(args, ray_mm=ray(SECOND))
        stale = call(PULL, dict(action="apply", arguments=late, base=made["revision"]))
        assert stale["error"]["code"] == "conflict" and not stale["events"]
        assert call("save_document", {"base": made["revision"]})["saved"]
    with connect(*flags, "--open", first, "--output", saved, "--allow-save", "--allow-modeling") as call:
        then = call(body=recipe("query", inspect))
        rebound, = then["results"][2]["targets"]
        second = dict(args, ray_mm=ray(SECOND), handle=rebound, distance_mm=-150)
        made = call(PULL, dict(action="apply", arguments=second, base=then["revision"]))
        assert made["ok"] and len(made["events"]) == 1, made
        assert made["plugin"]["data"]["face"] == b
        assert call(body=recipe("query", inspect))["results"] == expected
        undone = call(body=recipe("undo", base=made["revision"]))
        assert call(body=recipe("query", inspect))["results"] == then["results"]
        redone = call(body=recipe("redo", base=undone["revision"]))
        assert call("save_document", {"base": redone["revision"]})["saved"]
    assert native_query(cli, saved, inspect) == expected


@pytest.mark.parametrize("both", [False, True])
def test_mirrored_component_pull_resolves_signed_normal_and_preserves_fixed_anchors(tmp_path, both):
    from tests.test_formo_model_component_topology import PRIVATE, definition

    cli, _ = binaries()
    original, seed, direct, wasm = [tmp_path / (name + ".fm") for name in ("root", "pinned", "raw", "guest")]
    first, other = {"ref": "panel"}, {"ref": "mirror"}
    inputs = [*profile_setup(), {"op": "make_component", "target": first},
              {"op": "instance", "as": "mirror", "origin": [6000, 0, 0], "target": first},
              {"op": "mirror", "target": other, "axis": "z"}, read(first, other)]
    graph = execute_cli([cli, "run", "--output", original], recipe("apply", inputs))["results"][-1]
    a, b = [r["handle"] for r in graph["instances"]]
    assert a["owner"] == b["owner"]
    targets = [{"id": h["path"][0]} for h in (a, b)]
    points = graph["definitions"][0]["points"]
    seam = [points.index(v) for v in ([.5, .5, .25], [3.5, .5, .25])]
    labels = [{"op": "add_dimension", "target": target, "offset": [0, 0, 80],
               "binding": {"kind": "vertices", "vertices": seam, "expected": h}}
              for target, h in zip(targets, (a, b), strict=True)]
    execute_cli([cli, "run", "--open", original, "--output", seed], recipe("apply", labels))
    ray_up = {"origin": [6000 + FIRST[0], FIRST[1], -5000], "direction": [0, 0, 1]}
    eye = dict(sight(targets[1], FIRST), rays=[ray_up])
    query = [read(*targets), {"op": "list_dimensions", "limit": 4}, eye]
    before = native_query(cli, seed, query)
    hit, = before[-1]["items"]
    assert hit["normal"][2] < 0
    scope = definition(2) if both else PRIVATE
    command = dict(pulling(targets[1], b, hit["face"], 425), scope=scope)
    execute_cli([cli, "run", "--open", seed, "--output", direct], recipe("apply", [command]))
    expected = native_query(cli, direct, query)
    assert len(expected[0]["definitions"]) == (1 if both else 2)
    assert expected[2]["items"][0]["distance_m"] < hit["distance_m"]
    for i, item in enumerate(expected[0]["instances"]):
        index = item["definition"]
        changed = i or both
        assert len(expected[0]["definitions"][index]["faces"]) == (9 if changed else 3)
        assert expected[0]["attributes"][index]["faces"][:3] == graph["attributes"][0]["faces"]
    for original_label, edited_label in zip(before[1]["items"], expected[1]["items"], strict=True):
        for key in ("paths", "anchors_m", "length_m"):
            assert original_label[key] == edited_label[key]
    args = {"handle": b, "scope": scope, "ray_mm": ray_up, "distance_mm": 425}
    op = [cli, "run", "--open", seed, "--output", wasm, "--plugin", guest(), "--command", PULL]
    reply = execute_cli(op, dict(action="apply", arguments=args))
    assert len(reply["events"]) == 1
    assert reply["plugin"]["data"]["normal"] == hit["normal"]
    assert native_query(cli, wasm, query) == expected


def test_hidden_foreground_is_a_geometric_hit_but_not_an_editable_target(tmp_path):
    cli, _ = binaries()
    seed = tmp_path / "hidden-front.fm"
    two = {"op": "build_mesh", "as": "stack", "mesh": {
        "points": [[x, y, z] for z in (0, 1000) for x, y in [(0, 0), (2000, 0), (2000, 2000), (0, 2000)]],
        "faces": [[[0, 1, 2, 3]], [[4, 5, 6, 7]]]},
        "attributes": {"faces": [{"face": 1, "hidden": True}]}}
    result = execute_cli([cli, "run", "--output", seed],
                         recipe("apply", [two, read({"ref": "stack"})]))
    expected = result["results"][-1]
    handle = expected["instances"][0]["handle"]
    target = {"id": handle["path"][0]}
    args = {"handle": handle, "ray_mm": ray([1000, 1000]), "distance_mm": 100}
    with connect("--open", seed, "--plugin", guest(), "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        located = call(PULL, dict(action="query", arguments=args))
        assert located["plugin"]["data"]["face"] == 1
        short = dict(args, ray_mm=dict(args["ray_mm"], max_distance=3999))
        assert call(PULL, dict(action="query", arguments=short))["error"]["code"] == "miss"
        for action in ("preview", "apply"):
            fail = call(PULL, dict(action=action, arguments=args, base=base))
            assert fail["error"]["code"] == "hidden" and not fail["events"], fail
        now = call(body=recipe("query", [read(target)]))
        assert now["revision"] == base and now["results"] == [expected]


@pytest.mark.parametrize("completed", [False, True])
def test_pending_or_cut_window_remains_editable_next_to_a_different_partition(document, tmp_path, completed):
    cli, _ = binaries()
    target = {"ref": "block"}
    free = example("free-window")
    base = free[:4 if completed else 3]
    side_pick = {"op": "cast_rays", "targets": [target], "rays": [
        {"origin": [5000, 100, 1300], "direction": [-1, 0, 0]}]}
    face = results(document, [*base, side_pick], "preview")[-1]["items"][0]["face"]
    outline = edit(target, {"kind": "inset_loop", "face": face,
                            "points": [[4000, 50, 1000], [4000, 150, 1000], [4000, 100, 1600]]})
    setup = [*base, outline]
    side = results(document, [*setup, side_pick], "preview")[-1]["items"][0]["face"]
    assert side != face
    if not completed:
        for action in ("preview", "apply"):
            fail = apply(document, [*setup, pulling(target, None, side, -1700)], action=action)
            assert fail["error"]["code"] == "opening_controls" and not fail["events"], fail
            assert not document.history.undo_stack and not document.scene.groups

    # This is a shallow triangular recess on the side, away from the window.
    # The pre-existing window remains editable after a full FM round trip.
    steps = [*setup, pulling(target, None, side, -350), side_pick]
    current = results(document, steps)
    assert current[-1]["items"][0]["point"][0] == pytest.approx(3.65)
    saved, resized = tmp_path / "mixed.fm", tmp_path / "changed.fm"
    out = execute_cli([cli, "run", "--output", saved], recipe("apply", steps))
    uid, = out["events"][0]["changes"]["created"]
    obj = {"id": uid}
    info, = native_query(cli, saved, [read(obj)])
    handle = info["instances"][0]["handle"]
    if completed:
        previous = free[4]["edit"]
    else:
        previous = free[3]["edit"]
    lateral = dict(side_pick, targets=[obj])
    verify = dict(free[-1], targets=[obj])
    acted = execute_cli([cli, "run", "--open", saved, "--output", resized],
                        recipe("apply", [edit(obj, previous, handle), lateral]))
    assert acted["results"][-1]["items"][0]["point"][0] == pytest.approx(3.65)
    kept, cut = native_query(cli, resized, [lateral, verify])
    assert kept == acted["results"][-1]
    if completed:
        assert cut["items"][0] is None
    else:
        assert cut["items"][0] is not None and cut["items"][-1]["point"][0] == pytest.approx(2.6)

@pytest.mark.parametrize("keep", [False, True])
def test_distinct_sibling_paints_and_back_only_panel_survive_negative_pull(document, tmp_path, keep):
    from tests.test_formo_model_attributes import assign

    cli, _ = binaries()
    setup = profile_setup()
    target = {"ref": "panel"}
    hit = results(document, [*setup, sight(target, FIRST, SECOND)], "preview")[-1]
    first, second = [item["face"] for item in hit["items"]]
    paint = [{"face": first, "material": "Ink", "back_material": "Clay"},
             {"face": second, "layer": "Dividers", "back_material": "Ink"}]
    set_paint = edit(target, assign(faces=paint))
    push = {"kind": "pull_face", "face": second, "distance": -250, "keep_base": keep}
    steps = [*setup, set_paint, edit(target, push), read(target)]
    hidden = edit(target, assign(faces=[paint[0], dict(paint[1], hidden=True)]))
    rejected = apply(document, [*setup, hidden, edit(target, push)])
    assert rejected["error"]["code"] == "hidden" and not rejected["events"]
    assert not document.scene.groups and not document.history.undo_stack
    after = results(document, steps)[-1]
    colors = after["attributes"][0]["faces"]
    assert colors[0] == {"face": 0, "layer": "Dividers", "material": "Clay", "back_material": "Ink"}
    assert colors[1:3] == paint
    if keep:
        assert colors[3:] == [dict(paint[1], face=3)]
    else:
        assert len(colors) == 3
    assert document.history.undo() and not document.scene.groups and document.history.redo()
    dest = tmp_path / "two-colors.fm"
    reply = execute_cli([cli, "run", "--output", dest], recipe("apply", steps))
    uid, = reply["events"][0]["changes"]["created"]
    persisted, = native_query(cli, dest, [read({"id": uid})])
    assert persisted["attributes"] == after["attributes"]
    assert persisted["definitions"] == after["definitions"]
