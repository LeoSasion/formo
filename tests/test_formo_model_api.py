# SPDX-License-Identifier: GPL-3.0-or-later
"""The same Rust transaction through live groups, HTTP, MCP, CLI and a WASM guest."""
import json
import os
from pathlib import Path
import subprocess

import pytest

from core import _native, layers
from core.orient import is_closed, signed_volume
from formats import igz
from scripts.formo_workbench import Document
from scripts import workbench_model_api as model
from tests.test_formo_workbench import request_workbench  # noqa: F401


WALL = [
    {"op": "rectangle", "as": "wall", "name": "Wall", "size": [4000, 200]},
    {"op": "extrude", "target": {"ref": "wall"}, "height": 3000},
    {"op": "measure", "target": {"ref": "wall"}},
]
GUEST = {"length_mm": 4000, "thickness_mm": 200, "height_mm": 3000}
COLOR = [{"op": "define_material", "name": "砖红", "rgb": [188, 73, 52]},
         {"op": "paint", "target": {"ref": "wall"}, "material": "砖红"}]


def recipe(action, steps=(), base=None):
    body = {"version": 1, "action": action, "unit": "mm", "steps": list(steps)}
    if base is not None:
        body["base"] = base
    return body


def apply(doc, steps, *, action="apply", access=True, owner=None):
    reply = model.execute(doc, recipe(action, steps, doc.revision), allow_edit=access, owner=owner)
    assert reply["revision"] == doc.revision
    return reply


@pytest.fixture
def document():
    doc = Document()
    try:
        yield doc
    finally:
        doc.close()


def test_live_model_history_survives_reload_and_preserves_face_paint(document, tmp_path):
    doc = document
    scene = doc.scene
    scene.layers.append(layers.Layer("南侧"))
    scene.active_layer = "南侧"
    assert apply(doc, WALL + COLOR, action="validate", access=False)["results"] == []
    dry = apply(doc, WALL + COLOR, action="preview", access=False)
    assert dry["ok"] and not dry["events"] and not scene.groups
    assert not doc.history.undo_stack and not scene.materials and doc.api_generation == 0
    assert apply(doc, WALL + COLOR, access=False)["error"]["code"] == "permission"
    result = apply(doc, WALL + COLOR)
    assert result["ok"] and len(result["events"]) == 1
    group, = scene.groups
    uid = result["events"][0]["changes"]["created"][0]
    assert group.uid == uid and group.layer == "南侧" and group.material["mat"] == "砖红"
    assert is_closed(group.mesh) and signed_volume(group.mesh) == pytest.approx(2.4)
    assert len(doc.history.undo_stack) == 1
    original = group.mesh
    assert apply(doc, [], action="undo")["ok"]
    assert not scene.groups and not scene.materials and len(doc.history.redo_stack) == 1
    assert apply(doc, [], action="redo")["ok"]
    assert scene.groups[0] is group and group.mesh is original
    group.mesh.faces[0].attrs["color"] = [0.2, 0.3, 0.4]
    target = {"id": uid}
    edit = [{"op": "translate", "target": target, "delta": [500, 0, -250]},
            {"op": "rename", "target": target, "name": "南墙"},
            {"op": "paint", "target": target, "material": "砖红"},
            {"op": "measure", "target": target}]
    changed = apply(doc, edit)
    assert changed["events"][0]["changes"]["updated"] == [uid]
    assert list(changed["results"][-1]["geometry"]["bounds"][0]) == [0.5, 0, -0.25]
    assert group.name == "南墙" and group.mesh is original
    assert group.mesh.faces[0].attrs["color"] == [0.2, 0.3, 0.4]
    assert doc.history.undo()
    assert group.name == "Wall" and group.xform.isIdentity()
    assert doc.history.redo()
    dest = tmp_path / "model.fm"
    igz.save_scene(scene, dest)
    other = Document(dest)
    try:
        assert other.scene.document_id != scene.document_id
        assert other.scene.groups[0].layer == "南侧"
        result = apply(other, [{"op": "get", "target": target}, edit[-1]], action="query")
        assert result["results"][0]["object"]["name"] == "南墙"
        assert result["results"][0]["object"]["material"] == "砖红"
        assert result["results"][1] == changed["results"][-1]
        assert model.execute(other, recipe("apply", edit, doc.revision),
                             allow_edit=True)["error"]["code"] == "conflict"
    finally:
        other.close()


def test_live_model_rolls_back_errors_including_after_projection(document, monkeypatch):
    doc = document
    group_id = apply(doc, WALL)["events"][0]["changes"]["created"][0]
    first, = doc.scene.groups
    doc.scene.select([first])
    assert apply(doc, WALL)["ok"]
    assert apply(doc, [], action="undo")["ok"]
    state = doc.revision, doc.history.state, doc.scene.version
    stacks = doc.history.undo_stack[:], doc.history.redo_stack[:]
    edit = [{"op": "rename", "target": {"id": group_id}, "name": "临时"}] + WALL + COLOR
    bad = edit + [{"op": "get", "target": {"ref": "absent"}}]
    failure = apply(doc, bad)
    assert failure["error"]["step"] == len(bad) - 1
    assert not failure["results"] and not failure["events"]
    assert state == (doc.revision, doc.history.state, doc.scene.version)

    # An actual late failure in the host handoff after all writes and
    # history bookkeeping. This tests rollback, not API override support.
    with monkeypatch.context() as patch:
        original = doc.history._rebind_dimensions

        def fail_after_apply():
            original()
            assert len(doc.scene.groups) == 2 and "砖红" in doc.scene.materials
            raise ValueError("late history failure")

        patch.setattr(doc.history, "_rebind_dimensions", fail_after_apply)
        assert apply(doc, edit)["error"]["code"] == "commit"
    assert state == (doc.revision, doc.history.state, doc.scene.version)
    assert stacks == (doc.history.undo_stack, doc.history.redo_stack)
    assert doc.scene.groups == [first] and first.name == "Wall" and not doc.scene.materials
    assert doc.scene.selection == {first}
    assert apply(doc, [], action="redo")["ok"]


def test_live_permissions_and_interleaved_history(document):
    doc = document
    uid = apply(doc, WALL, owner="a")["events"][0]["changes"]["created"][0]
    group, = doc.scene.groups
    group.locked = True
    assert apply(doc, [{"op": "rename", "name": "bad", "target": {"id": uid}}])["error"]["code"] == "locked"
    group.locked = False
    assert apply(doc, [], action="undo", owner="b")["error"]["code"] == "history"
    doc.command({"op": "layer_add", "name": "Inside"})
    assert apply(doc, [], action="undo", owner="a")["error"]["code"] == "history"
    assert doc.scene.layer("Inside") is not None
    assert doc.history.undo()
    doc.scene.begin_group_edit(group)
    try:
        assert apply(doc, WALL)["error"]["code"] == "edit_context"
    finally:
        doc.scene.end_group_edit()


def test_http_and_mcp_share_revision_and_scoped_transactions(request_workbench):
    request = request_workbench
    desktop = {"X-Formo-Client": "desktop"}
    doc = request("/api/session?sync=1", {"kind": "new"}, **desktop)
    route = "/api/session/" + doc["session"]
    endpoint = route + "/model"
    control = route + "/workbench-bridge"
    bridge = request(control, {"action": "start"}, **desktop)
    assert request(route + "/model-schema", **desktop) == _native.require().model_schema()

    def agent(body):
        return request("/api/workbench-mcp", {"tool": "formo_model", "arguments": body},
                       Authorization="Bearer " + bridge["token"])

    revision = doc["revision"]
    assert request(endpoint, recipe("query"), **desktop)["revision"] == revision
    assert agent(recipe("apply", WALL, revision))["error"]["code"] == "permission"
    assert agent(recipe("preview", WALL))["results"] == request(endpoint, recipe("preview", WALL), **desktop)["results"]
    settings = {"action": "poll", "allow_modeling": True, "can_model": True}
    request(control, settings, **desktop)
    result = agent(recipe("apply", WALL, revision))
    assert result["ok"]
    current = result["revision"]
    assert agent(recipe("apply", WALL, revision))["error"]["code"] == "conflict"
    changed = request(control, {**settings, "revision": revision}, **desktop)
    assert changed["refresh"] == current
    state = request(route + "?sync=1", **desktop)
    assert state["revision"] == current and state["can_undo"]
    uid = result["events"][0]["changes"]["created"][0]
    assert any(obj["id"] == uid for obj in state["objects"])
    observed = request(endpoint, recipe("query", [{"op": "measure", "target": {"id": uid}}]), **desktop)
    assert observed["results"][0] == result["results"][2]
    assert not request(control, {**settings, "revision": current}, **desktop)["refresh"]
    undo = agent(recipe("undo", base=current))
    assert undo["events"][0]["changes"]["removed"] == [uid]
    redo = agent(recipe("redo", base=undo["revision"]))
    assert redo["events"][0]["changes"]["created"] == [uid]
    from_workbench = request(endpoint, recipe("apply", WALL, redo["revision"]), **desktop)
    assert agent(recipe("undo", base=from_workbench["revision"]))["error"]["code"] == "history"
    request(control, {**settings, "allow_modeling": False}, **desktop)
    assert agent(recipe("apply", WALL, from_workbench["revision"]))["error"]["code"] == "permission"


def binaries():
    cli, guest = os.environ.get("FORMO_CLI"), os.environ.get("FORMO_WALL_WASM")
    if not cli or not guest:
        pytest.skip("Build the native CLI and WASM example and set FORMO_CLI and FORMO_WALL_WASM")
    assert Path(cli).is_file() and Path(guest).is_file()
    return cli, guest


def execute_cli(cmd, body, **options):
    reply = subprocess.run(cmd, input=json.dumps(body).encode(), capture_output=True, timeout=30, **options)
    assert reply.returncode == 0, reply.stderr.decode(errors="replace")
    return json.loads(reply.stdout)


def comparable(reply):
    # IDs are deliberately fresh across independent documents. All occurrences
    # within one response must resolve to one real object.
    assert reply["ok"] and len(reply["events"]) == 1
    uid, = reply["events"][0]["changes"]["created"]
    assert [r["object"]["id"] if "object" in r else r["id"] for r in reply["results"]] == [uid] * 3
    return json.loads(json.dumps(reply["results"]).replace(uid, "<stable>"))


def test_cli_guest_mcp_and_live_geometry_match(document, tmp_path):
    cli, wall = binaries()
    direct = execute_cli([cli, "run"], recipe("apply", WALL))
    dest = tmp_path / "native.fm"
    args = [cli, "run", "--plugin", wall, "--command", "formo.example.wall", "--output", str(dest)]
    guest = execute_cli(args, {"action": "apply", "arguments": GUEST})
    blocked = subprocess.run(args, input=b'{"action":"apply","arguments":{}}',
                             capture_output=True, timeout=20)
    assert blocked.returncode == 1
    assert json.loads(blocked.stdout)["error"]["code"] == "plugin_arguments"
    original = dest.read_bytes()
    blocked = subprocess.run(args, input=json.dumps({"action": "apply", "arguments": GUEST}).encode(),
                             capture_output=True, timeout=20)
    assert blocked.returncode != 0 and dest.read_bytes() == original
    live = apply(document, WALL)
    assert comparable(direct) == comparable(guest) == comparable(live)
    reopened = Document(dest)
    try:
        uid = guest["events"][0]["changes"]["created"][0]
        observed = apply(reopened, [{"op": "measure", "target": {"id": uid}}], action="query")
        assert json.loads(json.dumps(observed["results"])) == [guest["results"][2]]
        assert signed_volume(reopened.scene.groups[0].mesh) == signed_volume(document.scene.groups[0].mesh)
    finally:
        reopened.close()

    for grants in ([], ["--allow-modeling"]):
        with subprocess.Popen([cli, "mcp", "--plugin", wall, *grants],
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
            def call(name, arguments):
                msg = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                       "params": {"name": name, "arguments": arguments}}
                proc.stdin.write((json.dumps(msg) + "\n").encode())
                proc.stdin.flush()
                return json.loads(proc.stdout.readline())["result"]["structuredContent"]

            try:
                info = call("formo_model", recipe("query"))
                req = {"action": "apply", "base": info["revision"], "arguments": GUEST}
                result = call("formo.example.wall", req)
                if not grants:
                    assert result["error"]["code"] == "permission"
                    assert call("formo_model", recipe("query")) == info
                    continue
                assert comparable(result) == comparable(direct)
                assert call("formo.example.wall", req)["error"]["code"] == "conflict"
                undo = call("formo_model", recipe("undo", base=result["revision"]))
                failed = call("formo_model", recipe("apply", WALL + [
                    {"op": "rename", "name": "bad", "target": {"ref": "x"}}], undo["revision"]))
                assert failed["error"]["code"] == "unknown_ref"
                redo = call("formo_model", recipe("redo", base=undo["revision"]))
                assert redo["events"][0]["changes"] == result["events"][0]["changes"]
            finally:
                proc.stdin.close()
                assert proc.wait(10) == 0


def test_live_cli_plugin_and_legacy_stdio_transport_share_one_model(request_workbench):
    cli, wall = binaries()
    request = request_workbench
    desktop = {"X-Formo-Client": "desktop"}
    state = request("/api/session?sync=1", {"kind": "new"}, **desktop)
    route = "/api/session/" + state["session"]
    control = route + "/workbench-bridge"
    bridge = request(control, {"action": "start", "allow_modeling": True, "can_model": True}, **desktop)
    env = {**os.environ, "FORMO_WORKBENCH_MCP_URL": request.base + "/api/workbench-mcp",
           "FORMO_WORKBENCH_MCP_TOKEN": bridge["token"]}
    result = execute_cli([cli, "run", "--workbench", "--plugin", wall, "--command", "formo.example.wall"],
                         {"action": "apply", "base": state["revision"], "arguments": GUEST}, env=env)
    uid = result["events"][0]["changes"]["created"][0]
    assert result["revision"] == request(route + "?sync=1", **desktop)["revision"]
    query = recipe("query", [{"op": "measure", "target": {"id": uid}}])
    messages = [{"jsonrpc": "2.0", "id": i, "method": "tools/call",
                 "params": {"name": "formo_model", "arguments": body}}
                for i, body in enumerate((query, recipe("undo", base=result["revision"])))]
    output = subprocess.run(bridge["command"], env=env,
                            input="".join(json.dumps(m) + "\n" for m in messages).encode(),
                            timeout=30, capture_output=True, check=True)
    measure, undo = [json.loads(line)["result"]["structuredContent"] for line in output.stdout.splitlines()]
    assert measure["results"] == [result["results"][2]]
    assert undo["events"][0]["changes"]["removed"] == [uid]
    assert not request(route + "?sync=1", **desktop)["objects"]
    request(control, {"action": "stop"}, **desktop)


def test_inspection_projects_each_live_object_once_and_never_replaces_it(document, monkeypatch):
    from PySide6.QtGui import QMatrix4x4
    from core.group import Group
    from tests.test_dense_cylinder import _circle, _push

    source = Document()
    try:
        _push(source, _circle(source, 768), 2.)
        group = Group(source.scene.mesh, name="Dense")
    finally:
        source.close()
    document.scene.groups.append(group)
    group.locked = True
    group.layer = "Existing"
    group.mesh.faces[0].attrs["mat"] = "Bronze"
    group.ifc = {"class": "IfcColumn"}
    before = group.mesh.capture_state()
    revision = document.revision
    called = []
    original = model._LiveScene.surface

    def counted(self, uid):
        called.append(uid)
        return original(self, uid)

    monkeypatch.setattr(model._LiveScene, "surface", counted)
    target = {"id": group.uid}
    steps = [{"op": "inspect", "target": target}, {"op": "features", "target": target},
             {"op": "section", "target": target, "z": 1000},
             {"op": "select_faces", "target": target, "by": "top"},
             {"op": "select_faces", "target": target, "by": "sides", "offset": 750, "limit": 20}]
    reply = apply(document, steps, action="query", access=False)
    assert reply["ok"] and not reply["events"] and reply["revision"] == revision
    topo, features, section, top, sides = reply["results"]
    assert called == [group.uid]
    assert topo["topology"]["volume_m3"] == pytest.approx(signed_volume(group.mesh))
    cyl, = features["cylinders"]
    assert cyl["faces"] == 768 and cyl["radius_m"] == pytest.approx(1)
    assert cyl["height_m"] == 2 and features["planar_regions"] == 2
    assert section["area_m2"] * 2 == pytest.approx(signed_volume(group.mesh))
    assert section["loops"] == top["total"] == 1
    assert sides["total"] == 768 and len(sides["items"]) == 18
    assert group.mesh.capture_state() == before and group.ifc == {"class": "IfcColumn"}
    assert group.layer == "Existing" and group.mesh.faces[0].attrs == {"mat": "Bronze"}
    assert not document.history.undo_stack
    group.xform = QMatrix4x4()
    group.xform.rotate(30, 1, 0, 0)
    assert apply(document, steps, action="query")["error"]["code"] == "placement"
    group.xform = None
    group.children.append(Group(name="Child"))
    assert apply(document, steps, action="query")["error"]["code"] == "placement"


def test_free_geometry_is_legal_and_failed_solid_query_is_atomic(document):
    from core.group import Group
    from PySide6.QtGui import QVector3D as V

    group = Group(name="Edges")
    m = group.mesh
    a, b, c = V(0, 0, 0), V(1, 0, 0), V(0, 1, 0)
    m.add_edge(a, b)
    document.scene.groups.append(group)
    target = {"id": group.uid}
    inspect = [{"op": "inspect", "target": target}]

    def topology():
        result, = apply(document, inspect, action="query", access=False)["results"]
        assert result["topology"]["volume_m3"] is None
        return result["topology"]

    assert topology()["loose_edges"] == 1
    m.add_face([a, b, c])
    assert topology()["boundary_edges"] == 3
    m.add_face([b, a, V(0, -1, 0)])
    m.add_face([a, b, V(0, 0, 1)])
    assert topology()["non_manifold_edges"] == 1
    state = m.capture_state(), document.revision
    failed = apply(document, WALL + COLOR + [{"op": "section", "target": target, "z": 1}])
    assert failed["error"] == {"code": "solid_required", "step": 5,
                               "message": failed["error"]["message"]}
    assert not failed["results"] and not failed["events"]
    assert not document.history.undo_stack and not document.scene.materials
    assert document.scene.groups == [group] and (m.capture_state(), document.revision) == state


def test_inspect_window_preserves_original_holes_and_deferred_geometry(document, monkeypatch, tmp_path):
    from core import solids
    from core.mesh import DeferredMesh
    from tests.test_solid_tools import _box, BLUE, RED

    wall = _box(0, 0, 0, 10, .2, 3, RED, "wall")
    opening = _box(3, -1, 1, 5, 1, 2, BLUE, "opening")
    cut, = solids.run(solids.SUBTRACT, [opening, wall])[1]
    document.scene.groups.append(cut)
    before = cut.mesh.capture_state()
    target = {"id": cut.uid}
    steps = [{"op": "inspect", "target": target}, {"op": "section", "z": 1500, "target": target},
             {"op": "select_faces", "target": target, "by": "front"}]
    result = apply(document, steps, action="query")["results"]
    topo, section, front = result
    assert topo["topology"]["volume_m3"] == pytest.approx(5.6)
    assert section["loops"] == 2 and section["area_m2"] == pytest.approx(1.6)
    assert front["total"] == 1
    face, = front["items"]
    assert face["holes"] == 1 and face["area_m2"] == pytest.approx(28)
    assert cut.mesh.capture_state() == before
    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
    monkeypatch.setattr(igz, "_BULK_MIN", 1)
    dest = tmp_path / "window.fm"
    igz.save_scene(document.scene, dest)
    from core.scene import Scene
    scene = Scene()
    igz.load_into(scene, dest)
    restored = scene.groups[0]
    assert type(restored.mesh) is DeferredMesh
    document.scene.groups[:] = [restored]
    assert apply(document, steps, action="query")["results"] == result
    assert type(restored.mesh) is DeferredMesh


def test_multiview_and_analytics_match_native_mcp_and_live(document):
    import base64
    import struct
    cli, _ = binaries()
    t = {"ref": "wall"}
    steps = WALL + [{"op": "inspect", "target": t}, {"op": "features", "target": t},
                    {"op": "section", "target": t, "z": 1500},
                    {"op": "select_faces", "target": t, "by": "top"},
                    {"op": "box", "as": "q", "size": [1000, 100, 3000], "origin": [4250, 0, 0]},
                    {"op": "clearance", "a": t, "b": {"ref": "q"}},
                    {"op": "render", "target": t, "size": 256}]
    params = recipe("preview", steps)
    result = execute_cli([cli, "run"], params)
    live = apply(document, steps, action="preview", access=False)
    assert result["ok"] and not result["events"] and not document.scene.groups
    assert json.loads(json.dumps(live["results"])) == result["results"]
    content = result["results"][-1]["png_base64"]
    png = base64.b64decode(content, validate=True)
    assert png.startswith(b"\x89PNG\r\n\x1a\n") and struct.unpack(">II", png[16:24]) == (256, 256)
    assert result["results"][-2]["gap_m"] == pytest.approx(.25)
    msg = {"jsonrpc": "2.0", "id": 2, "method": "tools/call",
           "params": {"name": "formo_model", "arguments": params}}
    rpc = execute_cli([cli, "mcp"], msg)["result"]
    text, image = rpc["content"]
    assert image == {"type": "image", "mimeType": "image/png", "data": content}
    result["results"][-1]["png_base64"] = ""
    assert content not in text["text"]
    assert json.loads(text["text"]) == rpc["structuredContent"]
    assert rpc["structuredContent"]["results"] == result["results"]


def _step(target, representation="planar"):
    return {"op": "export_step", "target": target, "representation": representation}


def _cylinder(segments=768):
    return {"op": "cylinder", "as": "round", "radius": 1000, "height": 2000,
            "origin": [2000, 3000, -1000], "segments": segments, "name": "圆柱"}


def _check_cylinder(group, segments):
    from collections import Counter
    mesh = group.mesh
    assert group.ext["formo.cylinder.v1"]["segments"] == segments
    assert len(mesh.vertices) == segments * 2 and len(mesh.edges) == segments * 3
    assert len(mesh.faces) == segments + 2
    assert is_closed(mesh)
    assert sorted(Counter(e.curve for e in mesh.edges if e.curve is not None).values()) == [segments] * 2
    assert sum(e.soft for e in mesh.edges) == segments
    assert all(e.soft == (e.curve is None) for e in mesh.edges)


def test_cylinder_is_a_single_edit_with_verified_source_and_preserved_rims(document, tmp_path):
    doc = document
    target = {"ref": "round"}
    steps = [_cylinder(), {"op": "measure", "target": target},
             _step(target, "analytic_cylinder")]
    preview = apply(doc, steps, action="preview", access=False)
    assert preview["ok"] and not doc.scene.groups
    reply = apply(doc, steps)
    assert reply["ok"], reply.get("error")
    group, = doc.scene.groups
    uid = group.uid
    _check_cylinder(group, 768)
    assert reply["results"][1]["geometry"]["faces"] == 770
    exported = reply["results"][-1]
    assert exported["id"] == uid and exported["faces"] == 3
    assert exported["text"] == preview["results"][-1]["text"]
    assert exported["volume_m3"] == pytest.approx(2 * 3.141592653589793)
    assert apply(doc, [], action="undo")["ok"] and not doc.scene.groups
    assert apply(doc, [], action="redo")["ok"] and doc.scene.groups[0] is group
    _check_cylinder(group, 768)
    query = [_step({"id": uid}, "analytic_cylinder")]
    assert apply(doc, query, action="query", access=False)["results"] == [exported]
    saved = tmp_path / "圆柱.fm"
    igz.save_scene(doc.scene, saved)
    reloaded = Document(saved)
    try:
        assert apply(reloaded, query, action="query", access=False)["results"] == [exported]
        _check_cylinder(reloaded.scene.groups[0], 768)
    finally:
        reloaded.close()
    before = doc.revision
    group.ext["formo.cylinder.v1"]["radius"] = .875
    failed = apply(doc, [{"op": "rename", "target": {"id": uid}, "name": "changed"}] + query)
    assert not failed["ok"] and failed["error"]["code"] == "surface_source"
    assert doc.revision == before and group.name == "圆柱" and len(doc.history.undo_stack) == 1
    group.ext = None
    assert apply(doc, query, action="query")["error"]["code"] == "surface_source"


def test_geometry_only_step_respects_holes_and_never_writes_a_host_path(document):
    from core import solids
    from tests.test_solid_tools import _box, BLUE, RED

    wall = _box(0, 0, 0, 10, .2, 3, RED, "wall")
    opening = _box(3, -1, 1, 5, 1, 2, BLUE, "opening")
    cut, = solids.run(solids.SUBTRACT, [opening, wall])[1]
    document.scene.groups.append(cut)
    before = cut.mesh.capture_state()
    query = _step({"id": cut.uid})
    result = apply(document, [query], action="query", access=False)
    assert result["ok"], result.get("error")
    step, = result["results"]
    assert step["geometry_only"] and step["faces"] == 10
    assert step["volume_m3"] == pytest.approx(5.6)
    assert step["text"].count("ADVANCED_FACE(") == 10
    assert apply(document, [dict(query, path="bad.step")], action="query")["error"]["code"] == "invalid_request"
    assert cut.mesh.capture_state() == before and not document.history.undo_stack


def test_cli_mcp_and_workbench_share_analytic_step_without_replacing_polygonal_mesh(document, tmp_path):
    cli, _ = binaries()
    dest = tmp_path / "single.step"
    project = tmp_path / "single.fm"
    target = {"ref": "round"}
    steps = [_cylinder(96), _step(target, "analytic_cylinder")]
    cmd = [cli, "run", "--output", str(dest)]
    native = execute_cli(cmd, recipe("apply", steps))
    step = native["results"][-1]["text"]
    assert step == dest.read_bytes().decode("utf8")
    blocked = subprocess.run(cmd, input=json.dumps(recipe("apply", WALL + [_step({"ref": "wall"})])).encode(),
                             capture_output=True, timeout=30)
    assert blocked.returncode != 0 and dest.read_bytes().decode("utf8") == step
    params = recipe("preview", steps)
    message = {"jsonrpc": "2.0", "id": 4, "method": "tools/call",
               "params": {"name": "formo_model", "arguments": params}}
    reply = execute_cli([cli, "mcp"], message)["result"]["structuredContent"]
    assert reply["ok"] and not reply["events"] and reply["results"][-1]["text"] == step
    assert apply(document, steps)["results"][-1]["text"] == step
    saved = execute_cli([cli, "run", "--output", str(project)], recipe("apply", steps))
    restored = Document(project)
    try:
        uid = saved["results"][0]["object"]["id"]
        _check_cylinder(restored.scene.groups[0], 96)
        for mode, faces in [("analytic_cylinder", 3), ("planar", 98)]:
            r = apply(restored, [_step({"id": uid}, mode)], action="query", access=False)
            assert r["ok"], r.get("error")
            f, = r["results"]
            assert f["faces"] == faces
            if mode == "analytic_cylinder":
                assert f["text"] == step
            else:
                assert "CYLINDRICAL_SURFACE(" not in f["text"] and f["volume_m3"] < 2 * 3.141592653589793
    finally:
        restored.close()


def test_native_files_are_private_snapshots_for_cli_mcp_and_guests(tmp_path):
    cli, guest = binaries()
    first, second = tmp_path / "原始.fm", tmp_path / "工作稿.igz"
    made = execute_cli([cli, "run", "--output", first], recipe("apply", WALL + COLOR + [_cylinder()]))
    source = first.read_bytes()
    wall, cylinder = made["events"][0]["changes"]["created"]
    query = recipe("query", [{"op": "list"}, {"op": "materials"}, {"op": "inspect", "target": {"id": cylinder}}])
    request = [cli, "run", "--open", first]
    info = execute_cli(request, query)
    assert info["document_id"] != made["document_id"]
    assert info["results"][0]["items"][0]["material"] == "砖红"
    assert info["results"][0]["items"][1]["id"] == cylinder
    assert info["results"][2]["topology"]["watertight"]
    edited = execute_cli(request + ["--output", second], recipe("apply", [
        {"op": "translate", "target": {"id": wall}, "delta": [3000, 0, 0]},
        {"op": "rename", "target": {"id": wall}, "name": "东墙"}]))
    assert edited["events"][0]["changes"]["updated"] == [wall]
    assert first.read_bytes() == source
    assert json.loads(source)["scene"]["ifc_namespace"] == json.loads(second.read_bytes())["scene"]["ifc_namespace"]
    target = tmp_path / "cylinder.step"
    out = execute_cli(request + ["--output", target],
                      recipe("query", [_step({"id": cylinder}, "analytic_cylinder")]))
    assert target.read_bytes() == out["results"][0]["text"].encode()
    assert out["results"][0]["faces"] == 3
    denied = tmp_path / "preview.step"
    bad = subprocess.run(request + ["--output", denied],
                         input=json.dumps(recipe("preview", [_step({"id": cylinder})])).encode(),
                         capture_output=True, timeout=30)
    assert bad.returncode != 0 and not denied.exists()
    bad = subprocess.run(request + ["--output", first], input=json.dumps(recipe("apply", WALL)).encode(),
                         capture_output=True, timeout=30)
    assert bad.returncode != 0 and first.read_bytes() == source
    for args in (["--workbench", "--open", first], ["--open", first, "--open", second]):
        assert subprocess.run([cli, "run", *args], input=b"{}", capture_output=True, timeout=30).returncode != 0
    bad_path = tmp_path / "extra.fm"
    extended = json.loads(source)
    extended["scene"]["unknown"] = {"preserve": True}
    bad_path.write_text(json.dumps(extended), encoding="utf8")
    assert subprocess.run([cli, "stdio", "--open", bad_path], input=b"", capture_output=True,
                          timeout=30).returncode != 0
    with subprocess.Popen([cli, "mcp", "--open", first, "--plugin", guest, "--allow-modeling"],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        def send(command, body):
            msg = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": command, "arguments": body}}
            proc.stdin.write(json.dumps(msg).encode() + b"\n")
            proc.stdin.flush()
            return json.loads(proc.stdout.readline())["result"]["structuredContent"]
        try:
            current = send("formo_model", query)
            assert current["results"] == info["results"]
            stale = send("formo_model", recipe("apply", WALL, info["revision"]))
            assert stale["error"]["code"] == "conflict"
            added = send("formo.example.wall", {"action": "apply", "base": current["revision"], "arguments": GUEST})
            assert len(added["events"][0]["changes"]["created"]) == 1
            assert send("formo_model", query)["results"][0]["total"] == 3
            assert send("formo_model", recipe("undo", base=added["revision"]))["ok"]
            assert send("formo_model", query)["results"] == info["results"]
        finally:
            proc.stdin.close()
            assert proc.wait(10) == 0
    assert first.read_bytes() == source
    doc = Document(second)
    try:
        assert [g.uid for g in doc.scene.groups] == [wall, cylinder]
        assert doc.scene.groups[0].name == "东墙"
        assert doc.scene.groups[0].xform.data()[12] == 3
        assert doc.scene.groups[0].material["mat"] == "砖红"
        _check_cylinder(doc.scene.groups[1], 768)
    finally:
        doc.close()


def test_unique_selection_observes_live_edits_layers_and_protected_groups(document):
    s = document.scene
    s.layers.append(layers.Layer("外墙"))
    s.active_layer = "外墙"
    assert apply(document, WALL + COLOR)["ok"]
    a, = s.groups
    s.active_layer = layers.DEFAULT_LAYER
    assert apply(document, WALL)["ok"]
    b = s.groups[1]
    before = document.revision
    find = {"op": "find_objects", "filter": {"name": "Wall"}, "limit": 1}
    # A page with one row cannot prove that the underlying match is unique.
    r = apply(document, [find], action="query", access=False)["results"][0]
    assert r["total"] == 2 and [o["id"] for o in r["items"]] == [a.uid]
    target = {"ref": "match"}
    bad = apply(document, [{"op": "define_material", "name": "未提交", "rgb": [1, 2, 3]},
                           dict(find, **{"as": "match"}), {"op": "rename", "target": target, "name": "错"}])
    assert bad["error"]["code"] == "ambiguous" and bad["error"]["step"] == 1
    assert not bad["events"] and "未提交" not in s.materials
    assert document.revision == before and a.name == b.name == "Wall"
    unique = dict(find, filter={"layer": "外墙", "material": "砖红"}, **{"as": "match"})
    action = [unique, {"op": "rename", "target": target, "name": "北侧"},
              {"op": "find_objects", "filter": {"name": "北侧", "editable": True}}]
    done = apply(document, action)
    assert done["events"][0]["changes"]["updated"] == [a.uid]
    assert done["results"][2]["items"][0]["id"] == a.uid
    assert apply(document, [], action="undo")["ok"]
    assert a.name == b.name == "Wall"
    s.layers[-1].locked = True
    blocked = apply(document, action)
    assert blocked["error"]["code"] == "locked"
    assert apply(document, [unique], action="query", access=False)["results"][0]["items"][0]["editable"] is False
    assert a.name == b.name == "Wall"
    s.layers[-1].locked = False
    assert apply(document, [], action="redo")["ok"]
    assert a.name == "北侧" and b.name == "Wall"


def test_readonly_plugin_resolves_named_groups_without_borrowing_the_document(tmp_path):
    cli, guest = binaries()
    path = tmp_path / "只读.fm"
    made = execute_cli([cli, "run", "--output", path], recipe("apply", WALL))
    uid, = made["events"][0]["changes"]["created"]
    tool = "formo.example.inspect_named"
    request = {"action": "query", "arguments": {"name": "Wall"}}
    args = ["--open", path, "--plugin", guest]
    answer = execute_cli([cli, "run", *args, "--command", tool], request)
    assert not answer["events"] and answer["results"][1]["id"] == uid
    assert answer["results"][2]["topology"]["watertight"]
    for granted in (False, True):
        cmd = [cli, "mcp", *args, *(["--allow-modeling"] if granted else [])]
        with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
            def rpc(method, params):
                msg = {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}
                proc.stdin.write(json.dumps(msg).encode() + b"\n")
                proc.stdin.flush()
                return json.loads(proc.stdout.readline())["result"]

            def call(body):
                return rpc("tools/call", {"name": tool, "arguments": body})["structuredContent"]

            try:
                tools = {t["name"]: t for t in rpc("tools/list", {})["tools"]}
                assert tools[tool]["_meta"]["formo/permissions"] == ["model_read"]
                for name, can_write in ((tool, False), ("formo.example.wall", granted)):
                    actions = tools[name]["inputSchema"]["properties"]["action"]["enum"]
                    assert ("apply" in actions) == can_write
                observed = call(request)
                assert observed["results"] == answer["results"]
                assert call(dict(request, action="apply", base=observed["revision"]))["ok"] is False
                missing = call(dict(request, arguments={"name": "不存在"}))
                assert missing["error"]["code"] == "not_found"
                assert call(request) == observed
            finally:
                proc.stdin.close()
                assert proc.wait(10) == 0


def test_published_recipes_create_reopen_and_inspect_matching_geometry(tmp_path):
    cli, _ = binaries()
    root = Path(__file__).resolve().parents[1] / "examples/model"

    def example(name, *params):
        result = subprocess.run([cli, "run", root / f"{name}.json", *params],
                                capture_output=True, timeout=30, check=True)
        return json.loads(result.stdout)

    wall = tmp_path / "外墙.fm"
    step = tmp_path / "圆柱.step"
    made = example("wall", "--output", wall)
    before = wall.read_bytes()
    query = example("check-wall", "--open", wall)
    assert query["ok"] and not query["events"] and wall.read_bytes() == before
    selected, measured, inspection, top = query["results"]
    uid, = made["events"][0]["changes"]["created"]
    assert selected["total"] == 1 and selected["items"][0]["id"] == uid
    assert measured == made["results"][-2] and inspection == made["results"][-1]
    assert top["total"] == 1 and top["items"][0]["area_m2"] == pytest.approx(0.8)
    cylinder = example("cylinder", "--output", step)
    assert cylinder["ok"] and cylinder["results"][-1]["text"].encode() == step.read_bytes()


@pytest.mark.parametrize("n", [255, 256, 768, 2048])
def test_mixed_recipe_keeps_ordered_rims_and_stable_references_until_first_edit(document, n):
    from core import lazy_mesh

    doc = document
    result = apply(doc, [*WALL, *COLOR, _cylinder(n),
                         {"op": "paint", "target": {"ref": "round"}, "material": "砖红"}])
    assert result["ok"], result.get("error")
    wall, drum = doc.scene.groups
    ids = result["events"][0]["changes"]["created"]
    assert ids == [wall.uid, drum.uid]
    assert lazy_mesh.plan_of(wall.mesh) is None
    plan = lazy_mesh.plan_of(drum.mesh)
    assert (plan is not None) == (n >= 256)
    target = {"id": drum.uid}
    query = [{"op": "measure", "target": target},
             {"op": "inspect", "target": target},
             _step(target, "analytic_cylinder")]
    geometry, inspection, export = apply(doc, query, action="query", access=False)["results"]
    assert geometry["geometry"]["faces"] == n + 2
    assert inspection["topology"]["watertight"] and export["faces"] == 3
    assert lazy_mesh.plan_of(drum.mesh) is plan
    assert apply(doc, [], action="undo")["ok"]
    assert not doc.scene.groups and "砖红" not in doc.scene.materials
    assert apply(doc, [], action="redo")["ok"] and doc.scene.groups == [wall, drum]
    assert drum.material["mat"] == "砖红" and lazy_mesh.plan_of(drum.mesh) is plan
    _check_cylinder(drum, n)
    assert lazy_mesh.plan_of(drum.mesh) is None
    assert apply(doc, query, action="query", access=False)["results"] == [geometry, inspection, export]


def _instances(source):
    return {"op": "find_objects", "filter": {"instances_of": {"id": source}}}


def _shared_columns():
    path = Path(__file__).resolve().parents[1] / "examples/model/shared-columns.json"
    return json.loads(path.read_text(encoding="utf-8"))


def test_component_instances_have_local_paint_and_share_geometry_after_undo_and_load(document, tmp_path):
    doc = document
    scene = doc.scene
    steps = _shared_columns()["steps"]
    steps[0]["segments"] = 768
    assert apply(doc, steps, action="preview", access=False)["ok"] and not scene.groups
    assert apply(doc, steps, access=False)["error"]["code"] == "permission"
    result = apply(doc, steps)
    assert result["ok"], result.get("error")
    a, b, c = scene.groups
    ids = result["events"][0]["changes"]["created"]
    assert [a.uid, b.uid, c.uid] == ids and len(set(ids)) == 3
    assert a.mesh is b.mesh is c.mesh
    assert all(g.is_component() for g in (a, b, c))
    assert a.material is c.material is None and b.material["mat"] == "砖红"
    assert a.ext == b.ext == c.ext and a.ext is not b.ext
    assert a.ext["formo.cylinder.v1"] is not c.ext["formo.cylinder.v1"]
    from core import lazy_mesh

    plan = lazy_mesh.plan_of(a.mesh)
    assert plan is not None
    query = [_instances(c.uid), _step({"id": b.uid}, "analytic_cylinder")]
    data = apply(doc, query, action="query", access=False)["results"]
    assert [g["prototype_id"] for g in data[0]["items"]] == [a.uid] * 3
    assert data[1]["faces"] == 3 and data[1]["id"] == b.uid
    assert lazy_mesh.plan_of(a.mesh) is plan

    scene.layers.append(layers.Layer("上层"))
    scene.active_layer = "上层"
    insert = {"op": "instance", "as": "d", "target": {"id": b.uid}, "origin": [0, 0, 6000]}
    moved = {"op": "translate", "target": {"id": c.uid}, "delta": [0, 100, 0]}
    rev = doc.revision
    for bad, code in [
        (dict(insert, target={"ref": "missing"}), "unknown_ref"),
        (dict(insert, origin=[1e11, 0, 0], **{"as": "bad"}), "precision"),
        ({"op": "find_objects", "filter": {"instances_of": {"ref": "d"}}, "as": "only"}, "ambiguous"),
    ]:
        r = apply(doc, [moved, insert, bad])
        assert not r["events"] and r["error"]["code"] == code and r["error"]["step"] == 2
        assert doc.revision == rev and len(doc.history.undo_stack) == 1
        assert scene.groups == [a, b, c] and c.xform.data()[13] == 0
    done = apply(doc, [insert, moved, {"op": "measure", "target": {"ref": "d"}}])
    assert done["ok"] and done["results"][2]["geometry"]["bounds"][0][2] == 6
    d = scene.groups[3]
    assert d.layer == "上层" and d.material is None and d.mesh is a.mesh
    assert all(g.layer is None for g in (a, b, c))
    assert c.xform.data()[13] == pytest.approx(0.1) and a.xform.data()[13] == 0
    assert apply(doc, [], action="undo")["ok"] and scene.groups == [a, b, c]
    assert c.xform.data()[13] == 0 and lazy_mesh.plan_of(a.mesh) is plan
    assert apply(doc, [], action="redo")["ok"] and scene.groups[-1] is d
    assert d.mesh is a.mesh and b.material["mat"] == "砖红"

    path = tmp_path / "shared.fm"
    igz.save_scene(scene, path)
    other = Document(path)
    try:
        groups = other.scene.groups
        assert [g.uid for g in groups] == [*ids, d.uid]
        assert all(g.mesh is groups[0].mesh for g in groups)
        assert groups[3].layer == "上层" and groups[1].material["mat"] == "砖红"
        items, step = apply(other, query, action="query", access=False)["results"]
        assert items["total"] == 4 and step == data[1]
        assert apply(other, [insert])["ok"] and other.scene.groups[-1].mesh is groups[0].mesh
        _check_cylinder(groups[0], 768)
    finally:
        other.close()


def test_instances_cannot_bypass_protected_or_managed_geometry(document):
    doc = document
    assert apply(doc, _shared_columns()["steps"] + WALL)["ok"]
    a, b, c, ordinary = doc.scene.groups
    before = doc.revision

    def blocked(group, code):
        r = apply(doc, [{"op": "instance", "origin": [2000, 0, 0], "target": {"id": group.uid}}])
        assert r["error"]["code"] == code and not r["events"]
        assert doc.revision == before and len(doc.scene.groups) == 4

    blocked(ordinary, "not_component")
    a.locked = True
    blocked(a, "locked")
    a.locked = False
    b.ifc = {"type": "IfcColumn"}
    blocked(b, "not_component")
    c.xform.rotate(45, 0, 0, 1)
    blocked(c, "not_component")
    assert apply(doc, [_instances(a.uid)], action="query")["results"][0]["total"] == 1
    assert b.ifc == {"type": "IfcColumn"} and a.mesh is b.mesh is c.mesh


def test_native_instances_reopen_in_the_live_host_and_wasm_can_add_to_a_sibling(document, tmp_path):
    cli, guest = binaries()
    path = tmp_path / "原型.fm"
    body = _shared_columns()
    made = execute_cli([cli, "run", "--output", path], body)
    by_id = made["events"][0]["changes"]["created"]
    assert len(by_id) == 3 and len(json.loads(path.read_bytes())["scene"]["protos"]) == 1
    live = apply(document, body["steps"])
    assert live["ok"] and made["ok"]

    def normalized(r):
        rows = json.dumps(r["results"], sort_keys=True)
        for i, uid in enumerate(r["events"][0]["changes"]["created"]):
            rows = rows.replace(uid, f"#{i}")
        return json.loads(rows)

    assert normalized(live) == normalized(made)
    sibling = by_id[-1]
    other = Document(path)
    try:
        a, b, c = other.scene.groups
        assert a.mesh is b.mesh is c.mesh and c.uid == sibling
        query = recipe("query", [_instances(sibling)])
        api = execute_cli([cli, "run", "--open", path], query)
        seen = apply(other, query["steps"], action="query", access=False)
        assert json.loads(json.dumps(seen["results"])) == api["results"]
    finally:
        other.close()
    tool = "formo.example.place_instances"
    for granted in (False, True):
        with subprocess.Popen([cli, "mcp", "--open", path, "--plugin", guest,
                               *(["--allow-modeling"] if granted else [])],
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
            def call(name, payload):
                msg = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                       "params": {"name": name, "arguments": payload}}
                proc.stdin.write(json.dumps(msg).encode() + b"\n")
                proc.stdin.flush()
                return json.loads(proc.stdout.readline())["result"]["structuredContent"]

            try:
                state = call("formo_model", query)
                origins = [[0, 0, 6000], [0, 0, 9000]]
                request = {"action": "apply", "base": state["revision"],
                           "arguments": {"source_id": sibling, "origins_mm": origins}}
                r = call(tool, request)
                if not granted:
                    assert r["error"]["code"] == "permission"
                    assert call("formo_model", query) == state
                    continue
                assert r["ok"] and [x["object"]["prototype_id"] for x in r["results"]] == [by_id[0]] * 2
                assert call("formo_model", query)["results"][0]["total"] == 5
                assert call(tool, request)["error"]["code"] == "conflict"
                undo = call("formo_model", recipe("undo", base=r["revision"]))
                assert call("formo_model", query)["results"] == state["results"]
                request["base"] = undo["revision"]
                origins[1][0] = 1e11
                assert call(tool, request)["error"]["code"] == "precision"
                assert call("formo_model", query)["results"] == state["results"]
                redo = call("formo_model", recipe("redo", base=undo["revision"]))
                assert redo["events"][0]["changes"] == r["events"][0]["changes"]
            finally:
                proc.stdin.close()
                assert proc.wait(10) == 0


def test_search_projects_only_the_needed_fields_across_blocks_and_observes_pending_edits(document):
    from core.group import Group
    from scripts.workbench_model_api import _LiveScene

    doc = document
    doc.scene.groups.extend(Group(name="Other") for _ in range(513))
    first, last = doc.scene.groups[0], doc.scene.groups[-1]
    first.name = last.name = "Duplicate"
    assert apply(doc, WALL + COLOR)["ok"]
    painted = doc.scene.groups[-1]
    unique = {"op": "find_objects", "filter": {"name": "Duplicate"}, "as": "one", "limit": 1}
    original = doc.revision
    err = apply(doc, [unique], action="query", access=False)
    assert err["error"]["code"] == "ambiguous"
    steps = [
        {"op": "rename", "target": {"id": first.uid}, "name": "Renamed"},
        unique,
        {"op": "paint", "target": {"ref": "one"}, "material": "砖红"},
        {"op": "find_objects", "filter": {"material": "砖红", "editable": True}},
        {"op": "find_objects", "filter": {"material": "砖红"}, "offset": 1, "limit": 1},
        {"op": "box", "size": [100, 200, 300], "name": "Renamed"},
        {"op": "find_objects", "filter": {"name": "Renamed"}},
    ]
    dry = apply(doc, steps, action="preview", access=False)
    assert dry["ok"] and dry["revision"] == original
    rows = dry["results"]
    assert rows[1]["items"][0]["id"] == last.uid
    assert [g["id"] for g in rows[3]["items"]] == [last.uid, painted.uid]
    assert rows[4]["items"][0]["id"] == painted.uid
    assert [g["id"] for g in rows[6]["items"]] == [first.uid, "preview:0"]
    assert first.name == "Duplicate" and last.material is None
    # Count real host projection calls without overriding product callbacks.
    class Counted(_LiveScene):
        full_rows = 0

        def _row(self, group):
            self.full_rows += 1
            return super()._row(group)

    live = Counted(doc, None)
    body = recipe("query", [{"op": "find_objects", "filter": {"name": "Wall"}}])
    r = _native.require().model_request(live, json.dumps(body).encode(), False)
    assert r["ok"] and r["results"][0]["total"] == 1
    assert live.full_rows == 1
    over_budget = [{"op": "find_objects", "filter": {"name": "Absent"}, "limit": 1}] * 128
    r = apply(doc, over_budget, action="query", access=False)
    assert r["error"]["code"] == "limit" and r["error"]["step"] == 127
    assert doc.revision == original and len(doc.scene.groups) == 514


def test_prototype_lookup_preserves_first_supported_placement_in_any_query_order(document):
    doc = document
    # Equal meshes in different definitions are separate, even if lookups
    # visit the later one first or an earlier sibling is unsupported.
    assert apply(doc, _shared_columns()["steps"])["ok"]
    assert apply(doc, _shared_columns()["steps"][:4])["ok"]
    a, b, c, d, e, f = doc.scene.groups
    assert a.mesh is b.mesh is c.mesh and d.mesh is e.mesh is f.mesh and a.mesh is not f.mesh
    a.xform.rotate(45, 0, 0, 1)
    targets = [f, c, e, b, a]
    query = [{"op": "get", "target": {"id": g.uid}} for g in targets]
    answer = apply(doc, query + [_instances(c.uid), _instances(e.uid)], action="query", access=False)
    assert answer["ok"]
    items = answer["results"]
    assert [row["object"].get("prototype_id") for row in items[:5]] == [d.uid, b.uid, d.uid, b.uid, None]
    assert [row["id"] for row in items[5]["items"]] == [b.uid, c.uid]
    assert [row["id"] for row in items[6]["items"]] == [d.uid, e.uid, f.uid]
    # A new request observes an edited component, not the previous lookup cache.
    a.xform.setToIdentity()
    groups = apply(doc, [_instances(c.uid)], action="query", access=False)["results"][0]["items"]
    assert [row["prototype_id"] for row in groups] == [a.uid] * 3


def _layer_recipe():
    return json.loads((Path(__file__).resolve().parents[1] / "examples/model/layers.json").read_text("utf8"))


def test_batch_layers_apply_at_each_creation_and_keep_the_original_scene(document, tmp_path):
    doc, scene = document, document.scene
    assert apply(doc, WALL)["ok"]
    old, = scene.groups
    default, = scene.layers
    original = old.mesh
    before = doc.revision
    steps = _layer_recipe()["steps"]
    dry = apply(doc, steps, action="preview", access=False)
    assert dry["ok"] and not dry["events"] and dry["results"][-3]["total"] == 2
    assert scene.layers == [default] and scene.groups == [old] and not scene.active_layer
    assert apply(doc, steps, action="query")["error"]["code"] == "read_only"
    assert apply(doc, steps, access=False)["error"]["code"] == "permission"
    failure = apply(doc, steps + [{"op": "activate_layer", "name": "missing"}])
    assert failure["error"]["code"] == "missing_layer" and failure["error"]["step"] == len(steps)
    assert scene.layers == [default] and scene.groups == [old] and doc.revision == before
    ok = apply(doc, steps)
    assert ok["ok"] and len(ok["events"]) == 1
    changes = ok["events"][0]["changes"]
    assert changes["layers_added"] == ["一层", "待复核"]
    assert changes["active_layer"] == {"before": "Layer 0", "after": "一层"}
    assert [g.layer for g in scene.groups] == [None, None, "一层", "待复核"]
    assert not old.layer and old.mesh is original and scene.active_layer == "一层"
    _, base, pillar, review = scene.groups
    assert pillar.mesh is review.mesh
    assert all(f.attrs.get("layer") is None for f in pillar.mesh.faces)
    layer_ids = [id(layer) for layer in scene.layers]
    undo = apply(doc, [], action="undo")
    assert undo["events"][0]["changes"]["active_layer"] == {"before": "一层", "after": "Layer 0"}
    assert scene.groups == [old] and scene.layers == [default] and scene.active_layer is None
    assert apply(doc, [], action="redo")["events"][0]["changes"] == changes
    assert [id(layer) for layer in scene.layers] == layer_ids
    assert scene.groups == [old, base, pillar, review]
    assert [g.layer for g in scene.groups] == [None, None, "一层", "待复核"]
    path = tmp_path / "分层.fm"
    igz.save_scene(scene, path)
    reopened = Document(path)
    try:
        assert reopened.scene.active_layer == "一层"
        assert [g.layer for g in reopened.scene.groups] == [None, None, "一层", "待复核"]
        assert reopened.scene.groups[2].mesh is reopened.scene.groups[3].mesh
        assert apply(reopened, WALL)["results"][0]["object"]["layer"] == "一层"
    finally:
        reopened.close()


@pytest.mark.parametrize("flag", ["locked", "hidden"])
def test_batch_layers_cannot_bypass_locks_or_visibility(document, flag):
    scene = document.scene
    layer = layers.Layer("受保护", visible=flag != "hidden", locked=flag == "locked")
    scene.layers.append(layer)
    state = layers.layer_state(scene)
    uid = apply(document, WALL)["events"][0]["changes"]["created"][0]
    before = document.revision
    for step in ({"op": "activate_layer", "name": layer.name},
                 {"op": "assign_layer", "target": {"id": uid}, "layer": layer.name}):
        result = apply(document, [{"op": "define_layer", "name": "临时"}, step])
        assert result["error"]["code"] == "layer" and not result["events"]
        assert layers.layer_state(scene) == state and document.revision == before
    scene.groups[0].layer = layer.name
    result = apply(document, [{"op": "assign_layer", "target": {"id": uid}, "layer": layers.DEFAULT_LAYER}])
    assert result["error"]["code"] == "locked" and scene.groups[0].layer == layer.name
    assert layers.layer_state(scene) == state and document.revision == before


def test_late_layer_failure_reverts_resources_and_redo_state(document, monkeypatch):
    doc, scene = document, document.scene
    uid = apply(doc, WALL)["events"][0]["changes"]["created"][0]
    wall, = scene.groups
    old = scene.layers[:]
    edit = _layer_recipe()["steps"] + [{"op": "assign_layer", "target": {"id": uid}, "layer": "一层"}]
    assert apply(doc, edit)["ok"]
    assert apply(doc, [], action="undo")["ok"]
    assert wall.layer is None and scene.layers == old
    stacks = doc.history.undo_stack[:], doc.history.redo_stack[:]
    state = doc.revision, doc.history.state, scene.version
    with monkeypatch.context() as patch:
        def fail():
            assert wall.layer == scene.active_layer == "一层" and len(scene.layers) == 3
            raise ValueError("late history failure")

        patch.setattr(doc.history, "_rebind_dimensions", fail)
        for action in ("apply", "redo"):
            error = apply(doc, edit if action == "apply" else [], action=action)["error"]
            assert error["code"] == ("commit" if action == "apply" else "document")
            assert state == (doc.revision, doc.history.state, scene.version)
            assert stacks == (doc.history.undo_stack, doc.history.redo_stack)
            assert scene.groups == [wall] and not wall.layer and not scene.active_layer and scene.layers == old
    assert apply(doc, [], action="redo")["ok"]
    assert wall.layer == scene.active_layer == "一层"


def test_native_layer_file_matches_workbench_and_wasm_uses_active_layer(document, tmp_path):
    cli, guest = binaries()
    path = tmp_path / "分层原型.fm"
    body = _layer_recipe()
    made = execute_cli([cli, "run", "--output", path], body)
    assert made["ok"]
    content = path.read_bytes()
    scene = json.loads(content)["scene"]
    assert scene["active_layer"] == "一层"
    assert scene["layers"] == [{"name": name} for name in ("Layer 0", "一层", "待复核")]
    assert [g.get("layer") for g in scene["groups"]] == [None, "一层", "待复核"]
    live = apply(document, body["steps"])
    assert live["ok"]

    def norm(reply):
        text = json.dumps([reply["results"], reply["events"][0]["changes"]], sort_keys=True)
        for i, uid in enumerate(reply["events"][0]["changes"]["created"]):
            text = text.replace(uid, f"#{i}")
        return text

    assert norm(made) == norm(live)
    reopened = Document(path)
    try:
        query = recipe("query", [{"op": "layers"}, {"op": "list"},
                                 {"op": "find_objects", "filter": {"layer": "待复核"}}])
        native = execute_cli([cli, "run", "--open", path], query)
        read = apply(reopened, query["steps"], action="query", access=False)
        assert native["results"] == json.loads(json.dumps(read["results"]))
        _, a, b = reopened.scene.groups
        assert a.mesh is b.mesh
        assert native["results"][-1]["items"][0]["id"] == b.uid
    finally:
        reopened.close()
    placed = execute_cli([cli, "run", "--open", path, "--plugin", guest,
                          "--command", "formo.example.wall"], {"action": "apply", "arguments": GUEST})
    assert placed["ok"] and placed["results"][0]["object"]["layer"] == "一层"
    assert path.read_bytes() == content


def _turn(target, degrees, pivot=None):
    return {"op": "rotate_z", "target": target, "degrees": degrees,
            **({"pivot": pivot} if pivot is not None else {})}


def test_turned_instances_match_file_and_actual_world_axes(document, tmp_path):
    from core.history import rotation_matrix
    from PySide6.QtGui import QVector3D

    cli, guest = binaries()
    recipe_path = Path(__file__).resolve().parents[1] / "examples/model/corner-walls.json"
    body = json.loads(recipe_path.read_text("utf8"))
    path = tmp_path / "转角墙.fm"
    native = execute_cli([cli, "run", "--output", path], body)
    live = apply(document, body["steps"])
    assert native["ok"] and live["ok"]
    a, b, c = document.scene.groups
    assert a.mesh is b.mesh is c.mesh
    assert list(b.xform.data()[:6]) == [0, 1, 0, 0, -1, 0]
    assert c.xform.data()[:12] == b.xform.data()[:12]
    for result in (native, live):
        items = result["results"]
        assert list(items[5]["geometry"]["bounds"][0]) == pytest.approx([3.8, .2, 0.])
        assert list(items[5]["geometry"]["bounds"][1]) == pytest.approx([4., 4.2, 3.])
        assert list(items[6]["items"][0]["center"]) == pytest.approx([4., 2.2, 1.5])
        assert items[7]["gap_m"] == pytest.approx(2.3)
        assert items[8]["area_m2"] == pytest.approx(.8)
    assert not a.layer
    old = tuple(b.xform.data())
    other = tuple(c.xform.data())
    target = {"id": b.uid}
    start = document.revision
    rejected = apply(document, [_turn(target, -90), _turn(target, 89)])
    assert rejected["error"]["code"] == "rotation" and document.revision == start
    assert tuple(b.xform.data()) == old
    reference = rotation_matrix(QVector3D(1, 2, 0), QVector3D(0, 0, 1), 180.) * b.xform
    result = apply(document, [_turn(target, -180, [1000, 2000]), {"op": "measure", "target": target}])
    assert result["results"][0]["object"]["rotation_z"] == 270
    assert list(b.xform.data()) == pytest.approx(list(reference.data()))
    assert tuple(c.xform.data()) == other
    assert apply(document, [], action="undo")["ok"] and tuple(b.xform.data()) == old
    assert apply(document, [], action="redo")["ok"] and b.mesh is a.mesh
    opened = Document(path)
    try:
        x, y, z = opened.scene.groups
        assert x.mesh is y.mesh is z.mesh and tuple(y.xform.data()) == old and tuple(z.xform.data()) == other
        query = recipe("query", [{"op": "list"}, {"op": "measure", "target": {"id": y.uid}}])
        reread = execute_cli([cli, "run", "--open", path], query)["results"]
        viewed = apply(opened, query["steps"], action="query", access=False)
        assert reread == json.loads(json.dumps(viewed["results"]))
        guest_result = execute_cli([cli, "run", "--plugin", guest, "--command",
                                    "formo.example.place_instances", "--open", path],
                                   {"action": "apply", "arguments": {
                                       "source_id": y.uid, "origins_mm": [[8000, 0, 0]]}})
        copy = guest_result["results"][0]["object"]
        assert copy["rotation_z"] == 90 and copy["prototype_id"] == x.uid
    finally:
        opened.close()


@pytest.mark.parametrize("angle", [-90, 90, 180, 270])
def test_turned_cylinder_keeps_snapshot_and_revalidates_actual_vertices(document, angle):
    target = {"ref": "round"}
    made = apply(document, [_cylinder(769), _turn(target, angle),
                            {"op": "measure", "target": target},
                            _step(target, "analytic_cylinder")])
    assert made["ok"] and made["results"][-1]["faces"] == 3
    g, = document.scene.groups
    saved = tuple(g.xform.data())
    direct = {"id": g.uid}
    reply = apply(document, [{"op": "measure", "target": direct},
                             _step(direct, "analytic_cylinder")], action="query", access=False)
    assert reply["ok"] and reply["results"] == made["results"][-2:]
    assert tuple(g.xform.data()) == saved
    g.ext["formo.cylinder.v1"]["height"] = .1
    bad = apply(document, [_turn(direct, 90), _step(direct, "analytic_cylinder")])
    assert bad["error"]["code"] == "surface_source" and tuple(g.xform.data()) == saved


def test_turning_a_cut_wall_preserves_the_hole_and_original_mesh(document):
    from PySide6.QtGui import QMatrix4x4
    from core import solids
    from tests.test_solid_tools import _box, BLUE, RED

    wall = _box(0, 0, 0, 10, .2, 3, RED, "wall")
    opening = _box(3, -1, 1, 5, 1, 2, BLUE, "opening")
    cut, = solids.run(solids.SUBTRACT, [opening, wall])[1]
    cut.xform = QMatrix4x4()
    document.scene.groups.append(cut)
    before = cut.mesh.capture_state()
    target = {"id": cut.uid}
    reply = apply(document, [_turn(target, 90), {"op": "section", "target": target, "z": 1500},
                             {"op": "select_faces", "target": target, "by": "max_x"}])
    assert reply["ok"]
    _, section, faces = reply["results"]
    assert section["loops"] == 2 and section["area_m2"] == pytest.approx(1.6)
    face, = faces["items"]
    assert face["holes"] == 1 and face["area_m2"] == pytest.approx(28)
    assert list(face["center"]) == pytest.approx([0., 5., 1.5])
    assert cut.mesh.capture_state() == before
    assert apply(document, [], action="undo")["ok"] and cut.xform.isIdentity()


def test_bound_rust_mcp_services_scope_and_save_handshake(request_workbench):
    """Exercise the real queue. Only the desktop's file completion is simulated."""
    from contextlib import contextmanager
    from itertools import count
    from queue import Queue
    from threading import Thread
    from time import monotonic, sleep

    cli, _ = binaries()
    request = request_workbench
    desktop = {"X-Formo-Client": "desktop"}
    state = request("/api/session?sync=1", {"kind": "new"}, **desktop)
    route = "/api/session/" + state["session"]
    control = route + "/workbench-bridge"
    grants = {"allow_modeling": True, "can_model": True, "has_path": True,
              "allow_save": True, "can_save": True}

    def poll(**changes):
        return request(control, {"action": "poll", **grants, **changes}, **desktop)

    bridge = poll(action="start")
    endpoint = "/api/workbench-mcp"
    env = {**os.environ, "FORMO_WORKBENCH_MCP_URL": request.base + endpoint,
           "FORMO_WORKBENCH_MCP_TOKEN": bridge["token"]}

    def service(name, **args):
        return request(endpoint, {"tool": name, **args}, Authorization="Bearer " + bridge["token"])

    # The same stream pipelines several requests before reading responses.
    # Each request must be independently addressable for cancellation.
    sequence = count(2)

    def invoke(name, args=None):
        params = {"name": name}
        if args is not None:
            params["arguments"] = args
        return {"jsonrpc": "2.0", "id": next(sequence), "method": "tools/call", "params": params}

    discovery = {"jsonrpc": "2.0", "id": 1, "method": "tools/list"}

    @contextmanager
    def stream(*flags):
        with subprocess.Popen([cli, "mcp", *flags], env=env, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
            frames = Queue()

            def drain():
                for line in proc.stdout:
                    frames.put(line)

            def send(msg):
                proc.stdin.write(json.dumps(msg).encode() + b"\n")
                proc.stdin.flush()

            def receive():
                line = frames.get(timeout=8)
                if bridge["token"].encode() in line:
                    pytest.fail("bridge credential in MCP output")
                return json.loads(line)

            reader = Thread(target=drain, daemon=True)
            reader.start()
            try:
                yield send, receive
            finally:
                proc.stdin.close()
                assert proc.wait(10) == 0
                reader.join(timeout=2)
                assert not reader.is_alive()
            if proc.stderr.read():
                pytest.fail("unexpected MCP diagnostics")
            assert frames.empty()

    def exchange(flags, messages):
        # Keep the seven-request burst. Busy replies may overtake accepted
        # calls. Retry only rejected IDs once after draining the first burst.
        with stream(*flags) as (send, receive):
            for msg in messages:
                send(msg)
            replies = [receive() for _ in messages]
            by_id = {row["id"]: row for row in replies}
            assert len(by_id) == len(messages) and set(by_id) == {msg["id"] for msg in messages}
            for msg in messages:
                if by_id[msg["id"]].get("error", {}).get("code") == -32000:
                    follow = dict(msg, id=next(sequence))
                    send(follow)
                    reply = receive()
                    assert reply["id"] == follow["id"]
                    by_id[msg["id"]] = reply
            return [by_id[msg["id"]]["result"] for msg in messages]

    assert [t["name"] for t in exchange([], [discovery])[0]["tools"]] == ["formo_model"]
    for flags in [["mcp", "--allow-save"], ["stdio", "--workbench", "--allow-save"]]:
        assert subprocess.run([cli, *flags], input=b"", capture_output=True, timeout=8).returncode == 2
    tools, info, query, scenes, denied, extra, hidden = exchange(
        ["--workbench"], [discovery, invoke("document_info"), invoke("query_model", {}),
                         invoke("list_scenes"), invoke("save_document"),
                         invoke("save_document", {"path": "other.fm"}), invoke("save_status")])
    assert {t["name"] for t in tools["tools"]} == {
        "formo_model", "document_info", "query_model", "list_scenes", "save_document"}
    assert info["structuredContent"] == {**service("document_info"), "allow_modeling": False, "allow_save": False}
    assert query["structuredContent"] == service("query_model")
    assert not scenes["isError"] and "structuredContent" not in scenes
    assert json.loads(scenes["content"][0]["text"]) == service("list_scenes")
    assert denied["structuredContent"]["error"]["code"] == "permission"
    assert extra["structuredContent"]["error"]["code"] == "invalid_request"
    assert hidden["isError"] and not poll().get("request")
    # Neither the save grant nor the environment enables model writes.
    save_only = exchange(["--workbench", "--allow-save"], [
        invoke("formo_model", recipe("apply", WALL, state["revision"]))])[0]
    assert save_only["structuredContent"]["error"]["code"] == "permission"
    edit_only = exchange(["--workbench", "--allow-modeling"], [invoke("save_document")])[0]
    assert edit_only["structuredContent"]["error"]["code"] == "permission"

    with stream("--workbench", "--allow-modeling", "--allow-save") as (send, receive):
        def answer():
            return receive()["result"]["structuredContent"]

        send(invoke("document_info"))
        assert answer() == service("document_info")
        for ok in (True, False):
            save = invoke("save_document")
            send(save)
            deadline = monotonic() + 5
            while not (job := poll().get("request")):
                assert monotonic() < deadline
                sleep(.025)
            try:
                assert service("save_status", request=job)["state"] == "running"
                edit = recipe("apply", WALL, state["revision"])
                write = service("formo_model", arguments=edit)
                assert write["error"]["code"] == "permission"
                if ok:
                    # The active save pins the document owner. Saturate all
                    # four queued slots and test cancellation behind overflow.
                    queued = invoke("formo_model", edit)
                    send(queued)
                    pings = [{"jsonrpc": "2.0", "id": next(sequence), "method": "ping"}
                             for _ in range(3)]
                    for ping in pings:
                        send(ping)
                    for cancel in (False, True):
                        if cancel:
                            send({"jsonrpc": "2.0", "method": "notifications/cancelled",
                                  "params": {"requestId": queued["id"]}})
                        rejected = invoke("formo_model", edit)
                        send(rejected)
                        busy = receive()
                        assert busy["id"] == rejected["id"] and busy["error"]["code"] == -32000
            finally:
                poll(action="saved", request=job, ok=ok)
            reply = receive()
            assert reply["id"] == save["id"]
            result = reply["result"]["structuredContent"]
            if ok:
                assert result["id"] == job and result["state"] == "done"
                for ping in pings:
                    assert receive() == {"jsonrpc": "2.0", "id": ping["id"], "result": {}}
                assert request(route + "?sync=1", **desktop)["revision"] == state["revision"]
            else:
                assert result["error"]["code"] == "save_failed"
        poll(allow_modeling=False, allow_save=False)
        send(invoke("save_document"))
        assert answer()["error"]["code"] == "save_unavailable"
        send(invoke("formo_model", recipe("apply", WALL, state["revision"])))
        assert answer()["error"]["code"] == "permission"
        assert request(route + "?sync=1", **desktop)["revision"] == state["revision"]
        assert not poll(action="stop")["active"]
        send(invoke("document_info"))
        assert answer()["error"]["code"] == "workbench"


def _separate(g):
    return {"op": "make_unique", "target": {"id": g.uid}}


@pytest.mark.parametrize("segments", [16, 768])
@pytest.mark.parametrize("index", [0, 1])
def test_private_definition_keeps_ids_paint_geometry_and_history(document, tmp_path, segments, index):
    from core import lazy_mesh

    doc = document
    steps = _shared_columns()["steps"]
    steps[0]["segments"] = segments
    assert apply(doc, steps)["ok"]
    a, b, c = doc.scene.groups
    ids = [a.uid, b.uid, c.uid]
    mesh = a.mesh
    old_plan = lazy_mesh.plan_of(mesh)
    selected, sibling = (a, b) if index == 0 else (b, a)
    layer = layers.Layer("首层")
    doc.scene.layers.append(layer)
    b.layer = layer.name
    rev = doc.revision
    edit = [_separate(selected),
            {"op": "rotate_z", "target": {"id": selected.uid}, "degrees": 90},
            {"op": "instance", "target": {"id": selected.uid}, "origin": [0, 6000, 0]},
            {"op": "instance", "target": {"id": c.uid}, "origin": [0, 9000, 0]},
            _instances(selected.uid), _instances(c.uid), {"op": "list"}]
    selected.locked = True
    assert apply(doc, edit)["error"]["code"] == "locked"
    selected.locked = False
    assert apply(doc, edit, access=False)["error"]["code"] == "permission"
    assert apply(doc, edit, action="preview", access=False)["ok"]
    assert apply(doc, edit + [{"op": "rename", "target": {"ref": "missing"}, "name": "X"}])["error"]["step"] == 7
    assert a.mesh is b.mesh is c.mesh is mesh and doc.revision == rev
    assert lazy_mesh.plan_of(mesh) is old_plan
    done = apply(doc, edit)
    assert done["ok"], done.get("error")
    assert set(done["events"][0]["changes"]["updated"]) == (set(ids) if index == 0 else {b.uid})
    d, e = doc.scene.groups[3:]
    private = selected.mesh
    assert private is not mesh and d.mesh is private and e.mesh is mesh
    assert sibling.mesh is c.mesh is mesh and lazy_mesh.plan_of(mesh) is old_plan
    assert selected.is_component() and selected.uid == ids[index] and b.layer == "首层"
    assert b.material["mat"] == "砖红" and d.material is e.material is None
    assert [r["total"] for r in done["results"][4:]] == [2, 3, 5]
    assert done["results"][6] == apply(doc, [{"op": "list"}], action="query")["results"][0]
    if old_plan:
        assert lazy_mesh.plan_of(private) is not old_plan
        assert lazy_mesh.plan_of(private).nfaces == segments + 2
    assert apply(doc, [], action="undo")["ok"]
    assert doc.scene.groups == [a, b, c] and a.mesh is b.mesh is c.mesh is mesh
    assert apply(doc, [], action="redo")["ok"]
    assert selected.mesh is d.mesh is private and sibling.mesh is e.mesh is mesh
    path = tmp_path / "独立定义.fm"
    igz.save_scene(doc.scene, path)
    reopened = Document(path)
    try:
        aa, bb, cc, dd, ee = reopened.scene.groups
        assert [g.uid for g in reopened.scene.groups] == ids + [d.uid, e.uid]
        assert [aa, bb][index].mesh is dd.mesh and [aa, bb][1-index].mesh is cc.mesh is ee.mesh
        assert aa.mesh is not bb.mesh and bb.material["mat"] == "砖红" and bb.layer == "首层"
        for group in (aa, bb):
            _check_cylinder(group, segments)
    finally:
        reopened.close()
    assert len(private.faces) == segments + 2
    private.faces[0].attrs["private"] = True
    assert "private" not in mesh.faces[0].attrs


def test_private_component_preserves_holes_radial_order_loose_edges_and_attributes(document):
    from PySide6.QtGui import QVector3D

    doc = document
    assert apply(doc, _shared_columns()["steps"])["ok"]
    a, b, c = doc.scene.groups
    m = a.mesh
    m.clear()
    v = lambda x, y, z=0: QVector3D(x, y, z)
    hole = [v(1, 1), v(1, 2), v(2, 2), v(2, 1)]
    face = m.add_face([v(0, 0), v(5, 0), v(5, 5), v(0, 5)], [hole])
    face.interior = True
    face.attrs = {"layer": "roof", "extra": {"axes": [1, 2]}}
    for z in (-1, 1):
        m.add_face([v(0, 0), v(5, 0), v(0, 0, z)])
    wire = m.add_edge(v(-5, 0), v(-3, 0))
    wire.hidden, wire.soft, wire.curve, wire.layer = True, True, 5, "线"
    wire.material = {"mat": "砖红", "attr": [7]}
    assert apply(doc, [_separate(b)])["ok"]
    clone = b.mesh
    assert clone is not m and c.mesh is m
    assert len(clone.faces) == 3 and clone.faces[0].interior
    assert clone.faces[0].holes == face.holes and clone.faces[0].attrs == face.attrs
    assert any(len(e.faces) == 3 for e in clone.edges)
    assert len(clone.edges) == len(m.edges)
    for old, new in zip(m.edges, clone.edges, strict=True):
        assert old is not new and old.a == new.a and old.b == new.b
        assert [m.faces.index(f) for f in old.faces] == [clone.faces.index(f) for f in new.faces]
        assert new in new.v0.edges and new in new.v1.edges
        assert clone.vertex_at(new.a) is new.v0
    other = clone.edges[-1]
    assert not other.faces and other.hidden and other.soft and other.curve == 5 and other.layer == "线"
    other.material["attr"][0] = 0
    clone.faces[0].attrs["extra"]["axes"].append(3)
    assert wire.material["attr"] == [7] and face.attrs["extra"]["axes"] == [1, 2]


def test_private_definition_maps_displaced_vertices_and_shared_paint(document):
    from PySide6.QtGui import QVector3D

    doc = document
    assert apply(doc, _shared_columns()["steps"])["ok"]
    a, b, c = doc.scene.groups
    original = a.mesh
    original.clear()
    p, q, r = (QVector3D(x, 1, 0) for x in range(3))
    left = original.add_edge(p, q)
    right = original.add_edge(q, r)
    left.material = right.material = {"mat": "砖红", "uv": [[1, 2]]}
    original.place_vertex(left.v0, q)
    assert original.vertex_at(q) is right.v0
    assert apply(doc, [_separate(b)])["ok"]

    private = b.mesh
    first, second = private.edges
    assert private.vertex_at(q) is second.v0 and first.v1 is second.v0
    assert first.v0 is not first.v1 and first.v0.position == first.v1.position
    assert first.material is second.material and first.material is not left.material
    first.material["uv"][0].append(3)
    assert second.material["uv"] == [[1, 2, 3]] and left.material["uv"] == [[1, 2]]
    private.place_vertex(second.v0, p)
    assert private.vertex_at(q) is first.v0 and not private._displaced
    assert a.mesh is c.mesh is original and original.vertex_at(q) is right.v0
    assert next(iter(original._displaced.values())) == [left.v0]
    assert right.v0.position == q and first.v0.position is not left.v0.position


def test_fork_and_replay_restore_the_mesh_on_late_failure(document, monkeypatch):
    doc = document
    assert apply(doc, _shared_columns()["steps"])["ok"]
    a, b, c = doc.scene.groups
    old = a.mesh
    assert apply(doc, [_separate(a)])["ok"]
    private = a.mesh
    assert apply(doc, [], action="undo")["ok"]
    stacks = doc.history.undo_stack[:], doc.history.redo_stack[:]
    state = doc.revision, doc.history.state, doc.scene.version
    with monkeypatch.context() as patch:
        def fail():
            assert a.mesh is not b.mesh and b.mesh is c.mesh
            raise ValueError("late history failure")
        patch.setattr(doc.history, "_rebind_dimensions", fail)
        for action in ("apply", "redo"):
            error = apply(doc, [_separate(a)] if action == "apply" else [], action=action)["error"]
            assert error["code"] == ("commit" if action == "apply" else "document")
            assert a.mesh is b.mesh is c.mesh is old
            assert (doc.revision, doc.history.state, doc.scene.version) == state
            assert stacks == (doc.history.undo_stack, doc.history.redo_stack)
    assert apply(doc, [], action="redo")["ok"]
    assert a.mesh is private and c.mesh is old


def test_wasm_private_instances_match_direct_batches_and_reopen(document, tmp_path):
    cli, guest = binaries()
    path, result = tmp_path / "shared.fm", tmp_path / "separate.fm"
    source = execute_cli([cli, "run", "--output", path], _shared_columns())
    uid = source["events"][0]["changes"]["created"][1]
    args = [cli, "run", "--open", path, "--plugin", guest, "--command", "formo.example.place_instances"]
    origins = [[6000, 6000, 0], [12000, 6000, 0]]
    invoke = {"action": "apply", "arguments": {"source_id": uid, "origins_mm": origins, "independent": True}}
    created = execute_cli([*args, "--output", result], invoke)
    ids = created["events"][0]["changes"]["created"]
    assert len(ids) == 2 and len(created["results"]) == 4
    for index, key in enumerate(ids):
        assert created["results"][2*index+1]["object"]["prototype_id"] == key
    other = Document(result)
    try:
        a, b, c, d, e = other.scene.groups
        assert [d.uid, e.uid] == ids and a.mesh is b.mesh is c.mesh
        assert len({g.mesh for g in (a, d, e)}) == 3
        assert all(g.is_component() for g in (a, b, c, d, e))
        for group in (d, e):
            _check_cylinder(group, 96)
    finally:
        other.close()
    invoke["arguments"]["origins_mm"] = [[0, 0, 0]] * 129
    out = subprocess.run(args, input=json.dumps(invoke).encode(), capture_output=True, timeout=10)
    assert out.returncode == 1 and json.loads(out.stdout)["error"]["code"] == "limit"


def test_shared_placement_partitions_survive_repeated_forks(document):
    """An independent integer partition checks both committed and intermediate references."""
    from random import Random

    doc = document
    rng = Random(6512026)
    assert apply(doc, [{"op": "box", "size": [120, 240, 360], "as": "start"},
                       {"op": "make_component", "target": {"ref": "start"}}])["ok"]
    family = [0]
    unique = 1
    for _ in range(12):
        previous = [(g, g.mesh) for g in doc.scene.groups]
        refs = [{"id": g.uid} for g, _ in previous]
        steps, expected = [], []
        for _ in range(12):
            i = rng.randrange(len(refs))
            if len(refs) < 4 or rng.random() < .5:
                alias = f"copy{len(refs)}"
                steps.append({"op": "instance", "target": refs[i], "origin": [500*len(refs), 0, 0], "as": alias})
                refs.append({"ref": alias})
                family.append(family[i])
            else:
                steps.append({"op": "make_unique", "target": refs[i]})
                family[i] = unique
                unique += 1
            check = rng.randrange(len(refs))
            steps.append({"op": "get", "target": refs[check]})
            expected.append((check, family.index(family[check])))
        steps.append({"op": "list", "limit": 100})
        outcome = apply(doc, steps)
        assert outcome["ok"], outcome.get("error")
        groups = doc.scene.groups
        for i, (member, root) in enumerate(expected):
            row = outcome["results"][i*2+1]["object"]
            assert row["id"] == groups[member].uid and row["prototype_id"] == groups[root].uid
        assert [x["prototype_id"] for x in outcome["results"][-1]["items"]] == [
            groups[family.index(k)].uid for k in family]
        assert [next(i for i, g in enumerate(groups) if g.mesh is current.mesh) for current in groups] == [
            family.index(k) for k in family]
        current = [(g, g.mesh) for g in groups]
        assert apply(doc, [], action="undo")["ok"]
        assert [(g, g.mesh) for g in doc.scene.groups] == previous
        assert apply(doc, [], action="redo")["ok"]
        assert [(g, g.mesh) for g in doc.scene.groups] == current


def test_private_owner_rejects_ambiguous_analytic_source(document):
    doc = document
    assert apply(doc, _shared_columns()["steps"])["ok"]
    a, b, c = doc.scene.groups
    b.ext = {}
    before = apply(doc, [{"op": "list"}], action="query")
    for action in ("validate", "preview", "apply"):
        result = apply(doc, [_separate(a)], action=action)
        assert result["error"]["code"] == "definition_conflict"
        assert not result["events"] and not result["results"] and a.mesh is b.mesh is c.mesh
        assert apply(doc, [{"op": "list"}], action="query") == before


def _courtyard():
    return json.loads((Path(__file__).resolve().parents[1] /
                       "examples/model/courtyard.json").read_text(encoding="utf8"))["steps"]


def _openings(w, h):
    def rect(x, y, width, height):
        return [[x, y], [x+width, y], [x+width, y+height], [x, y+height]]

    slab = _courtyard()
    slab[0]["vertices"] = rect(0, 0, (w * 2 + 2) * 1000, (h * 2 + 2) * 1000)
    slab[0]["holes"] = [rect(x * 1000, y * 1000, 1000, 1000)
                        for y in range(1, 2 * h, 2) for x in range(1, 2 * w, 2)]
    return slab


def _slab_query(uid):
    t = {"id": uid}
    return [dict(q, target=t) for q in _courtyard()[2:]] + [
        {"op": "select_faces", "target": t, "by": "bottom"},
        {"op": "export_step", "target": t}]


@pytest.mark.parametrize("layout", [None, (2, 1), (1, 2), (2, 2), (8, 4), (32, 1), (1, 32)])
def test_holed_slabs_match_live_and_reopened_boundaries(document, tmp_path, layout):
    cli, _ = binaries()
    steps = _courtyard() if layout is None else _openings(*layout)
    count = len(steps[0]["holes"])
    n = len(steps[0]["vertices"]) + count * 4
    net = 37 if layout is None else (2 * layout[0] + 2) * (2 * layout[1] + 2) - count
    target = {"ref": "floor"}
    steps.append({"op": "select_faces", "target": target, "by": "bottom"})
    steps.append({"op": "export_step", "target": target})
    original = document.revision
    valid = apply(document, steps, action="validate", access=False)
    assert valid["ok"] and document.revision == original and not document.scene.groups
    live = apply(document, steps)
    assert live["ok"], live.get("error")
    group, = document.scene.groups
    mesh = group.mesh
    assert is_closed(mesh) and signed_volume(mesh) == pytest.approx(net * .25)
    assert (len(mesh.vertices), len(mesh.edges), len(mesh.faces)) == (n*2, n*3, n+2)
    assert all(len(edge.faces) == 2 and edge.curve is None and not edge.soft for edge in mesh.edges)
    assert [len(f.hole_loops) for f in mesh.faces[:2]] == [count, count]

    def checked(rows):
        measure, topo, top, section, bottom, step = rows
        assert measure["geometry"]["edges"] == n * 3
        assert topo["topology"]["watertight"] and topo["topology"]["volume_m3"] == pytest.approx(net * .25)
        for selected, z in ((top, 1), (bottom, -1)):
            assert selected["total"] == 1
            item, = selected["items"]
            assert item["holes"] == count and item["area_m2"] == pytest.approx(net)
            assert item["normal"][2] == z
        assert section["loops"] == 1+count and section["area_m2"] == pytest.approx(net)
        assert step["faces"] == n + 2 and step["volume_m3"] == pytest.approx(net * .25)
        assert step["text"].count("ADVANCED_FACE(") == n + 2
        return [dict(row, id=None) for row in json.loads(json.dumps(rows[:5]))]

    expected = checked(live["results"][2:])
    assert checked(apply(document, _slab_query(group.uid), action="query")["results"]) == expected
    assert apply(document, [], action="undo")["ok"] and not document.scene.groups
    assert apply(document, [], action="redo")["ok"] and document.scene.groups[0] is group
    assert group.mesh is mesh

    dest, host = tmp_path / "courtyard.fm", tmp_path / "workbench.fm"
    native = execute_cli([cli, "run", "--output", dest], recipe("apply", steps))
    assert checked(native["results"][2:]) == expected
    uid = native["results"][0]["object"]["id"]
    query = recipe("query", _slab_query(uid))
    assert checked(execute_cli([cli, "run", "--open", dest], query)["results"]) == expected
    igz.save_scene(document.scene, host)
    for file, saved_id in ((dest, uid), (host, group.uid)):
        reopened = Document(file)
        try:
            restored, = reopened.scene.groups
            assert restored.uid == saved_id
            reply = apply(reopened, _slab_query(saved_id), action="query")
            assert reply["ok"], reply.get("error")
            assert checked(reply["results"]) == expected
        finally:
            reopened.close()


def test_polygon_layer_paint_sharing_and_private_history(document, tmp_path):
    doc = document
    target, copy = {"ref": "floor"}, {"ref": "copy"}
    steps = [{"op": "define_layer", "name": "楼板"}, {"op": "activate_layer", "name": "楼板"},
             *_courtyard()[:2], {"op": "make_component", "target": target},
             {"op": "instance", "target": target, "as": "copy", "origin": [12000, 0, 0]},
             {"op": "define_material", "name": "砖红", "rgb": [188, 73, 52]},
             {"op": "paint", "target": copy, "material": "砖红"},
             _turn(copy, 90), {"op": "inspect", "target": copy}]
    original = doc.revision
    bad = dict(_courtyard()[0], **{"as": "bad"}, holes=[[[0, 0], [100, 0], [100, 100]]])
    rejected = apply(doc, [*steps, bad])
    assert rejected["error"]["code"] == "polygon" and not rejected["results"]
    assert not doc.scene.groups and not doc.history.undo_stack and doc.revision == original
    good = apply(doc, steps)
    assert good["ok"] and good["results"][-1]["topology"]["volume_m3"] == pytest.approx(9.25)
    a, b = doc.scene.groups
    assert a.mesh is b.mesh and a.layer == b.layer == "楼板"
    assert a.material is None and b.material["mat"] == "砖红"
    assert apply(doc, [_separate(b)])["ok"] and a.mesh is not b.mesh
    assert all(len(m.faces[0].hole_loops) == 2 for m in (a.mesh, b.mesh))
    assert apply(doc, [], action="undo")["ok"] and a.mesh is b.mesh
    assert apply(doc, [], action="redo")["ok"] and a.mesh is not b.mesh

    file = tmp_path / "layered.fm"
    igz.save_scene(doc.scene, file)
    other = Document(file)
    try:
        left, right = other.scene.groups
        assert (left.uid, right.uid) == (a.uid, b.uid)
        assert left.mesh is not right.mesh and left.layer == right.layer == "楼板"
        assert left.material is None and right.material["mat"] == "砖红"
        topo = apply(other, [{"op": "inspect", "target": {"id": right.uid}}], action="query")
        assert topo["results"][0]["topology"]["volume_m3"] == pytest.approx(9.25)
    finally:
        other.close()


@pytest.mark.parametrize("flat", [True, False])
def test_aligned_slabs_keep_deferred_rings_and_an_editable_private_copy(document, tmp_path, flat):
    from core import lazy_mesh

    doc = document
    steps = _openings(8, 4)[:1 if flat else 2]
    target = {"ref": "floor"}
    result = apply(doc, [*steps, {"op": "make_component", "target": target},
                         {"op": "instance", "target": target, "origin": [0, 0, 0]}])
    assert result["ok"], result.get("error")
    a, b = doc.scene.groups
    assert a.mesh is b.mesh and not a.ext and not b.ext
    plan = lazy_mesh.plan_of(a.mesh)
    assert plan is not None
    assert plan.ring_counts.tolist() == ([33] if flat else [33, 33] + [1] * 132)
    assert len(plan.edges) == (132 if flat else 396)
    assert not plan.soft.any() and not plan.hidden.any() and set(plan.curve) == {None}
    t = {"id": a.uid}
    query = [{"op": "measure", "target": t}, {"op": "inspect", "target": t},
             {"op": "select_faces", "by": "top", "target": t}]
    expected = apply(doc, query, action="query")
    assert expected["ok"], expected.get("error")
    measurement, inspection, top = expected["results"]
    assert measurement["geometry"]["faces"] == (1 if flat else 134)
    assert inspection["topology"]["watertight"] is (not flat)
    assert inspection["topology"]["volume_m3"] == (None if flat else pytest.approx(37))
    assert top["total"] == 1 and top["items"][0]["area_m2"] == pytest.approx(148)
    assert top["items"][0]["holes"] == 32
    assert lazy_mesh.plan_of(a.mesh) is plan
    assert apply(doc, [_separate(b)])["ok"] and a.mesh is not b.mesh
    other = lazy_mesh.plan_of(b.mesh)
    assert other is not None and other is not plan
    assert apply(doc, [], action="undo")["ok"] and a.mesh is b.mesh
    assert apply(doc, [], action="redo")["ok"] and lazy_mesh.plan_of(b.mesh) is other
    dest = tmp_path / "openings.fm"
    igz.save_scene(doc.scene, dest)
    assert lazy_mesh.plan_of(a.mesh) is plan
    assert len(b.mesh.faces[0].hole_loops) == 32
    assert lazy_mesh.plan_of(b.mesh) is None and lazy_mesh.plan_of(a.mesh) is plan
    assert all(e.curve is None and not e.soft and not e.hidden for e in b.mesh.edges)
    assert all(len(e.faces) == (1 if flat else 2) for e in b.mesh.edges)
    assert len(a.mesh.faces[0].hole_loops) == 32
    assert apply(doc, query, action="query")["results"] == expected["results"]
    loaded = Document(dest)
    try:
        left, right = loaded.scene.groups
        assert left.mesh is not right.mesh
        assert apply(loaded, query, action="query")["results"] == expected["results"]
    finally:
        loaded.close()


@pytest.mark.parametrize("many", [False, True])
def test_existing_profile_extrusion_rebinds_mesh_and_rolls_back_history(document, tmp_path, monkeypatch, many):
    from core import lazy_mesh

    doc = document
    shape = (_openings(8, 4) if many else _courtyard())[0]
    holes = len(shape["holes"])
    initial = [{"op": "define_layer", "name": "构造"}, {"op": "activate_layer", "name": "构造"}, shape,
               {"op": "define_material", "name": "旧", "rgb": [160, 54, 70]},
               {"op": "paint", "target": {"ref": "floor"}, "material": "旧"}]
    assert apply(doc, initial)["ok"]
    group, = doc.scene.groups
    doc.scene.select([group])
    uid, before, old_paint = group.uid, group.mesh, group.material
    plan = lazy_mesh.plan_of(before)
    t = {"id": uid}
    assert (plan is not None) is many
    lift = {"op": "extrude", "target": {"ref": "plate"}, "height": 250}
    inspect, measure = ({"op": op, "target": t} for op in ("inspect", "measure"))
    steps = [{"op": "find_objects", "filter": {"name": shape["name"]}, "as": "plate"},
             measure, inspect, {"op": "rename", "target": t, "name": "Raised"}, _turn(t, 90),
             lift, measure, inspect, {"op": "select_faces", "target": t, "by": "top"},
             {"op": "define_material", "name": "新", "rgb": [0, 54, 64]},
             {"op": "paint", "target": t, "material": "新"}]
    state = doc.revision, doc.scene.version, doc.history.state, doc.history.undo_stack[:], doc.history.redo_stack[:]

    def unchanged():
        assert state == (doc.revision, doc.scene.version, doc.history.state,
                         doc.history.undo_stack, doc.history.redo_stack)
        assert group.mesh is before and lazy_mesh.plan_of(before) is plan
        assert group.name == shape["name"] and group.material is old_paint
        assert "新" not in doc.scene.materials and doc.scene.selection == {group}

    pre = apply(doc, steps, action="preview", access=False)
    assert pre["ok"], pre.get("error")
    assert apply(doc, steps, action="validate", access=False)["ok"]
    assert apply(doc, steps, access=False)["error"]["code"] == "permission"
    bad = apply(doc, [*steps, lift])
    assert not bad["ok"] and not bad["events"] and not bad["results"] and bad["error"]["step"] == len(steps)
    unchanged()
    seen = []
    rebind = doc.history._rebind_dimensions

    def fail_after_rebind():
        rebind()
        seen.append(group.mesh)
        raise ValueError("Fail after replacement and before accepting history")

    with monkeypatch.context() as m:
        m.setattr(doc.history, "_rebind_dimensions", fail_after_rebind)
        assert apply(doc, steps)["error"]["code"] == "commit"
    assert seen and seen[0] is not before
    unchanged()
    good = apply(doc, steps)
    assert good["ok"] and pre["results"] == good["results"]
    event, = good["events"]
    changes = event["changes"]
    assert changes["updated"] == [uid] and not (changes["created"] or changes["removed"])
    rows = good["results"]
    assert rows[1]["geometry"]["faces"] == 1 and not rows[2]["topology"]["watertight"]
    assert rows[6]["geometry"]["faces"] == (134 if many else 16)
    assert rows[7]["topology"]["volume_m3"] == pytest.approx(37 if many else 9.25)
    assert rows[8]["items"][0]["holes"] == holes
    after = group.mesh
    assert after is not before and (lazy_mesh.plan_of(after) is not None) is many
    assert group.name == "Raised" and group.material["mat"] == "新" and group.layer == "构造"
    assert apply(doc, [measure, inspect], action="query")["results"] == rows[6:8]
    assert apply(doc, [], action="undo")["ok"]
    assert group.mesh is before and lazy_mesh.plan_of(before) is plan
    assert group.material is old_paint and "新" not in doc.scene.materials
    assert apply(doc, [measure, inspect], action="query")["results"] == rows[1:3]
    assert apply(doc, [], action="redo")["events"][0]["changes"] == changes
    assert group.mesh is after and group.uid == uid and doc.scene.selection == {group}
    file = tmp_path / "raised.fm"
    igz.save_scene(doc.scene, file)
    loaded = Document(file)
    try:
        only, = loaded.scene.groups
        assert only.uid == uid and only.layer == "构造" and only.material["mat"] == "新"
        assert apply(loaded, [measure, inspect], action="query")["results"] == rows[6:8]
        assert len(only.mesh.faces[0].hole_loops) == holes
    finally:
        loaded.close()


@pytest.mark.parametrize("case", ["curve", "hidden", "material", "layer", "soft", "interior", "attribute",
                                  "loose", "owner", "kept", "child", "sibling", "ifc", "reversed", "locked"])
def test_extruding_an_existing_profile_preserves_protected_data(document, case):
    from core.group import Group
    from PySide6.QtGui import QVector3D

    doc = document
    assert apply(doc, [_courtyard()[0]])["ok"]
    group, = doc.scene.groups
    mesh = group.mesh
    face, = mesh.faces
    if case in ("curve", "hidden", "material", "layer", "soft"):
        setattr(mesh.edges[1], case, {"curve": 10, "material": {"x": 1}, "layer": "0"}.get(case, True))
    elif case == "interior":
        face.interior = True
    elif case == "attribute":
        face.attrs["back"] = {"texture": "leaf"}
    elif case == "loose":
        mesh.add_edge(QVector3D(0, 0, 1), QVector3D(1, 0, 2))
    elif case in ("child", "sibling", "kept"):
        other = Group(mesh=mesh)
        other.hidden = True
        if case == "child":
            parent = Group()
            parent.adopt([other])
            doc.scene.groups.append(parent)
        elif case == "kept":
            doc.scene.kept_components.append(other)
        else:
            doc.scene.groups.append(other)
    elif case == "owner":
        group.owner = Group()
    elif case == "ifc":
        group.ifc = {"class": "IfcSlab"}
    elif case == "reversed":
        face.loop.reverse()
    else:
        group.locked = True
    old = (group.name, doc.revision, doc.history.undo_stack[:], mesh.capture_state())
    t = {"id": group.uid}
    r = apply(doc, [{"op": "rename", "target": t, "name": "new"},
                    {"op": "extrude", "target": t, "height": 250}])
    assert not r["ok"] and r["error"]["code"] == ("locked" if case == "locked" else "not_rectangle")
    assert group.mesh is mesh and (group.name, doc.revision, doc.history.undo_stack, mesh.capture_state()) == old
