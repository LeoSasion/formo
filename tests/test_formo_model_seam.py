# SPDX-License-Identifier: GPL-3.0-or-later
"""Reposition a shared boundary using the same public command and the Rust plugin."""
import pytest

from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_attribute_plugin import SETUP
from tests.test_formo_model_attributes import read
from tests.test_formo_model_component_topology import PRIVATE, change, definition
from tests.test_formo_model_edit_topology import edit, matches, resolve, results
from tests.test_formo_model_files import native_query
from tests.test_formo_model_local_pull import sight
from tests.test_formo_model_panel_pull import painted
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import guest


MOVE = "formo.solid.move_partition"


def slide(edge, distance):
    return dict(kind="move_partition_edge", edge=edge, distance=distance)


def check_move(before, after, axis, at, dx):
    assert after["faces"] == before["faces"] and after["edges"] == before["edges"]
    changed = 0
    for p, q in zip(before["points"], after["points"], strict=True):
        if p[axis] == at:
            changed += 1
            assert q == pytest.approx([a + d for a, d in zip(p, dx)], abs=0.0000004)
        else:
            assert p == q
    assert changed == 4


def test_mcp_slide_moves_through_two_junctions_and_preserves_the_dimension_after_reopen(tmp_path):
    cli, _ = binaries()
    raw, start = (tmp_path / f"{name}.fm" for name in ["原始网格", "宽度"])
    made = execute_cli([cli, "run", "--output", raw],
                       recipe("apply", [*SETUP[:4], painted(), read({"ref": "grid"})]))
    board = made["results"][-1]
    mesh, = board["definitions"]
    handle = board["instances"][0]["handle"]
    target = {"id": handle["path"][0]}
    left, cross = (mesh["points"].index(x) for x in [[1.25, 1, .5], [2.5, 1, .5]])
    bind = dict(kind="vertices", vertices=[left, cross], expected=handle)
    dimension = dict(op="add_dimension", target=target, binding=bind, offset=[0, -200, 0])
    execute_cli([cli, "run", "--open", raw, "--output", start], recipe("apply", [dimension]))
    refs = resolve(target, handle, ("vertex", left), ("vertex", cross), ("edge", 0), ("edge", 1),
                   ("face", 4), ("face", 8))
    watch = [read(target), refs, dict(op="list_dimensions", limit=3),
             sight(target, [2700, 1500], [2700, 2800], [2700, 1100])]
    flags = ["--plugin", guest()]
    params = dict(handle=handle, point_mm=[2500, 1500, 750], distance_mm=350)
    with connect("--open", start, *flags) as call:
        fail = call(MOVE, dict(action="apply", arguments=params))
        assert fail["error"]["code"] == "permission" and not fail["events"]
    prior = native_query(cli, start, watch)
    assert prior[2]["items"][0]["length_m"] == 1.25
    for k, (at, delta, dv, index) in enumerate([
            ([2500, 1500, 750], 350, [.35, 0, 0], 1),
            ([2000, 1000, 500], 223.6068, [0, .2, .1], 0)]):
        dest, direct = [tmp_path / f"{name}-{k}.fm" for name in ["沿线", "命令"]]
        h = prior[0]["instances"][0]["handle"]
        params = dict(handle=h, point_mm=at, distance_mm=delta)
        command = edit(target, slide(index, delta), h)
        expected = execute_cli([cli, "run", "--open", start, "--output", direct],
                               recipe("apply", [command]))
        with connect("--open", start, *flags, "--allow-modeling", "--allow-save", "--output", dest) as call:
            begin = call(body=recipe("query", watch))
            assert begin["results"] == prior
            base = begin["revision"]
            for bad in [dict(params, distance_mm=6000), dict(params, point_mm=[1250, 1000, 500])]:
                denied = call(MOVE, dict(action="apply", arguments=bad, base=base))
                assert not denied["ok"] and not denied["events"]
            preview = call(MOVE, dict(action="preview", arguments=params))
            assert preview["ok"] and not preview["events"], preview
            assert preview["results"] == expected["results"]
            assert preview["plugin"]["data"]["hit"]["edge"] == index
            abort = call(body=recipe("apply", [command, command], base))
            assert abort["error"]["code"] == "conflict" and not abort["events"]
            assert call(body=recipe("query", watch)) == begin
            made = call(MOVE, dict(action="apply", arguments=params, base=base))
            assert made["results"] == expected["results"] and len(made["events"]) == 1
            for version in (base, made["revision"]):
                refused = call(MOVE, dict(action="apply", arguments=params, base=version))
                assert refused["error"]["code"] == "conflict" and not refused["events"]
            after = call(body=recipe("query", watch))["results"]
            check_move(prior[0]["definitions"][0], after[0]["definitions"][0], k, [2.5, 1][k], dv)
            assert after[0]["attributes"] == board["attributes"]
            assert matches(after[1]) == [("unique", [v]) for v in [left, cross, 0, 1, 4, 8]]
            label, = after[2]["items"]
            assert label["length_m"] == pytest.approx(1.6, abs=1e-6)
            assert label["anchors_m"][1] == pytest.approx([2.85, 1 + .2*k, .5 + .1*k], abs=1e-6)
            assert [h["face"] for h in after[3]["items"]] == [4, 7, 4 if not k else 1]
            undo = call(body=recipe("undo", base=made["revision"]))
            assert call(body=recipe("query", watch))["results"] == prior
            redo = call(body=recipe("redo", base=undo["revision"]))
            assert call("save_document", {"base": redo["revision"]})["saved"]
        assert dest.read_bytes() == direct.read_bytes()
        assert native_query(cli, dest, watch) == after
        prior, start = after, dest


@pytest.mark.parametrize("whole", [False, True])
def test_mirrored_grid_slide_preserves_scope_history_and_locks(tmp_path, document, whole):
    from formats import igz

    cli, _ = binaries()
    grid = painted()
    setup = [*SETUP[:4], dict(SETUP[4], mesh=grid["mesh"], attributes=grid["attributes"]),
             *SETUP[5:8]]
    results(document, setup)
    a, b = document.scene.groups
    targets = [{"id": x.uid} for x in (a, b)]
    watch = [read(*targets)]
    old, = results(document, watch, "query")
    h = old["instances"][1]["handle"]
    scope = definition(2) if whole else PRIVATE
    command = change(targets[1], slide(1, 350), h, scope)
    for layer in ["面板", "轮廓"]:
        for value in [dict(visible=False), dict(locked=True)]:
            bad = apply(document, [dict(op="set_layer_state", name=layer, **value), command])
            assert bad["error"]["code"] == "layer" and not bad["events"]
            assert results(document, watch, "query") == [old]
    source, dest = [tmp_path / f"{name}.fm" for name in ["源文件", "实例"]]
    igz.save_scene(document.scene, source)
    ops = [command, *watch]
    preview = results(document, ops, "preview")
    assert results(document, ops) == preview
    updated = preview[-1]
    assert (a.mesh is b.mesh) == whole
    new = updated["instances"][1]["definition"]
    check_move(old["definitions"][0], updated["definitions"][new], 0, 2.5, [.35, 0, 0])
    if not whole:
        assert updated["definitions"][0] == old["definitions"][0]
    assert document.history.undo() and a.mesh is b.mesh
    assert results(document, watch, "query") == [old]
    assert document.history.redo()
    assert results(document, watch, "query") == [updated]
    args = dict(handle=h, scope=scope, point_mm=[2500, 1500, 750], distance_mm=350)
    direct = execute_cli([cli, "run", "--open", source, "--plugin", guest(), "--command", MOVE,
                          "--output", dest], dict(action="apply", arguments=args))
    assert direct["results"] == preview[:1] and len(direct["events"]) == 1
    assert native_query(cli, dest, watch) == [updated]
