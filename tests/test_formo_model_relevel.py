# SPDX-License-Identifier: GPL-3.0-or-later
"""Meeting a level, passing it and separating again use the original topology transaction."""

import pytest

from tests.test_formo_model_api import apply, binaries, document, recipe  # noqa: F401
from tests.test_formo_model_attribute_plugin import ATTRS, SETUP
from tests.test_formo_model_attributes import assign, read
from tests.test_formo_model_connected import DIMENSIONS, point_index
from tests.test_formo_model_corner import built
from tests.test_formo_model_edit_topology import edit, matches, resolve, results
from tests.test_formo_model_files import native_query
from tests.test_formo_model_local_pull import PULL, pulling, ray, sight
from tests.test_formo_model_terrace import common_walls, compare_routes
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import guest


REF = {"ref": "pair"}
PROBES = ([500, 500], [1500, 500])


def pair():
    seed = {"op": "build_mesh", "as": "pair", "mesh": {
        "points": [[0, 0, 0], [1000, 0, 0], [2000, 0, 0],
                   [0, 1000, 0], [1000, 1000, 0], [2000, 1000, 0]],
        "faces": [[[0, 1, 4, 3]], [[1, 2, 5, 4]]]}}
    return [*SETUP[:4], seed, pulling(REF, None, 0, 250), pulling(REF, None, 1, 450),
            read(REF), sight(REF, *PROBES)]


def walls(mesh):
    def high(wall):
        return max(mesh["points"][v][2] for v in wall[1])
    return [i for i, _ in sorted(common_walls(mesh, 1.), key=high)]


def edge(mesh, a, b):
    i, = [i for i, ends in enumerate(mesh["edges"]) if set(ends) == {a, b}]
    return i


@pytest.mark.parametrize("paint", [
    {"back_material": "深蓝"}, {"material": "砂岩"},
    {"material": "砂岩", "back_material": "深蓝"},
    {"material": "深蓝", "double_sided": True},
])
def test_cross_twice_keeps_each_physical_side_and_its_layer(tmp_path, paint):
    cli, _ = binaries()
    source, out = built(cli, tmp_path, "相邻", pair())
    table, hits = out["results"][-2:]
    h, = hits["targets"]
    t = {"id": h["path"][0]}
    _, shoulder = walls(table["definitions"][0])
    row = dict(paint, face=shoulder, layer="面板")
    source, _ = built(cli, tmp_path, "高差漆", [edit(t, assign(faces=[row]), h)], source)
    view = [read(t), sight(t, *PROBES), resolve(t, h, ("face", shoulder))]
    for k, delta in enumerate([300, -300]):
        before = native_query(cli, source, view)
        h, = before[1]["targets"]
        step = pulling(t, h, before[1]["items"][0]["face"], delta)
        source, _ = built(cli, tmp_path, f"换向{k}", [step], source)
        table, hits, refs = native_query(cli, source, view)
        assert matches(refs) == [("unique", [shoulder])]
        expected = dict(row)
        if k == 0 and not expected.get("double_sided"):
            expected.pop("material", None)
            expected.pop("back_material", None)
            if "material" in row:
                expected["back_material"] = row["material"]
            if "back_material" in row:
                expected["material"] = row["back_material"]
        assert table["attributes"][0]["faces"] == [expected]
        assert [p["point"][2] for p in hits["items"]] == pytest.approx([.55 if k == 0 else .25, .45])


@pytest.mark.parametrize("retired", [False, True])
def test_live_preview_and_commit_respect_only_the_bound_vertices(document, retired):
    from PySide6.QtGui import QVector3D as V
    from core.dimension import Dimension, VertexAnchor

    table, hits = results(document, pair())[-2:]
    mesh, = table["definitions"]
    group, = document.scene.groups
    h, = hits["targets"]
    t = {"id": group.uid}
    indices = [point_index(mesh, [1000, 0, z]) for z in (0, 250 if retired else 450)]
    a, b = [VertexAnchor(group.mesh.vertices[v], group.mesh, [group]) for v in indices]
    d = Dimension(a.position(), b.position(), V(0, -0.5, 0))
    d._scene = document.scene
    d._hold("a", a)
    d._hold("b", b)
    document.scene.dimensions.append(d)
    step = pulling(t, h, hits["items"][0]["face"], 200)
    before = document.revision
    for mode in ("validate", "preview", "apply"):
        out = apply(document, [step], action=mode)
        if retired:
            assert not out["ok"] and out["error"]["code"] == "protected_mesh", out.get("error")
        else:
            assert out["ok"], out.get("error")
        if retired or mode != "apply":
            assert not out["events"] and before == document.revision and group.mesh is a.mesh
        else:
            assert len(out["events"]) == 1 and group.mesh is not a.mesh
        for old, anchor in zip((a, b), (d.anchor_a, d.anchor_b), strict=True):
            assert anchor.alive() and anchor.mesh is group.mesh
            assert anchor.vertex.position == old.vertex.position

def binding(target, h, a, b):
    return {"op": "add_dimension", "target": target, "offset": [-200, 0, 0],
            "binding": {"kind": "vertices", "vertices": [a, b], "expected": h}}


def shared_end(mesh, mm):
    return point_index(mesh, [1000, 0, mm])


def test_flush_compaction_keeps_the_stationary_label_and_retires_only_the_step(tmp_path):
    cli, _ = binaries()
    source, made = built(cli, tmp_path, "初始", pair())
    table, hits = made["results"][-2:]
    mesh, = table["definitions"]
    h, = hits["targets"]
    t = {"id": h["path"][0]}
    low, high = walls(mesh)
    foot, old, fixed = [shared_end(mesh, mm) for mm in (0, 250, 450)]
    moving = point_index(mesh, [0, 0, 250])
    lo_edge, hi_edge = [edge(mesh, v, point_index(mesh, [1000, 1000, z]))
                        for v, z in [(old, 250), (fixed, 450)]]
    # The upper corner disappears. The unrelated last vertex of the
    # stationary cap changes ordinal. Only its actual position may survive.
    source, _ = built(cli, tmp_path, "固定端尺寸", [binding(t, h, foot, fixed)], source)
    refs = resolve(t, h, ("face", low), ("face", high), ("vertex", old), ("vertex", fixed),
                   ("vertex", moving), ("edge", edge(mesh, old, fixed)), ("edge", lo_edge),
                   ("edge", hi_edge), *[("face", hit["face"]) for hit in hits["items"]])
    query = [read(t), refs, DIMENSIONS, sight(t, *PROBES)]
    before = native_query(cli, source, query)
    request = pulling(t, h, hits["items"][0]["face"], 200)
    direct, reply = built(cli, tmp_path, "相平", [request], source)
    after = native_query(cli, direct, query)
    state, resolved, labels, caps = after
    result, = state["definitions"]
    shared, = walls(result)
    x = shared_end(result, 450)
    seam = edge(result, x, point_index(result, [1000, 1000, 450]))
    gone = ("removed", [])
    assert matches(resolved) == [
        ("unique", [shared]), gone, gone, ("unique", [x]),
        ("unique", [point_index(result, [0, 0, 450])]), gone,
        ("unique", [seam]), ("unique", [seam]),
        *(("unique", [hit["face"]]) for hit in caps["items"])]
    label, = labels["items"]
    assert label["length_m"] == pytest.approx(.45)
    assert label["anchors_m"] == before[2]["items"][0]["anchors_m"]
    args = dict(handle=h, ray_mm=ray(PROBES[0]), distance_mm=200)
    compare_routes(source, direct, tmp_path / "插件相平.fm", query, before, after, request,
                   args, reply, 199.93, permissions=True)


@pytest.mark.parametrize("blocked", ["point", "edge", "seam", "wall"])
def test_do_not_consume_a_labeled_corner_or_conflicting_finish(tmp_path, blocked):
    cli, _ = binaries()
    source, made = built(cli, tmp_path, "初始", pair())
    table, hits = made["results"][-2:]
    mesh, = table["definitions"]
    h, = hits["targets"]
    t = {"id": h["path"][0]}
    foot, old, fixed = [shared_end(mesh, mm) for mm in (0, 250, 450)]
    if blocked == "point":
        setup = binding(t, h, foot, old)
    elif blocked == "wall":
        setup = edit(t, assign(faces=[dict(ATTRS["faces"][0], face=walls(mesh)[1])]), h)
    else:
        other = fixed if blocked == "edge" else point_index(mesh, [1000, 1000, 250])
        setup = edit(t, assign(edges=[dict(ATTRS["edges"][0], edge=edge(mesh, old, other))]), h)
    source, _ = built(cli, tmp_path, "不能合并", [setup], source)
    query = [read(t), sight(t, *PROBES), DIMENSIONS]
    with connect("--open", source, "--plugin", guest(), "--allow-modeling") as call:
        before = call(body=recipe("query", query))
        h, = before["results"][1]["targets"]
        op = pulling(t, h, hits["items"][0]["face"], 200)
        code = "protected_mesh" if blocked == "point" else "attribute_conflict"
        for kind in ("validate", "preview", "apply"):
            denied = call(body=recipe(kind, [op], before["revision"]))
            assert denied["error"]["code"] == code and not denied["events"], denied
        for kind in ("preview", "apply"):
            denied = call(PULL, dict(action=kind, base=before["revision"],
                                     arguments=dict(handle=h, ray_mm=ray(PROBES[0]), distance_mm=200)))
            assert denied["error"]["code"] == code and not denied["events"], denied
        assert call(body=recipe("query", query)) == before
        # No partial state or stale handle after the refusals.
        assert call(body=recipe("apply", [pulling(t, h, hits["items"][0]["face"], 25)],
                                before["revision"]))["ok"]

@pytest.mark.parametrize("gate", ["hidden", "locked", "wrong_face"])
def test_level_reference_requires_an_authorized_peer(tmp_path, gate):
    cli, _ = binaries()
    source, opened = built(cli, tmp_path, "相邻", pair())
    table, hits = opened["results"][-2:]
    h, = hits["targets"]
    t = {"id": h["path"][0]}
    low, peer = (hit["face"] for hit in hits["items"])
    if gate == "hidden":
        _, step = walls(table["definitions"][0])
        ops = [edit(t, assign(faces=[dict(face=step, hidden=True)]), h)]
    elif gate == "locked":
        ops = [edit(t, assign(edges=[dict(edge=0, layer="轮廓")]), h),
               {"op": "set_layer_state", "name": "轮廓", "locked": True}]
    else:
        ops = []
    if ops:
        source, _ = built(cli, tmp_path, "受保护", ops, source)
    query = [{"op": "pull_target", "target": t, "face": low}]
    with connect("--open", source, "--allow-modeling", "--plugin", guest()) as call:
        before = call(body=recipe("query", query))
        probe, = before["results"]
        if gate == "wrong_face":
            level, = probe["levels"]
            assert level["face"] == peer and level["distance_m"] == pytest.approx(.2)
        else:
            assert "levels" not in probe
        args = dict(handle=probe["handle"], ray_mm=ray(PROBES[0]),
                    level_face=low if gate == "wrong_face" else peer)
        denied = call(PULL, dict(action="apply", arguments=args, base=before["revision"]))
        assert denied["error"]["code"] == "pull_target" and not denied["events"]
        assert call(body=recipe("query", query)) == before
