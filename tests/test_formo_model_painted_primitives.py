# SPDX-License-Identifier: GPL-3.0-or-later
"""Existing FM primitives with sparse material, visibility and layer data."""
import json

import pytest

from core.materials import Material
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_files import example, native_query
from tests.test_formo_native_save import connect

CASES = ["wall", "courtyard", "cylinder", "shared-columns", "rectangle", "floor", "linework"]


def painted(doc, tag, precise=True):
    steps = [{"op": "define_layer", "name": "边线"}, {"op": "define_layer", "name": "内饰"}]
    if tag == "rectangle":
        steps.extend(example("wall")[:1])
    elif tag == "wire":
        steps.extend(example("fill-profile")[:1])
    elif tag == "floor":
        steps.extend(example("courtyard")[:1])
    else:
        steps.extend(example(tag))
    if tag == "shared-columns":
        steps.append({"op": "mirror", "axis": "x", "target": {"ref": "b"}, "at": 1000})
    reply = apply(doc, steps)
    assert reply["ok"], reply.get("error")
    front = Material("浅陶", (.3, .5, .7) if precise else (76/255, 128/255, 178/255))
    back = Material("木纹色", (.2, .4, .125) if precise else (.2, .4, 32/255))
    for item in (front, back):
        doc.scene.materials[item.name] = item
    mesh = doc.scene.groups[0].mesh
    edge = next((e for e in mesh.edges if e.soft), mesh.edges[0])
    edge.layer = "边线"
    edge.material = front.face_attrs()
    if mesh.faces:
        mesh.faces[0].attrs.update(front.face_attrs(), layer="内饰", back=back.face_attrs())
        if len(mesh.faces) > 1:
            mesh.faces[1].attrs.update(back.face_attrs(), back=True)
            mesh.faces[-1].attrs.update(hidden=True)
    targets = [{"id": group.uid} for group in doc.scene.groups]
    return targets, [{"op": "read_mesh_attributes", "targets": targets},
                     {"op": "materials"}, {"op": "list"}]


def check_projection(live, native, precise):
    assert live["ok"]
    expected = json.loads(json.dumps(live["results"]))
    attrs = expected[0]["definitions"][0]["attributes"]
    assert attrs["edges"][0]["layer"] == "边线"
    if precise:
        # The legacy service rebuilds stamps from byte channels. It must
        # refuse to edit these rows. Native FM retains the precise colors.
        for row in attrs["edges"] + attrs.get("faces", []):
            if "material" in row:
                assert row.pop("protected") is True
    assert native == expected


@pytest.mark.parametrize("precise", [False, True])
@pytest.mark.parametrize("fmt", ["auto", "json"])
@pytest.mark.parametrize("tag", CASES)
def test_read_and_resave_without_flattening_painted_primitives(document, tmp_path, tag, fmt, precise):
    cli, _ = binaries()
    targets, query = painted(document, tag, precise)
    src, dst = tmp_path / "构件.fm", tmp_path / "另存.fm"
    igz.save_scene(document.scene, src, fmt=fmt)
    original = src.read_bytes()
    live = apply(document, query, action="query", access=False)
    initial = native_query(cli, src, query)
    check_projection(live, initial, precise)
    name = "保留边和面"
    rename = {"op": "rename", "target": targets[-1], "name": name}
    reply = execute_cli([cli, "run", "--open", src, "--output", dst], recipe("apply", [rename]))
    assert reply["ok"] and len(reply["events"]) == 1 and original == src.read_bytes()
    model = json.loads(original)
    model["scene"]["groups"][-1]["name"] = name
    assert json.loads(dst.read_bytes()) == model
    after = native_query(cli, dst, query)
    assert after[0]["definitions"] == initial[0]["definitions"]
    assert [i["handle"] for i in after[0]["instances"]] == [i["handle"] for i in initial[0]["instances"]]
    reopened = Document(dst)
    try:
        actual = apply(reopened, query, action="query", access=False)
        check_projection(actual, after, precise)
        assert all(g.mesh is reopened.scene.groups[0].mesh for g in reopened.scene.groups)
    finally:
        reopened.close()


@pytest.mark.parametrize("tag", ["wall", "courtyard", "cylinder", "shared-columns"])
def test_change_height_preserves_painted_elements_and_respects_their_layers(document, tmp_path, tag):
    cli, _ = binaries()
    targets, query = painted(document, tag)
    src, dst = tmp_path / "原件.fm", tmp_path / "升高.fm"
    igz.save_scene(document.scene, src)
    original = src.read_bytes()
    resize = {"op": "set_height", "target": targets[0], "height": 3750}
    if len(targets) > 1:
        resize.update(op="set_component_height", expected=len(targets), target=targets[1])
    with connect("--open", src, "--allow-modeling", "--allow-save", "--output", dst) as call:
        initial = call(body=recipe("query", query))
        base = initial["revision"]
        assert initial["ok"]
        for lock in [{"name": "边线", "locked": True}, {"name": "内饰", "visible": False}]:
            for preceding in ([], [dict(resize, height=3500)]):
                blocked = [*preceding, {"op": "set_layer_state", **lock}, resize]
                failed = call(body=recipe("apply", blocked, base))
                assert failed["error"]["code"] == "layer" and not failed["events"]
                assert call(body=recipe("query", query)) == initial
        steps = [resize, *query]
        dry = call(body=recipe("preview", steps, base))
        assert dry["ok"] and not dry["events"] and call(body=recipe("query", query)) == initial
        changed = call(body=recipe("apply", steps, base))
        assert changed["ok"] and changed["results"] == dry["results"]
        assert len(changed["events"]) == 1
        assert changed["events"][0]["changes"]["updated"] == [t["id"] for t in targets]
        assert changed["results"][1]["definitions"] == initial["results"][0]["definitions"]
        assert changed["results"][1]["instances"] != initial["results"][0]["instances"]
        undo = call(body=recipe("undo", base=changed["revision"]))
        assert call(body=recipe("query", query))["results"] == initial["results"]
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert src.read_bytes() == original
    assert native_query(cli, dst, query) == changed["results"][1:]
    # Every coordinate, edge and face stamp must stay identical apart from
    # top Z and the height in the analytic cylinder source.
    expected = json.loads(original)
    for group in expected["scene"]["groups"]:
        if "ext" in group:
            group["ext"]["formo.cylinder.v1"]["height"] = 3.75
    proto, = expected["scene"]["protos"]
    points = [edge[k] for edge in proto["edges"] for k in ("a", "b")]
    for face in proto["faces"]:
        points.extend(face["vertices"])
        for hole in face.get("holes", []):
            points.extend(hole)
    for point in points:
        if point[2]:
            point[2] = 3.75
    assert json.loads(dst.read_bytes()) == expected


def test_painted_nonplanar_wire_rejected_even_on_a_copy(document, tmp_path):
    targets, query = painted(document, "linework")
    src = tmp_path / "带属性轮廓.fm"
    igz.save_scene(document.scene, src)
    op = {"op": "fill_profile"}
    with connect("--open", src, "--allow-modeling") as call:
        initial = call(body=recipe("query", query))
        for steps in [
                [dict(op, target=targets[0])],
                [{"op": "duplicate", "target": targets[0], "as": "copy"}, dict(op, target={"ref": "copy"})]]:
            failed = call(body=recipe("apply", steps, initial["revision"]))
            assert failed["error"]["code"] == "not_wire" and not failed["events"]
            assert call(body=recipe("query", query)) == initial
