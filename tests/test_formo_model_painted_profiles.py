# SPDX-License-Identifier: GPL-3.0-or-later
"""Build from real colored FM outlines and re-read the resulting solid."""
import pytest

from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_dimension_profiles import check_boundary, measure_boundary
from tests.test_formo_model_files import native_query
from tests.test_formo_model_fill import LIFT, raise_group
from tests.test_formo_model_linework import as_json, endpoints
from tests.test_formo_model_painted_primitives import painted
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import FILL, fill as plugin_fill, guest


def boundary(mesh):
    return {frozenset(pair): (edge.layer, as_json(edge.material))
            for edge, pair in zip(mesh.edges, endpoints(mesh), strict=True)
            if edge.material or edge.layer}


def verify_file(dst, original, stamps, dimensions, tag):
    doc = Document(dst)
    try:
        group, = doc.scene.groups
        assert group.uid == original.uid and group.layer == original.layer
        mesh = group.mesh
        assert boundary(mesh) == stamps
        check_boundary(doc.scene, dimensions)
        faces = list(mesh.faces)
        assert len(faces) == len(original.mesh.edges) + 2
        for face in faces:
            heights = {p.z() for p in face.vertices}
            if tag == "wire":
                assert not face.attrs
                continue
            attrs = as_json(face.attrs)
            outer = as_json(original.mesh.faces[0].attrs)
            if heights == {0.25}:
                assert attrs == outer
            elif heights == {0.0}:
                expected = dict(outer)
                if isinstance(outer.get("back"), dict):
                    expected = dict(outer["back"], layer=outer["layer"])
                    if "mat" in outer:
                        expected["back"] = {k: v for k, v in outer.items() if k not in ("layer", "back")}
                assert attrs == expected
            else:
                assert heights == {0.0, 0.25}
                assert attrs == {k: v for k, v in outer.items() if k not in ("layer", "back")}
    finally:
        doc.close()


@pytest.mark.parametrize("tag,paint", [
    ("wire", "edges"), ("rectangle", "front"), ("rectangle", "both"),
    ("floor", "both"), ("floor", "double"), ("floor", "back"),
])
def test_colored_original_edges_caps_and_corner_anchors(document, tmp_path, tag, paint):
    cli, _ = binaries()
    targets, query = painted(document, tag)
    group, = document.scene.groups
    mesh = group.mesh
    if tag != "wire":
        face, = mesh.faces
        if paint == "front":
            face.attrs.pop("back")
        elif paint == "double":
            face.attrs["back"] = True
        elif paint == "back":
            face.attrs = {"layer": "内饰", "back": face.attrs["back"]}
    for edge in mesh.edges[1::2]:
        edge.material = document.scene.materials["木纹色"].face_attrs()
    dimensions = measure_boundary(document.scene, group)
    stamps = boundary(mesh)
    src, dst = tmp_path / "轮廓.fm", tmp_path / "实体.fm"
    igz.save_scene(document.scene, src)
    saved = src.read_bytes()
    target, = targets
    steps = raise_group(target)[:2]
    if tag != "wire":
        steps = steps[1:]
    query.append({"op": "inspect", "target": target})
    with connect("--open", src, "--allow-modeling", "--allow-save", "--output", dst) as call:
        initial = call(body=recipe("query", query))
        base = initial["revision"]
        assert initial["ok"]
        dry = call(body=recipe("preview", [*steps, *query], base))
        assert dry["ok"] and not dry["events"], dry.get("error")
        failed = call(body=recipe("apply", [*steps, *query, *steps], base))
        assert not failed["ok"] and not failed["events"] and not failed["results"]
        assert call(body=recipe("query", query)) == initial
        changed = call(body=recipe("apply", [*steps, *query], base))
        assert changed["ok"] and changed["results"] == dry["results"]
        event, = changed["events"]
        assert event["changes"]["updated"] == [group.uid]
        if tag != "wire":
            assert {"materials", "layers", "geometry"}.issubset(event["changes"]["topics"])
        results = changed["results"][len(steps):]
        assert results[-1]["topology"]["watertight"]
        assert results[1:3] == initial["results"][1:3]
        undo = call(body=recipe("undo", base=changed["revision"]))
        assert call(body=recipe("query", query))["results"] == initial["results"]
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert call(body=recipe("query", query))["results"] == results
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert src.read_bytes() == saved and native_query(cli, dst, query) == results
    verify_file(dst, group, stamps, dimensions, tag)


@pytest.mark.parametrize("tag", ["wire", "floor", "rectangle"])
def test_protected_layers_in_a_staged_copy_and_plugin_history(document, tmp_path, tag):
    cli, wall = binaries()
    targets, query = painted(document, tag)
    original, = targets
    # The object itself stays writable when the layer for new geometry is locked.
    assert apply(document, [{"op": "define_layer", "name": "结构"},
                            {"op": "activate_layer", "name": "结构"},
                            {"op": "assign_layer", "target": original, "layer": "结构"}])["ok"]
    src = tmp_path / "带色线框.fm"
    igz.save_scene(document.scene, src)
    flat = tmp_path / "插件平面.fm"
    raised = tmp_path / "插件实体.fm"
    direct = tmp_path / "直接实体.fm"
    steps = raise_group(original)[:2]
    if tag != "wire":
        steps = steps[1:]
    # The transitional document path cannot reconstruct nonstandard stamps.
    old = apply(document, steps)
    assert old["error"]["code"] == ("not_wire" if tag == "wire" else "not_rectangle")
    with connect("--open", src, "--allow-modeling") as call:
        initial = call(body=recipe("query", query))
        base = initial["revision"]
        for copy in (True, False):
            target = {"ref": "copy"} if copy else original
            prefix = [{"op": "duplicate", "target": original, "as": "copy"}] if copy else []
            edits = [dict(s, target=target) for s in steps]
            for layer in (["边线", "Layer 0"] if tag == "wire" else ["边线", "内饰", "Layer 0"]):
                lock = {"op": "set_layer_state", "name": layer, "locked": True}
                for i in range(len(edits)):
                    attempt = prefix + edits[:i] + [lock] + edits[i:]
                    blocked = call(body=recipe("apply", attempt, base))
                    assert blocked["error"]["code"] == "layer" and not blocked["events"]
                    assert call(body=recipe("query", query)) == initial
        copy = {"ref": "copy"}
        plan = [{"op": "duplicate", "target": original, "as": "copy"},
                *[dict(step, target=copy) for step in steps],
                {"op": "read_mesh_attributes", "targets": [original, copy]}]
        r = call(body=recipe("apply", plan, base))
        assert r["ok"], r.get("error")
        defs = r["results"][-1]["definitions"]
        assert defs[0] == initial["results"][0]["definitions"][0]
        assert defs[1]["face_count"] > 2 and defs[1]["attributes"]["edges"]
        undo = call(body=recipe("undo", base=r["revision"]))
        assert undo["ok"] and call(body=recipe("query", query))["results"] == initial["results"]
    uid = original["id"]
    if tag == "wire":
        execute_cli([cli, "run", "--plugin", guest(), "--command", FILL, "--open", src,
                     "--output", flat], plugin_fill([uid], "apply"))
        assert (native_query(cli, flat, query)[0]["definitions"][0]["attributes"]
                == initial["results"][0]["definitions"][0]["attributes"])
    execute_cli([cli, "run", "--plugin", wall, "--command", LIFT,
                 "--open", flat if tag == "wire" else src, "--output", raised],
                {"action": "apply", "arguments": {"ids": [uid], "height_mm": 250}})
    execute_cli([cli, "run", "--open", src, "--output", direct], recipe("apply", steps))
    assert direct.read_bytes() == raised.read_bytes()


def test_guest_fills_and_pulls_a_painted_wire_down_in_one_revision(document, tmp_path):
    cli, wall = binaries()
    (target,), query = painted(document, "wire")
    query.append({"op": "inspect", "target": target})
    src, direct, plugin = (tmp_path / name for name in ("中庭线框.fm", "直接.fm", "插件.fm"))
    igz.save_scene(document.scene, src)
    uid = target["id"]
    args = {"ids": [uid], "height_mm": 250, "reverse": True, "fill_first": True}
    flags = ["--open", src, "--plugin", wall]
    with connect(*flags) as call:
        old = call(body=recipe("query", query))
        denied = call(LIFT, {"action": "apply", "base": old["revision"], "arguments": args})
        assert denied["error"]["code"] == "permission"
        assert call(body=recipe("query", query)) == old
    with connect(*flags, "--allow-modeling", "--allow-save", "--output", plugin) as call:
        initial = call(body=recipe("query", query))
        request = {"base": initial["revision"], "arguments": args}
        preview = call(LIFT, dict(request, action="preview"))
        assert preview["ok"] and not preview["events"]
        assert call(body=recipe("query", query)) == initial
        result = call(LIFT, dict(request, action="apply"))
        assert result["ok"] and result["results"] == preview["results"]
        event, = result["events"]
        assert event["changes"]["updated"] == [uid]
        assert {"geometry", "placements"}.issubset(event["changes"]["topics"])
        after = call(body=recipe("query", query))
        assert after["results"][-1]["topology"]["volume_m3"] == pytest.approx(5.0)
        undo = call(body=recipe("undo", base=result["revision"]))
        assert undo["ok"] and call(body=recipe("query", query))["results"] == initial["results"]
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert redo["ok"] and call(body=recipe("query", query))["results"] == after["results"]
        assert call("save_document", {"base": redo["revision"]})["saved"]
    steps = [{"op": "fill_profile", "target": target},
             {"op": "extrude", "target": target, "height": 250, "reverse": True}]
    execute_cli([cli, "run", "--open", src, "--output", direct], recipe("apply", steps))
    assert direct.read_bytes() == plugin.read_bytes()


def test_expanded_side_paint_counts_against_the_shared_recipe_budget(document, tmp_path):
    from core.materials import Material
    from tests.test_formo_model_api import _openings

    assert apply(document, _openings(8, 4)[:1])["ok"]
    group, = document.scene.groups
    assert len(group.mesh.edges) == 132
    color = Material("金" * 120, (.25, .5, .75))
    document.scene.materials[color.name] = color
    group.mesh.faces[0].attrs.update(color.face_attrs())
    src = tmp_path / "多天井.fm"
    igz.save_scene(document.scene, src)
    steps = []
    for i in range(20):
        name = f"copy{i}"
        steps.extend([{"op": "duplicate", "target": {"id": group.uid}, "as": name},
                      {"op": "extrude", "target": {"ref": name}, "height": 250}])
    with connect("--open", src, "--allow-modeling") as call:
        initial = call(body=recipe("query", [{"op": "list"}]))
        base = initial["revision"]
        # 864 bytes per face, including 132 sides and two caps, plus
        # the original paint row on each independent copy.
        ok = call(body=recipe("preview", steps[:34], base))
        assert ok["ok"] and not ok["events"]
        fail = call(body=recipe("apply", steps, base))
        assert fail["error"]["code"] == "limit" and fail["error"]["step"] == 35
        assert not fail["results"] and not fail["events"]
        assert call(body=recipe("query", [{"op": "list"}])) == initial

def test_copying_a_wire_and_submitting_new_points_use_distinct_budgets(document, tmp_path):
    from core.materials import Material

    # 128 collinear user divisions per side. 16 independent inputs
    # exhaust the point budget, 17 copies consume 17 * (512 + 512).
    sides = [(0, 0, 1, 0), (128, 0, 0, 1), (128, 128, -1, 0), (0, 128, 0, -1)]
    points = [[(x + dx * i) * 100, (y + dy * i) * 100, 0]
              for x, y, dx, dy in sides for i in range(128)]
    wire = {"op": "linework", "points": points, "edges": [[i, (i + 1) % 512] for i in range(512)]}
    assert apply(document, [wire])["ok"]
    group, = document.scene.groups
    color = Material("轮廓", (.25, .5, .75))
    document.scene.materials[color.name] = color
    group.mesh.edges[0].material = color.face_attrs()
    src = tmp_path / "分段.fm"
    igz.save_scene(document.scene, src)
    copies = []
    for i in range(17):
        copies.extend([{"op": "duplicate", "target": {"id": group.uid}, "as": f"c{i}"},
                       {"op": "fill_profile", "target": {"ref": f"c{i}"}}])
    with connect("--open", src, "--allow-modeling") as call:
        before = call(body=recipe("query", [{"op": "list"}]))
        base = before["revision"]
        assert call(body=recipe("preview", [wire] * 16, base))["ok"]
        over = call(body=recipe("apply", [wire] * 17, base))
        assert over["error"]["code"] == "limit" and over["error"]["step"] == 16
        assert call(body=recipe("query", [{"op": "list"}])) == before
        copied = call(body=recipe("apply", copies, base))
        assert copied["ok"] and len(copied["events"]) == 1, copied.get("error")
        ids = copied["events"][0]["changes"]["created"]
        assert len(ids) == 17
        lift = [{"op": "extrude", "target": {"id": uid}, "height": 250} for uid in ids]
        base = copied["revision"]
        assert call(body=recipe("preview", lift[:16], base))["ok"]
        over = call(body=recipe("apply", lift, base))
        assert over["error"]["code"] == "limit" and over["error"]["step"] == 16
        assert not over["events"] and not over["results"]
        assert call(body=recipe("undo", base=base))["ok"]
        assert call(body=recipe("query", [{"op": "list"}]))["results"] == before["results"]
