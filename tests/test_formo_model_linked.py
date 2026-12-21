# SPDX-License-Identifier: GPL-3.0-or-later
"""One linked edit path for the native host, the Rust guest and persisted topology."""
import pytest

from tests.test_formo_model_api import apply, binaries, document, recipe  # noqa: F401
from tests.test_formo_model_attribute_plugin import ATTRS, SETUP
from tests.test_formo_model_attributes import read
from tests.test_formo_model_component_topology import PRIVATE, change, definition
from tests.test_formo_model_connected import DIMENSIONS, EAST, SOUTH, point_index, rays
from tests.test_formo_model_corner import RELIEF, built, facade, front
from tests.test_formo_model_edit_topology import edit, matches, resolve, results
from tests.test_formo_model_files import example, native_query
from tests.test_formo_model_local_pull import pulling, sight
from tests.test_formo_model_panel_pull import painted
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import guest


def moving(kind, index, delta):
    return dict(kind="move_element", element=dict(kind=kind, index=index), delta=delta)


def verify_changed(before, after, ids, mm):
    assert before.keys() == after.keys()
    for key in before.keys() - {"points"}:
        assert before[key] == after[key]
    changed = []
    for i, (p, q) in enumerate(zip(before["points"], after["points"], strict=True)):
        if p != q:
            changed.append(i)
            assert q == pytest.approx([v + d/1000 for v, d in zip(p, mm)], abs=0.0000006)
    assert changed == sorted(ids)


def via_guest(cli, folder, k, source, watch, h, command, *, scope=None):
    target = {"id": h["path"][-1]}
    tool = "formo.solid." + command["kind"]
    args = dict(handle=h)
    if command["kind"] == "move_element":
        args.update(element=command["element"], delta_mm=command["delta"])
    else:
        args.update(eye_mm=command["eye"])
    op = edit(target, command, h)
    if scope:
        args["scope"] = op["scope"] = scope
    direct, reply = built(cli, folder, f"内核{k}", [op], source)
    expected = native_query(cli, direct, watch)
    saved = folder / f"重开{k}.fm"
    flags = ["--plugin", guest(), "--open", source]
    with connect(*flags) as call:
        denied = call(tool, dict(action="apply", arguments=args))
        assert denied["error"]["code"] == "permission" and not denied["events"]
    with connect(*flags, "--allow-modeling", "--allow-save", "--output", saved) as call:
        before = call(body=recipe("query", watch))
        base = before["revision"]
        if command["kind"] == "move_element":
            refused = call(tool, dict(action="apply", arguments=dict(args, delta_mm=[0, 0, 0]), base=base))
            assert refused["error"]["code"] == "distance" and not refused["events"]
        abort = call(body=recipe("apply", [op, op], base))
        assert abort["error"]["code"] == "conflict" and not abort["events"]
        preview = call(tool, dict(action="preview", arguments=args))
        assert preview["results"] == reply["results"] and not preview["events"]
        assert call(body=recipe("query", watch)) == before
        made = call(tool, dict(action="apply", arguments=args, base=base))
        assert made["results"] == reply["results"] and len(made["events"]) == 1
        stale = call(tool, dict(action="apply", arguments=args, base=made["revision"]))
        assert stale["error"]["code"] == "conflict" and not stale["events"]
        assert call(body=recipe("query", watch))["results"] == expected
        undo = call(body=recipe("undo", base=made["revision"]))
        assert len(undo["events"]) == 1
        assert call(body=recipe("query", watch))["results"] == before["results"]
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert len(redo["events"]) == 1
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert saved.read_bytes() == direct.read_bytes()
    assert native_query(cli, saved, watch) == expected
    return saved, expected


def test_reopen_the_facade_between_each_pick_then_keep_pulling(tmp_path):
    cli, _ = binaries()
    source, created = facade(cli, tmp_path)
    t = {"id": created["events"][0]["changes"]["created"][0]}
    view = [read(t), rays(t, *map(front, RELIEF), SOUTH, EAST, ([7400, 1600, 500], [0, 0, -1]))]
    for i, depth in enumerate([450, 250, 200]):
        table, hits = native_query(cli, source, view)
        cmd = pulling(t, table["instances"][0]["handle"], hits["items"][i]["face"], depth)
        source, _ = built(cli, tmp_path, f"凸起{i}", [cmd], source)
    table, hits = native_query(cli, source, view)
    mesh, = table["definitions"]
    vertex = point_index(mesh, [4000, 0, 2250])
    ends = [point_index(mesh, [7000, 0, z]) for z in [2250, 3000]]
    edge, = [i for i, e in enumerate(mesh["edges"]) if sorted(e) == sorted(ends)]
    face = hits["items"][0]["face"]
    cap, = mesh["faces"][face]
    h = table["instances"][0]["handle"]
    tracked = [("vertex", vertex), ("edge", edge), ("face", face)]
    watch = [*view, resolve(t, h, *tracked), dict(op="inspect", target=t)]
    for (kind, i), delta, moved in zip(tracked, [[50, 0, 0], [100, 0, 0], [0, -50, 0]],
                                      [[vertex], ends, cap], strict=True):
        source, rows = via_guest(cli, tmp_path, kind, source, watch, h, moving(kind, i, delta))
        table, hits, refs, stats = rows
        updated, = table["definitions"]
        verify_changed(mesh, updated, moved, delta)
        assert matches(refs) == [("unique", [j]) for _, j in tracked]
        assert hits["items"][3:5] == [None, None]
        assert hits["items"][5]["point"] == pytest.approx([7.4, 1.6, 0])
        assert [k["point"][1] for k in hits["items"][:3]] == pytest.approx(
            [-.5 if kind == "face" else -.45, -.25, -.2])
        topology = stats["topology"]
        assert topology["shells"] == 1 and not topology["degenerate_faces"] and not topology["loose_edges"]
        assert topology["volume_m3"] is None
        mesh, h = updated, table["instances"][0]["handle"]
    after, _ = built(cli, tmp_path, "续推", [pulling(t, h, face, -50)], source)
    last, hits = native_query(cli, after, view)
    verify_changed(mesh, last["definitions"][0], cap, [0, 50, 0])
    assert hits["items"][0]["point"][1] == pytest.approx(-.45)


def test_slope_vertex_moves_just_one_dimension_anchor_and_preserves_both_face_colors(tmp_path):
    cli, _ = binaries()
    raw, created = built(cli, tmp_path, "斜板", [*SETUP[:4], painted(), read({"ref": "grid"})])
    table = created["results"][-1]
    mesh, = table["definitions"]
    h = table["instances"][0]["handle"]
    t = {"id": h["path"][0]}
    a, b = (point_index(mesh, [x, 1000, 500]) for x in (1250, 2500))
    bind = dict(kind="vertices", vertices=[a, b], expected=h)
    dimension = dict(op="add_dimension", target=t, binding=bind, offset=[0, -200, 0])
    source, _ = built(cli, tmp_path, "标注", [dimension], raw)
    watch = [read(t), DIMENSIONS, resolve(t, h, ("vertex", a), ("vertex", b), ("edge", 0), ("face", 4))]
    _, (after, labels, refs) = via_guest(cli, tmp_path, "改角", source, watch, h,
                                         moving("vertex", a, [300, 0, 0]))
    verify_changed(mesh, after["definitions"][0], [a], [300, 0, 0])
    assert after["attributes"] == table["attributes"]
    assert matches(refs) == [("unique", [v]) for v in [a, b, 0, 4]]
    label, = labels["items"]
    assert label["length_m"] == pytest.approx(.95)
    assert label["anchors_m"][0] == pytest.approx([1.55, 1, .5])
    assert label["anchors_m"][1] == [2.5, 1, .5]


@pytest.mark.parametrize("whole", [False, True])
def test_mirrored_occurrence_layer_and_shared_scope(document, tmp_path, whole):
    from formats import igz

    cli, _ = binaries()
    grid = painted()
    setup = [*SETUP[:4], dict(SETUP[4], mesh=grid["mesh"], attributes=grid["attributes"]), *SETUP[5:8]]
    results(document, setup)
    a, b = document.scene.groups
    targets = [{"id": x.uid} for x in (a, b)]
    watch = [read(*targets)]
    old, = results(document, watch, "query")
    h = old["instances"][1]["handle"]
    scope = definition(2) if whole else PRIVATE
    op = moving("edge", 0, [0, 100, 50])
    command = change(targets[1], op, h, scope)
    for layer in ("面板", "轮廓"):
        for state in (dict(visible=False), dict(locked=True)):
            bad = apply(document, [dict(op="set_layer_state", name=layer, **state), command])
            assert bad["error"]["code"] == "layer" and not bad["events"]
            assert results(document, watch, "query") == [old]
    source = tmp_path / "镜像实例.fm"
    igz.save_scene(document.scene, source)
    preview = results(document, [command, *watch], "preview")
    assert results(document, [command, *watch]) == preview
    updated = preview[-1]
    assert (a.mesh is b.mesh) == whole
    idx = updated["instances"][1]["definition"]
    mesh = old["definitions"][0]
    verify_changed(mesh, updated["definitions"][idx], mesh["edges"][0], op["delta"])
    assert updated["attributes"][idx] == old["attributes"][0]
    if not whole:
        assert updated["definitions"][0] == mesh
    assert document.history.undo() and a.mesh is b.mesh
    assert results(document, watch, "query") == [old]
    assert document.history.redo()
    assert results(document, watch, "query") == [updated]
    _, actual = via_guest(cli, tmp_path, "镜像", source, watch, h, op, scope=scope)
    assert actual == [updated]

def test_turn_the_saved_moved_wires_into_a_face_and_then_a_perforated_solid(tmp_path):
    cli, _ = binaries()
    wire, = example("inclined-wire")
    wire["attributes"] = {"edges": [dict(ATTRS["edges"][0], edge=i) for i in (0, 5)]}
    source, made = built(cli, tmp_path, "斜线框", [*SETUP[:4], wire, read({"ref": "wire"})])
    table = made["results"][-1]
    h = table["instances"][0]["handle"]
    t = {"id": h["path"][0]}
    mesh = table["definitions"][0]
    a = point_index(mesh, [0, 0, 0])
    b = point_index(mesh, [3000, 0, 0])
    c = point_index(mesh, [3000, 2000, 1000])
    e, = [i for i, ends in enumerate(mesh["edges"]) if set(ends) == {b, c}]
    binding = dict(kind="vertices", vertices=[a, b], expected=h)
    source, _ = built(cli, tmp_path, "有标注", [
        dict(op="add_dimension", target=t, binding=binding, offset=[0, -300, 0])], source)
    watch = [read(t), DIMENSIONS, resolve(t, h, ("vertex", b), ("edge", e), ("edge", 0)),
             sight(t, [500, 1000], [1500, 1000])]
    for stage, op in enumerate([moving("edge", e, [250, 0, 0]),
                                dict(kind="fill_loops", eye=[500, 1000, -4000])]):
        source, (after, dims, refs, hits) = via_guest(cli, tmp_path, stage, source, watch, h, op)
        assert dims["items"][0]["length_m"] == pytest.approx(3.25)
        assert matches(refs) == [("unique", [k]) for k in (b, e, 0)]
        assert after["attributes"] == table["attributes"]
        updated, = after["definitions"]
        if not stage:
            verify_changed(mesh, updated, [b, c], [250, 0, 0])
            assert hits["items"] == [None, None]
        else:
            assert updated["points"] == mesh["points"] and updated["edges"] == mesh["edges"]
            assert len(updated["faces"]) == 1 and len(updated["faces"][0]) == 2
            assert hits["items"][0]["normal"][2] > .89 and hits["items"][1] is None
        mesh = updated
        h = after["instances"][0]["handle"]
    pulled, _ = built(cli, tmp_path, "孔板", [pulling(t, h, 0, 223.6068)], source)
    topo, labels, casts = native_query(cli, pulled, [dict(op="inspect", target=t), DIMENSIONS, watch[-1]])
    assert topo["topology"]["watertight"] and topo["topology"]["consistent_winding"]
    assert topo["topology"]["volume_m3"] == pytest.approx(1.375)
    assert casts["items"][1] is None and labels["items"][0]["length_m"] == pytest.approx(3.25)
