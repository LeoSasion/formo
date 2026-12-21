# SPDX-License-Identifier: GPL-3.0-or-later
"""The F then P workflow, with one partitioned mesh in all hosts."""
from collections import Counter
import json
from pathlib import Path

import pytest

from core.group import world_mesh
from core.history import History
from core.scene import Scene
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_edit_topology import edit, graph, matches, resolve, results
from tests.test_formo_model_files import example, native_query
from tests.test_formo_model_linework import as_json
from tests.test_formo_model_painted_profiles import boundary
from tests.test_formo_model_topology import meshes
from tests.test_formo_native_save import connect
from tests.test_pushpull_ux import _push
from tools.offset import build_face_offset


def offset(distance, face=0):
    return {"kind": "offset_face", "face": face, "distance": distance}


def pull(face, distance, keep=False):
    return {"kind": "pull_face", "face": face, "distance": distance, "keep_base": keep}


def signature(mesh):
    # Quantize only this independent geometric comparison. File and
    # cross-entrance assertions below retain every stored coordinate.
    def xyz(p):
        return tuple(round(x, 5) for x in p.toTuple())

    def loop(ring, directed=True):
        pts = [xyz(v) for v in ring]
        choices = [pts] if directed else [pts, pts[::-1]]
        return min(tuple(row[i:] + row[:i]) for row in choices for i in range(len(row)))

    return (Counter((loop(f.vertices), tuple(sorted(loop(h, False) for h in f.holes)),
                     json.dumps(as_json(f.attrs), sort_keys=True)) for f in mesh.faces),
            Counter(len(e.faces) for e in mesh.edges))


def reference(scene, distance, height, band, keep):
    mesh = scene.mesh
    original, = mesh.faces
    History(scene).execute(build_face_offset(scene, original, list(original.vertices),
                                            original.normal(), distance / 1000))
    assert len(mesh.faces) == 2
    flat = signature(mesh)
    # The outer region is the one that contains the other's exterior as a hole.
    holes = [{v.toTuple() for v in ring} for f in mesh.faces for ring in f.holes]
    center, = (f for f in mesh.faces if {v.toTuple() for v in f.vertices} in holes)
    chosen = next(f for f in mesh.faces if (f is not center) == band)
    _push(scene, chosen, height / 1000, keep_base=keep)
    return flat, signature(scene.mesh)


@pytest.mark.parametrize("direction", [200, -200])
@pytest.mark.parametrize("height", [3000, -3000])
@pytest.mark.parametrize("band,keep", [(True, False), (False, False), (False, True)])
def test_offset_then_push_uses_the_same_seam_and_direction_as_free_faces(
        document, tmp_path, direction, height, band, keep):
    cli, _ = binaries()
    steps = example("perimeter-walls")
    results(document, steps[:1])
    group, = document.scene.groups
    target = {"id": group.uid}
    initial, _ = graph(document, target)
    base, out = tmp_path / "空板.fm", tmp_path / "墙带.fm"
    igz.save_scene(document.scene, base)
    control = Scene()
    control.mesh = world_mesh(group)
    flat, raised = reference(control, direction, height, band, keep)
    partition = edit(target, offset(direction), initial)
    on_split = resolve(target, initial, ("face", 0), ("vertex", 0), ("edge", 2))
    command = [partition, on_split, meshes(target)]
    before = results(document, command, action="preview")
    assert signature(world_mesh(group)) != flat
    assert results(document, command) == before
    assert signature(world_mesh(group)) == flat
    assert matches(before[1]) == [
        ("ambiguous", [0, 1]) if direction > 0 else ("unique", [0]),
        ("unique", [0]), ("unique", [2])]
    current = before[0]["handle"]
    face = int((direction > 0) != band)
    lift = edit(target, pull(face, height, keep), current)
    refs = resolve(target, current, ("face", face), ("face", 1 - face), ("vertex", 0))
    final = [lift, refs, meshes(target), {"op": "measure", "target": target}]
    expected = results(document, final)
    assert signature(world_mesh(group)) == raised
    assert matches(expected[1]) == [
        ("ambiguous", [face, 2]) if band or keep else ("unique", [face]),
        ("unique", [1 - face]), ("unique", [0])]
    assert document.history.undo() and signature(world_mesh(group)) == flat
    assert document.history.redo() and signature(world_mesh(group)) == raised
    # The preview supplied the second handle. Commit both edits in one
    # atomic native batch and compare all observations after each step.
    run = execute_cli([cli, "run", "--open", base, "--output", out],
                      recipe("apply", [*command, *final]))
    assert len(run["events"]) == 1
    assert run["results"] == before + expected
    assert native_query(cli, out, final[1:]) == expected[1:]


def test_perimeter_recipe_has_no_duplicate_seam_and_is_single_step():
    cli, _ = binaries()
    steps = example("perimeter-walls")
    with connect() as call:
        initial = call(body=recipe("query"))
        denied = call(body=recipe("apply", steps, initial["revision"]))
        assert denied["error"]["code"] == "permission" and not denied["events"]
    with connect("--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        bad = call(body=recipe("apply", [*steps, steps[1]], base))
        assert bad["error"]["code"] == "offset_scope" and not bad["events"]
        plan = call(body=recipe("preview", steps, base))
        assert plan["ok"] and not plan["events"]
        reply = call(body=recipe("apply", steps, base))
        assert reply["ok"] and len(reply["events"]) == 1
        uid, = reply["events"][0]["changes"]["created"]
        q = [meshes({"id": uid})]
        report = call(body=recipe("query", q))
        raw = report["results"][0]["definitions"][0]
        assert [len(raw[k]) for k in ("points", "edges", "faces")] == [16, 24, 11]
        assert len({tuple(sorted(e)) for e in raw["edges"]}) == 24
        assert not reply["results"][-1]["topology"]["watertight"]
        assert reply["results"][-1]["topology"] == plan["results"][-1]["topology"]
        undo = call(body=recipe("undo", base=reply["revision"]))
        assert call(body=recipe("query", [{"op": "list"}]))["results"][0]["total"] == 0
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert redo["ok"] and call(body=recipe("query", q))["results"] == report["results"]
    command = execute_cli([cli, "run"], recipe("apply", steps))
    assert command["results"][-1]["topology"] == reply["results"][-1]["topology"]


@pytest.mark.parametrize("distance", [-200, 200])
@pytest.mark.parametrize("height", [3000, -3000])
@pytest.mark.parametrize("band,keep", [(True, False), (False, False), (False, True)])
def test_holed_colored_panel_retains_anchors_and_paint_on_the_actual_edges(
        tmp_path, distance, height, band, keep):
    cli, _ = binaries()
    src = Path(__file__).with_name("data") / "standalone" / "painted-profile.fm"
    target = {"id": json.loads(src.read_bytes())["scene"]["groups"][0]["uid"]}
    before = src.read_bytes()
    query = [meshes(target), {"op": "list_dimensions", "limit": 20},
             {"op": "read_mesh_attributes", "targets": [target]}]
    original = native_query(cli, src, query)
    handle = original[0]["instances"][0]["handle"]
    partition = edit(target, offset(distance), handle)
    preview = execute_cli([cli, "run", "--open", src], recipe("preview", [partition]))
    assert not preview["events"]
    current = preview["results"][0]["handle"]
    face = int((distance > 0) != band)
    lift = edit(target, pull(face, height, keep), current)
    direct, mcp = tmp_path / "一次.fm", tmp_path / "重做.fm"
    combined = execute_cli([cli, "run", "--open", src, "--output", direct],
                           recipe("apply", [partition, lift]))
    assert len(combined["events"]) == 1
    with connect("--open", src, "--output", mcp, "--allow-save", "--allow-modeling") as call:
        old = call(body=recipe("query", query))
        assert old["results"] == original
        for wrong, at in [([edit(target, offset(1200), handle)], 0),
                          ([partition, edit(target, pull(face, height), handle)], 1)]:
            r = call(body=recipe("apply", wrong, old["revision"]))
            assert not r["ok"] and r["error"]["step"] == at and not r["events"]
            assert call(body=recipe("query", query)) == old
        created = call(body=recipe("apply", [partition], old["revision"]))
        assert created["ok"] and created["results"][0]["handle"] == current
        flat = call(body=recipe("query", query))
        assert flat["results"][1] == original[1]
        faces = flat["results"][2]["definitions"][0]["attributes"]["faces"]
        assert len(faces) == 2 and faces[0] == dict(faces[1], face=0)
        raised = call(body=recipe("apply", [lift], created["revision"]))
        assert raised["ok"], raised.get("error")
        final = call(body=recipe("query", query))
        assert final["results"][1] == original[1]
        undo = call(body=recipe("undo", base=raised["revision"]))
        assert call(body=recipe("query", query))["results"] == flat["results"]
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert call(body=recipe("query", query))["results"] == final["results"]
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert src.read_bytes() == before
    assert mcp.read_bytes() == direct.read_bytes()
    assert native_query(cli, direct, query) == final["results"]
    if (distance, height, band, keep) == (200, 3000, True, False):
        # Saved in the packaged Windows desktop after F, P, undo, redo and orbit.
        desktop = src.with_name("painted-perimeter.fm")
        assert native_query(cli, desktop, query) == final["results"]
        data = json.loads(desktop.read_bytes())
        assert data["scene"].pop("camera")["target"] == [5, 1, 4.5]
        assert data["scene"].pop("views")["layout"] == "single"
        assert data == json.loads(direct.read_bytes())
    plain, solid = Document(src), Document(direct)
    try:
        control = Scene()
        control.mesh = world_mesh(plain.scene.groups[0])
        edges = boundary(control.mesh)
        control.materials, control.layers = plain.scene.materials, plain.scene.layers
        _, expected = reference(control, distance, height, band, keep)
        actual = world_mesh(solid.scene.groups[0])
        assert boundary(actual) == edges
        assert signature(actual) == expected
    finally:
        plain.close()
        solid.close()


@pytest.mark.parametrize("whole", [True, False])
def test_mirrored_panel_tracks_shared_or_private_faces_and_paint(document, tmp_path, whole):
    from tests.test_formo_model_attribute_plugin import ATTRS, SETUP
    from tests.test_formo_model_component_topology import PRIVATE, change, definition
    from tests.test_formo_model_attributes import read

    cli, _ = binaries()
    panel = {"points": [[0, 0, 0], [4000, 0, 0], [4000, 3000, 0], [0, 3000, 0]],
             "faces": [[[0, 1, 2, 3]]]}
    results(document, [*SETUP[:4], dict(SETUP[4], mesh=panel), *SETUP[5:8]])
    a, b = document.scene.groups
    targets = [{"id": a.uid}, {"id": b.uid}]
    before, = results(document, [read(*targets)], "query")
    old = [i["handle"] for i in before["instances"]]
    initial, final = tmp_path / "镜像.fm", tmp_path / "镜像墙带.fm"
    igz.save_scene(document.scene, initial)
    scope = definition(2) if whole else PRIVATE
    band = change(targets[1], offset(125), old[1], scope)
    split, = results(document, [band], "preview")
    lift = change(targets[1], pull(0, 3000), split["handle"], scope)
    observe = [read(*targets), *(resolve(t, h, ("face", 0), ("edge", 0), ("vertex", 0))
                                 for t, h in zip(targets, old))]
    steps = [band, lift, *observe]
    dry = results(document, steps, "preview")
    assert results(document, steps) == dry
    state, *remaps = dry[2:]
    assert len(state["definitions"]) == (1 if whole else 2)
    assert (a.mesh is b.mesh) == whole
    for i, refs in enumerate(remaps):
        raised = i == 1 or whole
        expected = ("ambiguous", [0, 1, 2]) if raised else ("unique", [0])
        assert matches(refs) == [expected, ("unique", [0]), ("unique", [0])]
        attrs = state["attributes"][-1 if raised else 0]
        assert attrs["edges"] == ATTRS["edges"]
        if raised:
            floor, center, cap = attrs["faces"][:3]
            assert floor["material"] == "深蓝" and floor["back_material"] == "砂岩"
            assert dict(center, face=0) == dict(cap, face=0) == ATTRS["faces"][0]
        else:
            assert attrs == ATTRS
    assert document.history.undo() and a.mesh is b.mesh
    assert results(document, observe[:1], "query") == [before]
    assert document.history.redo() and results(document, observe, "query") == dry[2:]
    native = execute_cli([cli, "run", "--open", initial, "--output", final], recipe("apply", steps))
    assert len(native["events"]) == 1 and native["results"] == dry
    assert native_query(cli, final, observe) == dry[2:]


@pytest.mark.parametrize("distance", [-200, 200])
def test_public_rust_guest_builds_the_same_perimeter_and_has_no_write_bypass(tmp_path, distance):
    cli, guest = binaries()
    name = "formo.example.perimeter_walls"
    args = {"vertices_mm": [[0, 0], [8000, 0], [8000, 3000], [5000, 3000],
                            [5000, 6000], [0, 6000]],
            "offset_mm": distance, "height_mm": 3000, "name": "带转角的墙"}
    spec = {"action": "apply", "arguments": args}
    with connect("--plugin", guest) as call:
        base = call(body=recipe("query"))["revision"]
        denied = call(name, dict(spec, base=base))
        assert denied["error"]["code"] == "permission"
        assert call(body=recipe("query"))["revision"] == base

    def query(uid):
        return [meshes({"id": uid})]

    with connect("--plugin", guest, "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        bad = call(name, dict(spec, base=base, arguments=dict(args, height_mm=0)))
        assert not bad["ok"] and bad["error"]["step"] == 2 and not bad["events"]
        plan = call(name, dict(spec, base=base, action="preview"))
        assert plan["ok"] and not plan["events"]
        result = call(name, dict(spec, base=base))
        assert result["ok"] and len(result["events"]) == 1
        assert result["results"][-1]["topology"] == plan["results"][-1]["topology"]
        event, = result["events"]
        uid, = event["changes"]["created"]
        assert {"geometry", "topology", "objects"} <= set(event["changes"]["topics"])
        assert call(name, dict(spec, base=base))["error"]["code"] == "conflict"
        snapshot = call(body=recipe("query", query(uid)))["results"]
        undo = call(body=recipe("undo", base=result["revision"]))
        assert call(body=recipe("query", [{"op": "list"}]))["results"][0]["total"] == 0
        assert call(body=recipe("redo", base=undo["revision"]))["ok"]
        assert call(body=recipe("query", query(uid)))["results"] == snapshot
    bound = {"ref": "room"}
    direct = [{"op": "polygon", "as": "room", "vertices": args["vertices_mm"]},
              edit(bound, offset(distance)), edit(bound, pull(int(distance < 0), 3000)),
              meshes(bound)]
    plain = execute_cli([cli, "run"], recipe("apply", direct))
    expected = plain["results"][-1]["definitions"]
    assert snapshot[0]["definitions"] == expected
    path = tmp_path / "转角墙.fm"
    command = execute_cli([cli, "run", "--plugin", guest, "--command", name, "--output", path], spec)
    other, = command["events"][0]["changes"]["created"]
    assert native_query(cli, path, query(other))[0]["definitions"] == expected


@pytest.mark.parametrize("distance,cut", [(200, "floor"), (-200, "floor"),
                                            (200, "wall"), (200, "both"), (-200, "none")])
@pytest.mark.parametrize("height", [3000, -3000])
@pytest.mark.parametrize("corner", [True, False])
def test_inner_walls_face_the_room_even_with_a_floor_opening(tmp_path, corner, distance, height, cut):
    from tests.test_pushpull_ux import V

    outer = [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]
    if corner:
        outer[2:3] = [[8000, 3000], [5000, 3000], [5000, 6000]]
    holes = []
    if cut in ("floor", "both"):
        holes.append([[1000, 1000], [1000, 2000], [2000, 2000], [2000, 1000]])
    if cut in ("wall", "both"):
        holes.append([[50, 1000], [50, 2000], [150, 2000], [150, 1000]])

    def check(mesh):
        def wall(axis, level):
            side, = [f for f in mesh.faces if all(
                abs(v.toTuple()[axis] - level) < 1e-5 for v in f.vertices)]
            return side.normal().toTuple()[axis]

        # The south wall always has an inner normal pointing north (+Y)
        # and an outer normal pointing south. A hole in the wall itself
        # has left and right surfaces facing the empty space.
        assert wall(1, max(0, distance) / 1000) == pytest.approx(1)
        assert wall(1, min(0, distance) / 1000) == pytest.approx(-1)
        if cut in ("wall", "both"):
            assert wall(0, .05) == pytest.approx(1)
            assert wall(0, .15) == pytest.approx(-1)

    def points(ring):
        return [V(x / 1000, y / 1000) for x, y in ring]

    scene = Scene()
    source = scene.mesh.add_face(points(outer), [points(h) for h in holes])
    History(scene).execute(build_face_offset(scene, source, list(source.vertices),
                                            source.normal(), distance / 1000))
    band = max(scene.mesh.faces, key=lambda f: f.area())
    original = signature(scene.mesh)
    vp = _push(scene, band, height / 1000)
    check(scene.mesh)
    assert vp.history.undo() and signature(scene.mesh) == original
    assert vp.history.redo()
    check(scene.mesh)

    cli, _ = binaries()
    target = {"ref": "base"}
    steps = [{"op": "polygon", "as": "base", "vertices": outer, "holes": holes},
             edit(target, offset(distance)), edit(target, pull(int(distance < 0), height))]
    path = tmp_path / "墙面朝向.fm"
    execute_cli([cli, "run", "--output", path], recipe("apply", steps))
    actual = Document(path)
    try:
        reopened = world_mesh(actual.scene.groups[0])
        check(reopened)
        assert signature(reopened) == signature(scene.mesh)
    finally:
        actual.close()
