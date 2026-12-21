# SPDX-License-Identifier: GPL-3.0-or-later
"""Document palette edits share one transaction across existing and new paint references."""
import json
import subprocess

import pytest
from PySide6.QtGui import QVector3D as V

from core.group import Group
from core.materials import Material
from formats import igz
from scripts.formo_workbench import Document
from scripts.workbench_model_api import ModelBatch
from tests.test_formo_model_api import (  # noqa: F401
    COLOR, WALL, apply, binaries, document, execute_cli, recipe,
)
from tests.test_formo_model_events import poll
from tests.test_formo_model_menu import menu


def edit(name="砖红", rgb=(62, 90, 130)):
    return {"op": "set_material_color", "name": name, "rgb": list(rgb)}


def stamp():
    return [*WALL, *COLOR, {"op": "make_component", "target": {"ref": "wall"}},
            {"op": "instance", "target": {"ref": "wall"}, "origin": [0, 2000, 0], "as": "side"},
            {"op": "paint", "target": {"ref": "side"}, "material": "砖红"},
            {"op": "define_material", "name": "水泥", "rgb": [210, 210, 210]}]


RGB = tuple(c / 255 for c in edit()["rgb"])
PALETTE = {"op": "materials"}
RECOLOR = "formo.example.recolor"


def test_menu_restamps_precise_shared_faces_edges_and_nested_placements(document):
    doc = document
    scene = doc.scene
    mat = Material("砖红", (.25, .33, .67), opacity=.71)
    scene.materials[mat.name] = mat
    a, parent, kept = Group(), Group(), Group()
    b = Group(a.mesh)
    parent.children.extend([a, b])
    scene.groups.append(parent)
    scene.kept_components.append(kept)
    a.locked = True
    b.hidden = True
    for group in [a, b, kept]:
        group.material = mat.face_attrs()
    owners = [a, b]
    meshes = [scene.loose_mesh, a.mesh, kept.mesh]
    for mesh in meshes:
        face = mesh.add_face([V(), V(1, 0, 0), V(0, 1, 0)])
        face.attrs.update(mat.face_attrs())
        mesh.edges[0].material = mat.face_attrs()
        owners.append(mesh.edges[0])
    texture = {"origin": (0, 1), "path": "kept.png"}
    a.material["texture"] = texture
    a.mesh.faces[0].attrs.update(texture=texture, back={"mat": "reverse"})
    originals = [o.material for o in owners]
    before = doc.revision
    serials = [m._mut_serial for m in meshes]
    menu(doc, op="material_edit", material=mat.name, color=edit()["rgb"])
    assert isinstance(doc.history.undo_stack[-1], ModelBatch)
    assert doc.api_generation == 1
    assert scene.materials[mat.name].color == RGB and scene.materials[mat.name].opacity == .71
    assert all(tuple(o.material["color"]) == RGB for o in owners)
    assert a.material["texture"] is texture and a.mesh.faces[0].attrs["texture"] is texture
    assert a.mesh.faces[0].attrs["back"] == {"mat": "reverse"}
    assert all(tuple(m.faces[0].attrs["color"]) == RGB for m in meshes[:2])
    assert kept.material["color"] == mat.face_attrs()["color"]
    assert kept.mesh.faces[0].attrs["color"] == mat.face_attrs()["color"]
    assert [m._mut_serial for m in meshes] == [serials[0] + 1, serials[1] + 1, serials[2]]
    assert apply(doc, [], action="undo")["ok"]
    assert scene.materials[mat.name] is mat and a.mesh is b.mesh
    assert all(o.material is p for o, p in zip(owners, originals))
    assert all(tuple(m.faces[0].attrs["color"]) == mat.color for m in meshes)
    menu(doc, op="redo")
    assert all(tuple(o.material["color"]) == RGB for o in owners)
    events = poll(doc, before)["results"][0]["items"]
    assert [e["action"] for e in events] == ["apply", "undo", "redo"]
    assert all(e["changes"]["materials_updated"] == [mat.name] for e in events)


def test_mixed_placements_new_entries_paint_and_history(document):
    doc = document
    assert apply(doc, stamp())["ok"]
    scene = doc.scene
    a, b = scene.groups
    old = scene.materials.copy()
    initial = a.material, b.material
    steps = [edit(), {"op": "paint", "target": {"id": a.uid}, "material": "水泥"},
             {"op": "define_material", "name": "墙脚", "rgb": [0, 0, 0]}, edit("墙脚"),
             {"op": "materials", "offset": 2, "limit": 1},
             {"op": "instance", "target": {"id": b.uid}, "origin": [3000, 4000, 0], "as": "third"},
             {"op": "paint", "target": {"ref": "third"}, "material": "砖红"},
             edit("水泥", [165, 144, 123]), PALETTE]
    base = doc.revision
    preview = apply(doc, steps, access=False, action="preview")
    assert preview["ok"] and not preview["events"]
    assert apply(doc, steps, access=False)["error"]["code"] == "permission"
    assert len(scene.groups) == 2 and scene.materials == old and doc.revision == base
    assert preview["results"][4]["items"] == [{"name": "墙脚", "rgb": tuple(edit()["rgb"])}]
    assert apply(doc, [*steps, edit("不存在")])["error"]["code"] == "missing_material"
    assert doc.revision == base
    done = apply(doc, steps)
    assert done["ok"] and len(doc.history.undo_stack) == 2
    assert done["results"][-1] == preview["results"][-1]
    changes = done["events"][0]["changes"]
    assert changes["materials_added"] == ["墙脚"] and changes["materials_updated"] == ["水泥", "砖红"]
    assert changes["updated"] == [a.uid]
    c = scene.groups[2]
    for _ in range(2):
        assert a.mesh is b.mesh is c.mesh
        assert a.material == scene.materials["水泥"].face_attrs()
        assert b.material == c.material == scene.materials["砖红"].face_attrs()
        assert tuple(b.material["color"]) == RGB and scene.materials["墙脚"].color == RGB
        assert apply(doc, [], action="undo")["ok"] and scene.groups == [a, b]
        assert a.material is initial[0] and b.material is initial[1]
        assert scene.materials == old and all(scene.materials[k] is v for k, v in old.items())
        assert apply(doc, [], action="redo")["events"][0]["changes"] == changes
        assert scene.groups[2] is c


@pytest.mark.parametrize("stage", ["commit", "undo", "redo"])
def test_late_failure_restores_palette_actual_references_and_cursor(document, stage, monkeypatch):
    doc = document
    assert apply(doc, stamp())["ok"]
    scene = doc.scene
    a, b = scene.groups
    paint = scene.materials["砖红"].face_attrs()
    face = a.mesh.faces[0]
    face.attrs.update(paint)
    edge = a.mesh.edges[0]
    edge.material = paint
    scene.selection.add(b)
    steps = [edit(), edit("水泥", (1, 2, 3)),
             {"op": "paint", "target": {"id": a.uid}, "material": "水泥"},
             {"op": "box", "size": [1000, 1000, 1000], "as": "box"},
             {"op": "paint", "target": {"ref": "box"}, "material": "砖红"}]
    if stage != "commit":
        assert apply(doc, steps)["ok"]
    if stage == "redo":
        assert apply(doc, [], action="undo")["ok"]
    registry = scene.materials
    entries = registry.copy()
    owners = [*scene.groups, edge]
    raw = [o.material for o in owners]
    attrs, old = face.attrs, face.attrs.copy()
    history = doc.history
    def snapshot():
        return (doc.revision, scene.version, history.state, scene.groups[:], scene.selection.copy(),
                history.undo_stack[:], history.redo_stack[:])
    before = snapshot()
    def reject():
        assert (registry["砖红"].color == RGB) == (stage != "undo")
        assert tuple(face.attrs["color"]) == registry["砖红"].color
        raise RuntimeError("reject after publication")
    def attempt():
        return apply(doc, steps) if stage == "commit" else apply(doc, [], action=stage)
    with monkeypatch.context() as mp:
        mp.setattr(history, "_rebind_dimensions", reject)
        bad = attempt()
    assert not bad["ok"] and not bad["events"] and snapshot() == before
    assert registry is scene.materials and registry == entries
    assert all(registry[k] is v for k, v in entries.items())
    assert all(obj.material is original for obj, original in zip(owners, raw))
    assert face.attrs is attrs and attrs == old and not poll(doc, before[0])["results"][0]["items"]
    assert attempt()["ok"]
    assert (registry["砖红"].color == RGB) == (stage != "undo")
    assert tuple(face.attrs["color"]) == registry["砖红"].color


def test_rejects_textures_and_invalid_channels_without_first_partial_edit(document):
    doc = document
    assert apply(doc, stamp())["ok"]
    scene = doc.scene
    scene.materials["纹理"] = Material("纹理", (0., 1., .3), {"path": "foo.png"})
    scene.materials["无色"] = Material("无色")
    before = scene.materials.copy()
    rev = doc.revision
    for item in [edit("纹理"), edit("无色"), edit(rgb=(1, 2)), edit(rgb=(256, 0, 1)),
                 edit(rgb=(2.5, 0, 1)), edit(rgb=(True, 0, 1))]:
        reply = apply(doc, [edit(), item])
        assert not reply["ok"] and not reply["events"] and doc.revision == rev
        assert all(scene.materials[k] is v for k, v in before.items())
    assert len(doc.history.undo_stack) == 1


def test_workbench_and_native_cli_and_rust_guest_write_identical_stamps(document, tmp_path):
    cli, wasm = binaries()
    doc = document
    assert apply(doc, stamp())["ok"]
    base, direct, via_wasm, live = [tmp_path / (s + ".fm") for s in ("source", "cli", "guest", "live")]
    igz.save_scene(doc.scene, base)
    original = base.read_bytes()
    flags = [cli, "run", "--open", base]
    guest = [*flags, "--plugin", wasm, "--command", RECOLOR]
    colors = [{"name": "砖红", "rgb": [0, 0, 1]}, {"name": "水泥", "rgb": [120, 127, 135]},
              {"name": "砖红", "rgb": edit()["rgb"]}]
    steps = [{"op": "set_material_color", **item} for item in colors]
    native = execute_cli([*flags, "--output", direct], recipe("apply", steps))
    planned = execute_cli([*guest, "--output", via_wasm], {"action": "apply", "arguments": {"colors": colors}})
    actual = apply(doc, steps)
    igz.save_scene(doc.scene, live)
    assert direct.read_bytes() == via_wasm.read_bytes() and base.read_bytes() == original
    assert json.loads(live.read_bytes()) == json.loads(direct.read_bytes())
    assert planned["results"] == native["results"] == json.loads(json.dumps(actual["results"]))
    assert planned["events"][0]["changes"] == native["events"][0]["changes"] == actual["events"][0]["changes"]
    for saved in (direct, via_wasm, live):
        opened = Document(saved)
        try:
            a, b = opened.scene.groups
            assert a.mesh is b.mesh and tuple(a.material["color"]) == tuple(b.material["color"]) == RGB
            assert [a.uid, b.uid] == [g.uid for g in doc.scene.groups]
            q = [PALETTE, {"op": "list"}]
            queried = execute_cli([cli, "run", "--open", saved], recipe("query", q))
            assert queried["results"] == json.loads(json.dumps(apply(opened, q, action="query")["results"]))
        finally:
            opened.close()
    missing = tmp_path / "invalid.fm"
    for bad in ([], [colors[0]] * 65, [*colors, {"name": "不存在", "rgb": [0, 0, 1]}]):
        p = subprocess.run([*guest, "--output", missing], capture_output=True, timeout=15,
                           input=json.dumps({"action": "apply", "arguments": {"colors": bad}}).encode())
        assert p.returncode != 0 and not missing.exists() and base.read_bytes() == original


def test_many_colors_visit_placements_once_with_two_paints_on_one_mesh(document, monkeypatch):
    from core import outliner

    doc = document
    assert apply(doc, stamp())["ok"]
    a, b = doc.scene.groups
    mesh = a.mesh
    front, side = mesh.faces[:2]
    first, second = doc.scene.materials.values()
    front.attrs.update(first.face_attrs())
    side.attrs.update(second.face_attrs())
    mesh.edges[2].material = second.face_attrs()
    b.material = second.face_attrs()
    start = mesh._mut_serial
    walk = outliner.walk
    seen = []
    def observe(groups, *args):
        if groups is doc.scene.groups:
            seen.append(True)
        yield from walk(groups, *args)
    with monkeypatch.context() as mp:
        mp.setattr(outliner, "walk", observe)
        assert apply(doc, [edit(), edit("水泥", (253, 249, 232)), edit(rgb=(80, 90, 100))])["ok"]
    assert len(seen) == 1 and mesh._mut_serial == start + 2
    assert front.attrs["color"] == a.material["color"] == doc.scene.materials[first.name].color
    assert side.attrs["color"] == b.material["color"] == mesh.edges[2].material["color"]
    assert side.attrs["color"] == doc.scene.materials[second.name].color
    assert apply(doc, [], action="undo")["ok"]
    assert front.attrs["color"] == first.color and side.attrs["color"] == second.color
    assert mesh.edges[2].material == second.face_attrs()


@pytest.mark.parametrize("painted", ["face", "edge", "group"])
def test_recolor_reads_real_fm_stamp_tables_without_expanding_unpainted_geometry(document, tmp_path, painted):
    from core.lazy_mesh import plan_of

    steps = [{"op": "cylinder", "radius": 200, "height": 2800, "segments": 768, "as": "wall"},
             *COLOR, {"op": "make_component", "target": {"ref": "wall"}},
             {"op": "instance", "target": {"ref": "wall"}, "origin": [3000, 0, 0]}]
    assert apply(document, steps)["ok"]
    group, sibling = document.scene.groups
    assert group.mesh is sibling.mesh
    plan = plan_of(group.mesh)
    assert plan is not None
    if painted == "face":
        group.mesh.faces[0].attrs.update(group.material)
    elif painted == "edge":
        group.mesh.edges[0].material = group.material.copy()
    else:
        assert apply(document, [edit()])["ok"] and plan_of(group.mesh) is plan
        assert apply(document, [], action="undo")["ok"] and plan_of(group.mesh) is plan
    path = tmp_path / "shared.fm"
    igz.save_scene(document.scene, path)
    back = Document(path)
    try:
        a, b = back.scene.groups
        mesh = a.mesh
        deferred = plan_of(mesh)
        assert deferred is not None and mesh is b.mesh
        original = a.material
        for action in ("apply", "undo", "redo"):
            assert apply(back, [edit()] if action == "apply" else [], action=action)["ok"]
            color = tuple(original["color"]) if action == "undo" else RGB
            assert tuple(a.material["color"]) == color
            if painted == "face":
                assert [tuple(f.attrs["color"]) for f in mesh.faces if f.attrs.get("mat")] == [color]
            elif painted == "edge":
                assert [tuple(e.material["color"]) for e in mesh.edges if e.material] == [color]
            else:
                assert plan_of(mesh) is deferred
    finally:
        back.close()


@pytest.mark.parametrize("textured", [False, True])
def test_selection_paint_order_history_membership_and_late_rollback(document, monkeypatch, textured):
    doc = document
    assert apply(doc, stamp())["ok"]
    scene = doc.scene
    a, b = scene.groups
    mesh = a.mesh
    original = (a.material, b.material)
    face = mesh.faces[0]
    face.attrs.update(original[0])
    face_stamp = face.attrs.copy()
    edge = mesh.edges[0]
    edge.material = original[1]
    tex = {"path": "tile.png", "sw": .3, "sh": .2, "rot": 33.} if textured else None
    chosen = Material("贴面板", None if textured else (.125,.375,.625), tex, opacity=.7, finish="metal")
    scene.materials[chosen.name] = chosen
    cmd = {"op": "apply_material", "ids": [b.uid, a.uid, b.uid], "material": chosen.name}
    pre = doc.revision, scene.version, doc.history.state
    scene.selection.add(b)
    attempts = []

    def interrupt():
        attempts.append(type(doc.history.undo_stack[-1]))
        assert a.material == b.material == chosen.face_attrs()
        raise RuntimeError("reject stamp publication")

    with monkeypatch.context() as mp:
        mp.setattr(doc.history, "_rebind_dimensions", interrupt)
        with pytest.raises(ValueError, match="commit"):
            doc.command(cmd)
    assert attempts == [ModelBatch]
    assert pre == (doc.revision, scene.version, doc.history.state)
    assert scene.selection == {b} and a.material is original[0] and b.material is original[1]
    assert not poll(doc, pre[0])["results"][0]["items"]
    b.locked = True
    with pytest.raises(ValueError, match="editable"):
        doc.command(cmd)
    assert pre == (doc.revision, scene.version, doc.history.state)
    b.locked = False
    menu(doc, **cmd)
    assert scene.selection == {a, b} and a.material == b.material == chosen.face_attrs()
    assert a.material is not b.material and len(doc.history.undo_stack) == 2
    assert isinstance(doc.history.undo_stack[-1], ModelBatch)
    assert apply(doc, [], action="undo")["ok"]
    assert a.material is original[0] and b.material is original[1]
    menu(doc, op="redo")
    assert a.material == b.material == chosen.face_attrs()
    assert a.mesh is b.mesh is mesh and face.attrs == face_stamp and edge.material is original[1]
    events = poll(doc, pre[0])["results"][0]["items"]
    assert [e["action"] for e in events] == ["apply", "undo", "redo"]
    assert all(e["changes"]["updated"] == [b.uid, a.uid] for e in events)
    assert all("materials_updated" not in e["changes"] and not e["changes"]["materials_added"] for e in events)
    assert scene.materials[chosen.name] is chosen


def test_paint_mixed_loose_and_whole_group_remains_an_atomic_local_edit(document):
    doc = document
    assert apply(doc, stamp())["ok"]
    scene = doc.scene
    a, b = scene.groups
    old = a.material
    face = scene.mesh.add_face([V(), V(1, 0, 0), V(0, 1, 0)])
    doc.snapshot("lookup")
    menu(doc, op="apply_material", ids=[a.uid, doc.face_ids[face]], material="水泥")
    assert not isinstance(doc.history.undo_stack[-1], ModelBatch)
    assert a.material["mat"] == face.attrs["mat"] == "水泥" and b.material["mat"] == "砖红"
    assert scene.selection == {a, face}
    menu(doc, op="undo")
    assert a.material is old and "mat" not in face.attrs


@pytest.mark.parametrize("block", ["layer", "off", "self", "parent", "hidden"])
def test_group_paint_checks_same_layer_but_each_owner_and_visibility(document, block):
    doc = document
    assert apply(doc, stamp())["ok"]
    a, b = doc.scene.groups
    layer = doc.scene.layers[0]
    layer.locked = block == "layer"
    layer.visible = block != "off"
    b.locked, b.hidden = block == "self", block == "hidden"
    if block == "parent":
        b.owner = Group()
        b.owner.locked = True
    doc.scene.show_hidden_objects = True
    assert not doc.scene.entity_display_state(b)[1]
    before = doc.revision
    original = a.material, b.material
    with pytest.raises(ValueError, match="editable"):
        doc.command({"op": "apply_material", "ids": [a.uid, b.uid], "material": "水泥"})
    assert a.material is original[0] and b.material is original[1]
    assert doc.revision == before and len(doc.history.undo_stack) == 1


@pytest.mark.parametrize("fmt", ["auto", "json"])
@pytest.mark.parametrize("channels", [(.3, .5, .7), (.5/255, 126.5/255, 253.5/255)])
def test_precise_workbench_palette_round_trips_without_quantizing(document, tmp_path, channels, fmt):
    from tests.test_formo_native_save import connect

    cli, guest = binaries()
    assert apply(document, stamp())["ok"]
    item = Material("砖红", channels)
    scene = document.scene
    scene.materials[item.name] = item
    for group in scene.groups:
        group.material = item.face_attrs()
    src, dst, restored = [tmp_path / f"{tag}.fm" for tag in ("原始", "改名", "撤销")]
    igz.save_scene(scene, src, fmt=fmt)
    original = src.read_bytes()
    uid = scene.groups[1].uid
    identical = [round(x * 255) for x in channels]
    query = recipe("query", [PALETTE, {"op": "list"}])
    live = apply(document, query["steps"], action="query", access=False)
    expected = json.loads(json.dumps(live["results"]))
    assert expected[0]["items"][0]["rgb"] == identical
    assert execute_cli([cli, "run", "--open", src], query)["results"] == expected
    steps = [edit(rgb=identical), {"op": "rename", "target": {"id": uid}, "name": "改名"}]
    result = execute_cli([cli, "run", "--open", src, "--output", dst], recipe("apply", steps))
    assert "materials_updated" not in result["events"][0]["changes"]
    edited = json.loads(original)
    edited["scene"]["groups"][1]["name"] = "改名"
    assert json.loads(dst.read_bytes()) == edited
    opened = Document(dst)
    try:
        left, right = opened.scene.groups
        assert left.mesh is right.mesh
        assert opened.scene.materials[item.name].color == channels
        assert tuple(left.material["color"]) == tuple(right.material["color"]) == channels
    finally:
        opened.close()

    with connect("--plugin", guest, "--open", src, "--allow-modeling",
                 "--allow-save", "--output", restored) as call:
        start = call(body=query)
        failed = call(body=recipe("apply", [edit(), edit("未知")], start["revision"]))
        assert failed["error"]["code"] == "missing_material" and call(body=query) == start
        req = {"action": "apply", "base": start["revision"], "arguments": {
            "colors": [{"name": item.name, "rgb": [0, 1, 255]}]}}
        changed = call(RECOLOR, req)
        assert changed["events"][0]["changes"]["materials_updated"] == [item.name]
        for i in range(2):
            assert call(body=query)["results"][0]["items"][0]["rgb"] == [0, 1, 255]
            undo = call(body=recipe("undo", base=changed["revision"]))
            assert call(body=query)["results"] == expected
            if not i:
                changed = call(body=recipe("redo", base=undo["revision"]))
        assert call("save_document", {"base": undo["revision"]})["saved"]
    assert json.loads(restored.read_bytes()) == json.loads(original)
    assert src.read_bytes() == original
