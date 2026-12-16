# SPDX-License-Identifier: GPL-3.0-or-later
"""Set the current local height without changing identity or the original footprint."""
import json

import pytest

from core import lazy_mesh
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import (_cylinder, _openings, _step, apply, binaries,
                                        document, execute_cli, recipe)  # noqa: F401
from tests.test_formo_model_axes import rotate
from tests.test_formo_model_edges import read
from tests.test_formo_model_linework import EXAMPLES, as_json
from tests.test_formo_model_mirror import mirror
from tests.test_formo_native_save import connect

BOX = {"op": "box", "as": "b", "size": [1200, 500, 2000]}
TOOL = "formo.example.set_heights"
TAG = "formo.cylinder.v1"


def change(t, height=3250):
    return {"op": "set_height", "target": t, "height": height}


def inspect(t):
    return [{"op": op, "target": t} for op in ("measure", "inspect")]


def curves(mesh):
    plan = lazy_mesh.plan_of(mesh)
    return ((plan.curve, plan.soft.tolist()) if plan is not None else
            ([e.curve for e in mesh.edges], [e.soft for e in mesh.edges]))


def fixture(tag):
    if tag == "box":
        return [BOX]
    if tag == "slab":
        return json.loads((EXAMPLES / "courtyard.json").read_bytes())["steps"][:2]
    if tag == "gallery":
        return _openings(8, 4)[:2]
    return [_cylinder(int(tag))]


@pytest.mark.parametrize("kind", ["box", "slab", "gallery", "3", "36", "255", "256", "768", "2048"])
@pytest.mark.parametrize("tilt", [False, True])
def test_existing_height_keeps_placement_rings_rims_and_stable_ids(document, tmp_path, kind, tilt):
    cli, guest = binaries()
    doc = document
    shape = fixture(kind)
    alias = {"ref": shape[0]["as"]}
    make = [{"op": "define_layer", "name": "结构"}, {"op": "activate_layer", "name": "结构"},
            {"op": "define_material", "name": "石灰", "rgb": [188, 155, 80]},
            *shape, {"op": "paint", "target": alias, "material": "石灰"}]
    if tilt:
        make.extend([rotate(alias, "x", 90), mirror(alias, "z")])
    made = apply(doc, make)
    assert made["ok"], made.get("error")
    uid, = made["events"][0]["changes"]["created"]
    group, = doc.scene.groups
    doc.scene.select([group])
    start = group.mesh, group.material, group.ext, group.xform
    planned = lazy_mesh.plan_of(group.mesh) is not None
    roles = curves(group.mesh)
    src, written, live = [tmp_path / (name+".fm") for name in ("base", "edited", "live")]
    igz.save_scene(doc.scene, src)
    t = {"id": uid}
    query = [*inspect(t), read(t, 0, 18)]
    if kind.isdigit():
        query.append(_step(t, "analytic_cylinder"))
    before = apply(doc, query, action="query")
    assert before["ok"], before.get("error")
    old_volume = before["results"][1]["topology"]["volume_m3"]
    steps = [*query[:3], change(t), *query]
    rev = doc.revision
    dry = apply(doc, steps, action="preview", access=False)
    assert dry["ok"], dry.get("error")
    assert not dry["events"] and doc.revision == rev and group.mesh is start[0]
    assert apply(doc, steps, action="validate", access=False)["ok"]
    assert apply(doc, steps, access=False)["error"]["code"] == "permission"
    assert apply(doc, steps, action="query")["error"]["code"] == "read_only"
    result = apply(doc, steps)
    assert result["ok"] and result["results"] == dry["results"], result.get("error")
    assert result["events"][0]["changes"]["updated"] == [uid]
    assert result["results"][:3] == before["results"][:3]
    actual = as_json(result["results"][4:])
    topology = actual[1]["topology"]
    assert topology["watertight"]
    old_height = 250 if kind in {"slab", "gallery"} else 2000
    assert topology["volume_m3"] == pytest.approx(old_volume * 3250 / old_height)
    assert group.uid == uid and doc.scene.selection == {group}
    assert group.xform is start[3] and group.material is start[1] and group.layer == "结构"
    assert group.mesh is not start[0] and (lazy_mesh.plan_of(group.mesh) is not None) is planned
    assert roles == curves(group.mesh)
    if kind.isdigit():
        assert group.ext[TAG] == dict(start[2][TAG], height=3.25)
        assert actual[-1]["faces"] == 3
    current = group.mesh, group.ext
    assert as_json(apply(doc, query, action="query")["results"]) == actual
    assert as_json(execute_cli([cli, "run", "--open", src], recipe("preview", steps))["results"]) == as_json(dry["results"])
    invocation = {"action": "apply", "arguments": {"ids": [uid], "height_mm": 3250}}
    other = execute_cli([cli, "run", "--open", src, "--output", written,
                         "--plugin", guest, "--command", TOOL], invocation)
    assert other["results"] == as_json(result["results"][3:6])
    igz.save_scene(doc.scene, live)
    assert json.loads(live.read_bytes()) == json.loads(written.read_bytes())
    assert execute_cli([cli, "run", "--open", live], recipe("query", query))["results"] == actual
    reopened = Document(written)
    try:
        assert as_json(apply(reopened, query, action="query")["results"]) == actual
        back = apply(reopened, [change(t, old_height), *query])
        assert back["ok"], back.get("error")
        assert as_json(back["results"][1:]) == as_json(before["results"])
    finally:
        reopened.close()
    assert apply(doc, [], action="undo")["ok"]
    assert group.mesh is start[0] and group.ext is start[2] and group.material is start[1]
    assert apply(doc, [], action="redo")["ok"]
    assert group.mesh is current[0] and group.ext is current[1]


@pytest.mark.parametrize("issue", [
    "flat", "wire", "shared", "aliased", "locked", "child", "extra", "loose", "hidden", "material",
    "face", "interior", "layer", "soft", "curve", "endpoint", "direction", "stale", "rim", "skew",
])
def test_invalid_second_object_rolls_back_the_entire_height_batch(document, issue):
    from core.group import Group
    from PySide6.QtGui import QVector3D

    shape = _cylinder(12)
    if issue == "flat":
        shape = {"op": "rectangle", "size": [700, 600]}
    if issue == "wire":
        shape = {"op": "linework", "points": [[0, 0, 0], [1000, 0, 0]]}
    doc = document
    first, uid = apply(doc, [BOX, shape])["events"][0]["changes"]["created"]
    a, b = doc.scene.groups
    target = {"id": uid}
    code = "not_prism"
    if issue == "shared":
        assert apply(doc, [{"op": "make_component", "target": target}])["ok"]
        code = "shared_geometry"
    if issue == "aliased":
        doc.scene.groups.append(Group(mesh=b.mesh, name="also shared"))
    if issue == "locked":
        b.locked = True
        code = "locked"
    if issue == "child":
        b.children.append(Group())
    if issue == "extra":
        b.ext["another"] = {"keep": True}
    if issue == "loose":
        b.mesh.add_edge(QVector3D(), QVector3D(12, 42, 56))
    if issue == "hidden":
        b.mesh.edges[0].hidden = True
    if issue == "material":
        b.mesh.edges[0].material = {"mat": "面漆"}
    if issue == "face":
        b.mesh.faces[0].attrs["mat"] = "铝"
    if issue == "interior":
        b.mesh.faces[0].interior = True
    if issue == "layer":
        b.mesh.edges[0].layer = "边"
    if issue == "soft":
        b.mesh.edges[2].soft = False
    if issue == "curve":
        b.mesh.edges[0].curve = None
    if issue == "direction":
        edge = b.mesh.edges[0]
        edge.v0, edge.v1 = edge.v1, edge.v0
    if issue == "endpoint":
        b.mesh.faces[0].loop.reverse()
    if issue == "stale":
        b.ext[TAG]["height"] += 1.
    if issue == "rim":
        b.mesh.edges[0].curve = b.mesh.edges[1].curve
    if issue == "skew":
        b.mesh.vertices[0].position.setZ(0.5)
    before = doc.revision, doc.history.state, a.mesh, b.mesh, json.dumps(b.ext)
    result = apply(doc, [change({"id": first}), {"op": "define_layer", "name": "临时"}, change(target)])
    assert not result["ok"] and result["error"]["code"] == code, result.get("error")
    assert result["error"]["step"] == 2 and not result["events"] and not result["results"]
    assert (doc.revision, doc.history.state, a.mesh, b.mesh, json.dumps(b.ext)) == before
    assert doc.scene.layer("临时") is None


def test_height_commit_failure_restores_analytic_source_and_redo(document, monkeypatch):
    doc = document
    uid, = apply(doc, [_cylinder()])["events"][0]["changes"]["created"]
    t, group = {"id": uid}, doc.scene.groups[0]
    initial, source = group.mesh, group.ext
    assert apply(doc, [change(t)])["ok"]
    redo, next_tag = group.mesh, group.ext
    assert doc.history.undo() and group.mesh is initial and group.ext is source
    rev = doc.revision
    seen = []
    rebind = doc.history._rebind_dimensions

    def interrupt():
        rebind()
        seen.append(group.ext[TAG]["height"])
        raise ValueError("Fail after replacement")

    with monkeypatch.context() as m:
        m.setattr(doc.history, "_rebind_dimensions", interrupt)
        assert apply(doc, [change(t, 4500)])["error"]["code"] == "commit"
    assert seen[0] == 4.5
    assert doc.revision == rev and group.mesh is initial and group.ext is source
    assert doc.history.redo() and group.mesh is redo and group.ext is next_tag
    assert apply(doc, [_step(t, "analytic_cylinder")], action="query")["ok"]


def test_promote_after_height_publishes_one_source_and_new_instances(document, tmp_path):
    cli, _ = binaries()
    doc = document
    uid, = apply(doc, [_cylinder(768)])["events"][0]["changes"]["created"]
    t = {"id": uid}
    steps = [change(t, 1200), change(t, 4500), {"op": "make_component", "target": t},
             {"op": "instance", "target": t, "as": "sibling", "origin": [200, 500, 700]},
             {"op": "instance", "target": {"ref": "sibling"}, "origin": [300, 500, 700]}]
    made = apply(doc, steps)
    assert made["ok"], made.get("error")
    a, b, c = doc.scene.groups
    assert a.mesh is b.mesh is c.mesh
    assert a.ext == b.ext == c.ext and a.ext[TAG]["height"] == 4.5
    assert a.ext[TAG] is not b.ext[TAG] and b.ext[TAG] is not c.ext[TAG]
    path = tmp_path / "family.fm"
    igz.save_scene(doc.scene, path)
    saved = json.loads(path.read_bytes())["scene"]
    assert len(saved["protos"]) == 1
    step = _step({"id": c.uid}, "analytic_cylinder")
    assert execute_cli([cli, "run", "--open", path], recipe("query", [step]))["ok"]
    assert doc.history.undo() and a.ext[TAG]["height"] == 2 and doc.scene.groups == [a]
    assert doc.history.redo() and doc.scene.groups == [a, b, c]
    assert a.ext[TAG]["height"] == 4.5 and a.mesh is b.mesh is c.mesh


def test_height_plugin_and_direct_calls_share_snapshot_revision_and_replay(tmp_path):
    cli, guest = binaries()
    out = tmp_path / "batch.fm"
    with connect("--plugin", guest, "--allow-modeling", "--allow-save", "--output", out) as call:
        tools = call(method="tools/list")["tools"]
        tool, = [spec for spec in tools if spec["name"] == TOOL]
        assert "apply" in tool["inputSchema"]["properties"]["action"]["enum"]
        revision = call(body=recipe("query"))["revision"]
        made = call(body=recipe("apply", [BOX, _cylinder(768)], revision))
        ids = made["events"][0]["changes"]["created"]
        steps = [s for uid in ids for s in [change({"id": uid}), *inspect({"id": uid})]]
        base = made["revision"]
        args = {"base": base, "action": "apply", "arguments": {"ids": ids, "height_mm": 3250}}
        start = call(body=recipe("query", [s for s in steps if s["op"] != "set_height"]))
        preview = call(body=recipe("preview", steps, base))
        for bad in [[], [ids[0]] * 2, [ids[0], "missing"]]:
            failed = call(TOOL, dict(args, arguments=dict(args["arguments"], ids=bad)))
            assert not failed["ok"] and failed["revision"] == base
            assert not failed["events"] and not failed["results"]
        result = call(TOOL, args)
        assert result["ok"] and result["results"] == preview["results"]
        assert result["events"][0]["changes"]["updated"] == ids
        assert call(TOOL, args)["error"]["code"] == "conflict"
        undo = call(body=recipe("undo", base=result["revision"]))
        query = [s for s in steps if s["op"] != "set_height"]
        assert call(body=recipe("query", query))["results"] == start["results"]
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert redo["events"][0]["changes"] == result["events"][0]["changes"]
        after = call(body=recipe("query", query))["results"]
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert execute_cli([cli, "run", "--open", out], recipe("query", query))["results"] == after
    with connect("--plugin", guest, "--open", out) as call:
        rev = call(body=recipe("query"))["revision"]
        assert call(TOOL, dict(args, base=rev))["error"]["code"] == "permission"
        assert call(body=recipe("apply", steps, rev))["error"]["code"] == "permission"
        assert call(body=recipe("query", query))["results"] == after


def test_height_same_batch_with_filled_wire_and_queries(document):
    steps = json.loads((EXAMPLES / "resize-height.json").read_bytes())["steps"]
    cli, _ = binaries()
    reply = execute_cli([cli, "run"], recipe("preview", steps))
    live = apply(document, steps, action="preview", access=False)
    assert live["ok"] and as_json(live["results"]) == reply["results"]
    first, last = (v["topology"]["volume_m3"] for v in live["results"] if "topology" in v)
    assert first == pytest.approx(1.65) and last == pytest.approx(3.3)
    wire = json.loads((EXAMPLES / "fill-profile.json").read_bytes())["steps"]
    target = wire[1]["target"]
    item = apply(document, [*wire, change(target, 750), *inspect(target)])
    assert item["ok"] and item["results"][-1]["topology"]["volume_m3"] == pytest.approx(15)
    assert len(item["events"]) == 1 and document.history.undo() and not document.scene.groups
