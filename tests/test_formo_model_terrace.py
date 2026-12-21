# SPDX-License-Identifier: GPL-3.0-or-later
"""One shared wall per height interval, including paint, lineage and history."""
import math

import pytest

from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_attribute_plugin import ATTRS, SETUP
from tests.test_formo_model_attributes import assign, read
from tests.test_formo_model_component_topology import PRIVATE, change, definition
from tests.test_formo_model_edit_topology import edit, matches, resolve, results
from tests.test_formo_model_files import native_query
from tests.test_formo_model_local_pull import PULL, pulling, ray, sight
from tests.test_formo_model_panel_pull import CENTER, LIFT, PAINT, painted
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import guest

RIGHT = [3750, 1500]
INK = dict(PAINT, material="深蓝", back_material="砂岩")


def adjacent():
    seed = painted()
    seed["attributes"]["faces"].append(dict(INK, face=5))
    return seed


def height(point):
    _, y, z = point
    return (2*z-y)*1000/math.sqrt(5)


def common_walls(mesh, x=2.5):
    for i, (loop,) in enumerate(mesh["faces"]):
        if all(mesh["points"][k][0] == x for k in loop):
            yield i, loop


def attach_paint_and_dimension(target, table, paint_ledge=False, *, x=2.5):
    h = table["instances"][0]["handle"]
    mesh, = table["definitions"]
    rows, = table["attributes"]
    (wall, ring), = common_walls(mesh, x)
    points = mesh["points"]
    spines = {}
    for i, (a, b) in enumerate(mesh["edges"]):
        if a in ring and b in ring and abs(height(points[a])-height(points[b])) > 1:
            spines[i] = sorted((a, b), key=lambda v: height(points[v]))
    assert len(spines) == 2
    vertices = next(iter(spines.values()))
    label = {"op": "add_dimension", "target": target, "offset": [-200, 0, 0],
             "binding": {"kind": "vertices", "vertices": vertices, "expected": h}}
    colored = list(spines)
    if paint_ledge:
        tips = {top for _, top in spines.values()}
        ledge, = [i for i, e in enumerate(mesh["edges"]) if set(e) == tips]
        colored.append(ledge)
    updated = assign(edges=[*rows["edges"], *(dict(ATTRS["edges"][0], edge=i) for i in sorted(colored))],
                     faces=[dict(PAINT, face=wall) if f["face"] == wall else f for f in rows["faces"]])
    return edit(target, updated, h), label, (wall, *spines, *vertices)


def seeded(cli, directory, first, *, paint_ledge=False):
    a, b, source = [directory / f"{name}.fm" for name in ["分区", "首格", "共用棱"]]
    ref = {"ref": "grid"}
    made = execute_cli([cli, "run", "--output", a],
                       recipe("apply", [*SETUP[:4], adjacent(), sight(ref, CENTER, RIGHT)]))
    hits = made["results"][-1]
    h, = hits["targets"]
    t = {"id": h["path"][0]}
    left, right = [v["face"] for v in hits["items"]]
    raised = execute_cli([cli, "run", "--open", a, "--output", b],
                         recipe("apply", [pulling(t, h, left, first), read(t)]))
    setup, label, (wall, x, y, foot, tip) = attach_paint_and_dimension(t, raised["results"][-1], paint_ledge)
    colored = directory / "涂装.fm"
    painted_result = execute_cli([cli, "run", "--open", b, "--output", colored],
                                 recipe("apply", [setup, read(t)]))
    before = painted_result["results"][-1]["instances"][0]["handle"]
    label["binding"]["expected"] = before
    execute_cli([cli, "run", "--open", colored, "--output", source], recipe("apply", [label]))
    refs = resolve(t, before, ("face", left), ("face", right), ("face", wall),
                   ("edge", x), ("edge", y), ("vertex", foot), ("vertex", tip))
    view = [read(t), refs, {"op": "list_dimensions", "limit": 3}, sight(t, CENTER, RIGHT),
            {"op": "inspect", "target": t}]
    return t, view, source


def verify(rows, levels, split):
    table, refs, annotations, picked, _ = rows
    mesh, = table["definitions"]
    attrs, = table["attributes"]
    assert [len(mesh[k]) for k in ("points", "edges", "faces")] == [24, 40, 18]
    bands = []
    for f, ring in common_walls(mesh):
        assert len(ring) == 4
        z = sorted(height(mesh["points"][i]) for i in ring)
        bands.append((z, f))
    bands.sort()
    low, high = sorted(levels)
    assert len(bands) == 2
    assert bands[0][0] == pytest.approx([0, 0, low, low], abs=.001)
    assert bands[1][0] == pytest.approx([low, low, high, high], abs=.001)
    faces = {f["face"]: f for f in attrs["faces"]}
    edges = {e["edge"]: e for e in attrs["edges"]}
    hits = picked["items"]
    left, right = [i["face"] for i in hits]
    assert [height(h["point"]) for h in hits] == pytest.approx(levels, abs=.001)
    assert faces[left] == dict(PAINT, face=left) and faces[right] == dict(INK, face=right)
    assert ("unique", [left]) == matches(refs)[0]
    assert matches(refs)[1][0] == "ambiguous" and right in matches(refs)[1][1]
    # A split transfers both sides of the existing paint to both pieces.
    # An extension keeps the original wall and paints the new strip separately.
    for status, targets in matches(refs)[2:5]:
        assert status == ("ambiguous" if split else "unique")
        assert len(targets) == 1 + int(split)
    wall_ids = matches(refs)[2][1]
    assert set(wall_ids) == {f for _, f in bands[:1+int(split)]}
    for f in wall_ids:
        assert faces[f] == dict(PAINT, face=f)
    for _, group in matches(refs)[3:5]:
        for e in group:
            assert edges[e] == dict(ATTRS["edges"][0], edge=e)
    label, = annotations["items"]
    assert label["length_m"] == pytest.approx(levels[0] / 1000, abs=1e-6)
    for point, (status, ids) in zip(label["anchors_m"], matches(refs)[5:], strict=True):
        assert status == "unique" and mesh["points"][ids[0]] == point


def compare_routes(source, direct, saved, view, original, expected, request, params,
                   result, invalid_delta, *, permissions=False):
    flags = ["--open", source, "--plugin", guest()]
    if permissions:
        with connect(*flags) as call:
            denied = call(PULL, dict(action="apply", arguments=params))
            assert denied["error"]["code"] == "permission" and not denied["events"]
    with connect(*flags, "--allow-modeling", "--allow-save", "--output", saved) as call:
        start = call(body=recipe("query", view))
        assert start["results"] == original
        base = start["revision"]
        failed = call(body=recipe("apply", [request, request], base))
        assert failed["error"]["code"] == "conflict" and not failed["events"]
        bad = call(PULL, dict(action="apply", arguments=dict(params, distance_mm=invalid_delta), base=base))
        assert bad["error"]["code"] == "pull_depth" and not bad["events"]
        dry = call(PULL, dict(action="preview", arguments=params))
        assert dry["results"] == result["results"] and not dry["events"]
        assert call(body=recipe("query", view)) == start
        made = call(PULL, dict(action="apply", arguments=params, base=base))
        assert made["results"] == result["results"] and len(made["events"]) == 1
        assert call(body=recipe("query", view))["results"] == expected
        stale = call(PULL, dict(action="apply", arguments=params, base=made["revision"]))
        assert stale["error"]["code"] == "conflict" and not stale["events"]
        undo = call(body=recipe("undo", base=made["revision"]))
        assert len(undo["events"]) == 1 and call(body=recipe("query", view))["results"] == original
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert len(redo["events"]) == 1
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert saved.read_bytes() == direct.read_bytes()


@pytest.mark.parametrize("split", [False, True])
def test_continue_both_cells_after_painted_shared_wall_and_reload(tmp_path, split):
    cli, _ = binaries()
    first, second = ((2*LIFT, LIFT) if split else (LIFT, 2*LIFT))
    t, view, source = seeded(cli, tmp_path, first)
    original = native_query(cli, source, view)
    levels = [first, 0.]
    for i, (which, delta) in enumerate([(1, second), (0, -LIFT/2), (1, -LIFT/4)]):
        cursor, = original[3]["targets"]
        hit = original[3]["items"][which]
        request = pulling(t, cursor, hit["face"], delta)
        direct, saved = [tmp_path / f"{i}-{name}.fm" for name in ("cli", "plugin")]
        result = execute_cli([cli, "run", "--open", source, "--output", direct],
                             recipe("apply", [request]))
        levels[which] += delta
        expected = native_query(cli, direct, view)
        verify(expected, levels, split)
        if i:
            assert expected[0]["attributes"] == original[0]["attributes"]
            for kind in ("faces", "edges"):
                assert expected[0]["definitions"][0][kind] == original[0]["definitions"][0][kind]
            assert matches(expected[1]) == matches(original[1])
        params = dict(handle=cursor, ray_mm=ray((CENTER, RIGHT)[which]), distance_mm=delta)
        gap = levels[1-which]-levels[which]+delta
        compare_routes(source, direct, saved, view, original, expected, request, params,
                       result, gap + .08, permissions=not i)
        original, source = expected, saved


@pytest.mark.parametrize("whole", [True, False])
@pytest.mark.parametrize("both_sides", [False, True])
def test_a_join_respects_instance_path_authorization_and_both_layers(document, tmp_path, whole,
                                                                    both_sides):
    from formats import igz

    cli, _ = binaries()
    raw = adjacent()
    setup = [*SETUP[:4], dict(SETUP[4], mesh=raw["mesh"], attributes=raw["attributes"]),
             *SETUP[5:8]]
    results(document, setup)
    a, b = document.scene.groups
    targets = [{"id": obj.uid} for obj in [a, b]]
    look = [read(*targets)]
    original, = results(document, look, "query")
    for previous in ([3, 5] if both_sides else [4]):
        first = change(targets[1], dict(kind="pull_face", face=previous, distance=2*LIFT),
                       original["instances"][1]["handle"], definition(2))
        _, original = results(document, [first, *look])
    h = original["instances"][1]["handle"]
    assert a.mesh is b.mesh
    scope = definition(2) if whole else PRIVATE
    face, point = (4, CENTER) if both_sides else (5, RIGHT)
    second = change(targets[1], dict(kind="pull_face", face=face, distance=LIFT), h, scope)
    for layer in ("轮廓", "面板"):
        for props in (dict(visible=False), dict(locked=True)):
            denied = apply(document, [dict(op="set_layer_state", name=layer, **props), second])
            assert denied["error"]["code"] == "layer" and not denied["events"]
            assert results(document, look, "query") == [original]
    seed, native, by_ray = [tmp_path / f"{n}.fm" for n in ("首格", "共墙", "镜像")]
    igz.save_scene(document.scene, seed)
    expected = results(document, [second, *look], "preview")
    assert results(document, [second, *look]) == expected
    assert (a.mesh is b.mesh) == whole
    after = expected[-1]
    assert len(after["definitions"]) == (1 if whole else 2)
    index = after["instances"][1]["definition"]
    assert len(list(common_walls(after["definitions"][index]))) == 2
    if both_sides:
        assert len(list(common_walls(after["definitions"][index], 1.25))) == 2
    if not whole:
        assert after["definitions"][0] == original["definitions"][0]
        assert after["attributes"][0] == original["attributes"][0]
    assert document.history.undo() and a.mesh is b.mesh
    assert results(document, look, "query") == [original]
    assert document.history.redo() and results(document, look, "query") == [after]
    direct = execute_cli([cli, "run", "--open", seed, "--output", native],
                         recipe("apply", [second, *look]))
    assert direct["results"] == expected and native_query(cli, native, look) == [after]
    params = dict(handle=h, scope=scope, ray_mm=ray([5000-point[0], point[1]]), distance_mm=LIFT)
    projected = execute_cli([cli, "run", "--open", seed, "--output", by_ray, "--plugin", guest(),
                             "--command", PULL], dict(action="apply", arguments=params))
    assert projected["plugin"]["data"]["face"] == face and len(projected["events"]) == 1
    assert native_query(cli, by_ray, look) == [after]
    assert native.read_bytes() == by_ray.read_bytes()
