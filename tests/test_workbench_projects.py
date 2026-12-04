# SPDX-License-Identifier: GPL-3.0-or-later
"""The native project switcher keeps live history and writes real recovery IGZs."""
import json
from threading import Thread
from urllib.error import HTTPError
from urllib.parse import urlencode
from urllib.request import Request, urlopen

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D

from core.dimension import Dimension
from core.group import Group, copy_group
from core.scene import Scene
from formats import igz
from scripts import formo_workbench
from scripts.formo_workbench import DEMO, WorkbenchServer


@pytest.fixture
def project_request():
    with WorkbenchServer(0, None) as server:
        worker = Thread(target=server.serve_forever)
        worker.start()
        try:
            def request(route, data=None, *, method=None, **headers):
                mime = "application/json"
                if isinstance(data, dict):
                    data = json.dumps(data).encode()
                elif data is not None:
                    mime = "application/octet-stream"
                query = Request(f"{server.origin}/api/session{route}", data=data,
                                headers={"Content-Type": mime, **headers}, method=method)
                with urlopen(query, timeout=15) as response:
                    if response.headers.get_content_type() == "application/json":
                        return json.load(response)
                    return response.read()

            yield request
        finally:
            server.shutdown()
            worker.join()


def test_projects_keep_independent_histories_when_opened_or_closed(project_request):
    request = project_request
    empty = request("", {"kind": "new"})
    blank_route = "/" + empty["session"]
    assert not empty["objects"]
    added = request(blank_route + "/command", {
        "op": "rectangle", "start": [0, 0, 0], "end": [2, 1, 0],
    })
    assert added["can_undo"] and len(added["objects"]) == 1
    with pytest.raises(HTTPError, match="400"):
        request("/open?name=Invalid.igz", b"invalid")
    opened = request("/open?name=Courtyard-copy.igz", DEMO.read_bytes())
    opened_route = "/" + opened["session"]
    assert opened_route != blank_route
    assert opened["name"] == "Courtyard-copy.igz" and not opened["can_undo"]
    assert request(blank_route)["objects"] == added["objects"]
    undone = request(blank_route + "/command", {"op": "undo"})
    assert not undone["objects"] and undone["can_redo"]
    assert request(opened_route)["objects"] == opened["objects"]
    assert request(opened_route, method="DELETE") == {}
    with pytest.raises(HTTPError, match="404"):
        request(opened_route)
    redone = request(blank_route + "/command", {"op": "redo"})
    assert [obj["bounds"] for obj in redone["objects"]] == [obj["bounds"] for obj in added["objects"]]
    sample = request("", {"kind": "demo"})
    assert sample["name"] == DEMO.name and sample["objects"]


def test_web_projects_retire_and_expire_without_affecting_desktop(project_request, monkeypatch):
    request = project_request
    now = 0
    monkeypatch.setattr(formo_workbench, "monotonic", lambda: now)
    web = {"X-Formo-Client": "web"}

    def session(data, **headers):
        return "/" + request("", data, **headers)["session"]

    desktop = session({"kind": "new"})
    abandoned = session({"kind": "new"}, **web)
    active = session({"kind": "new"}, **web)
    uploaded = "/" + request("/open?name=copy.igz", DEMO.read_bytes(), **web)["session"]

    assert request(uploaded + "/retire", method="POST") == {}
    assert request(uploaded + "/retire", method="POST") == {}
    with pytest.raises(HTTPError, match="404"):
        request(uploaded)
    with pytest.raises(HTTPError, match="404"):
        request(desktop + "/retire", method="POST")

    now = formo_workbench.WEB_SESSION_TTL - 1
    assert request(active + "/heartbeat", method="POST") == {}
    now += 2
    assert request(desktop)["session"] == desktop[1:]
    with pytest.raises(HTTPError, match="404"):
        request(abandoned)
    assert request(active)["session"] == active[1:]


def add_square(mesh, origin=(0, 0)):
    x0, y0 = origin
    mesh.add_face([QVector3D(x0 + x, y0 + y, 0)
                   for x, y in [(0, 0), (2, 0), (2, 2), (0, 2)]])


def test_group_edit_recovery_settles_nested_shared_components_in_copy(project_request, tmp_path):
    request = project_request
    source = Scene()
    add_square(source.mesh, (-4, -4))
    dimension = Dimension(QVector3D(-4, -4, 0), QVector3D(-2, -4, 0), QVector3D(0, -1, 0))
    dimension.bind(source)
    source.dimensions.append(dimension)
    left = Group(name="Left Component")
    left.xform = QMatrix4x4()
    child = Group(name="Shared part")
    # A connected topology graph cannot be copied via recursive deepcopy.
    for x in range(10):
        for y in range(10):
            add_square(child.mesh, (2 * x, 2 * y))
    left.children = [child]
    right = copy_group(left, QVector3D(8, 0, 0))
    right.name = "Right Component"
    # Some old documents predate synchronized parts. An untouched recovery
    # must not propagate a sibling's per-placement data into that copy.
    right.children[0].name = "Older sibling part"
    source.groups = [left, right]
    path = tmp_path / "Source.igz"
    igz.save_scene(source, path)
    opened = request("/open?name=Source.igz", path.read_bytes())
    route = "/" + opened["session"]

    def command(op, **data):
        return request(route + "/command", {"op": op, **data})

    def recover(camera=None):
        query = "?" + urlencode({"camera": json.dumps(camera)}) if camera else ""
        recovery = tmp_path / "Recovery.igz"
        recovery.write_bytes(request(route + "/recovery" + query))
        clone = Scene()
        igz.load_into(clone, recovery)
        return clone

    command("enter_group", id=left.uid)
    untouched = recover()
    assert untouched.groups[1].children[0].name == "Older sibling part"
    assert request(route)["edit_path"] == ["Left Component"]
    entered = command("enter_group", id=left.children[0].uid)
    face = next(obj for obj in entered["objects"] if obj["kind"] == "face")
    edited = command("push_pull", id=face["id"], height=1)
    camera = {"target": [4, 1, 1], "distance": 12, "yaw": 0.2, "pitch": 0.5,
              "fov_deg": 40, "perspective": False}
    clone = recover(camera)
    assert not clone.edit_group and len(clone.mesh.faces) == 1
    assert clone.camera_home == camera
    assert clone.dimensions[0].a == QVector3D(-4, -4, 0)
    assert clone.dimensions[0].b == QVector3D(-2, -4, 0)
    left_after, right_after = clone.groups
    assert left_after.mesh is right_after.mesh
    assert left_after.children[0].mesh is right_after.children[0].mesh
    assert max(v.position.z() for v in left_after.children[0].mesh.vertices) == 1
    still_live = request(route)
    assert still_live["mesh"]["camera_home"] == opened["mesh"]["camera_home"]
    assert still_live["edit_path"] == edited["edit_path"]
    assert still_live["objects"] == edited["objects"]
    assert still_live["can_undo"] == edited["can_undo"]
    command("leave_all_groups")
    undo = command("undo")
    assert max(obj["bounds"][1][2] for obj in undo["objects"]) == 0
    redo = command("redo")
    assert max(obj["bounds"][1][2] for obj in redo["objects"]) == 1


def test_courtyard_recovery_with_group_open_keeps_scene_and_root_history(project_request, tmp_path):
    request = project_request
    demo = request("", {})
    route = "/" + demo["session"]
    canopy = next(obj for obj in demo["objects"] if obj["name"] == "Canopy")
    request(route + "/command", {"op": "enter_group", "id": canopy["id"]})
    edit = request(route + "/command", {
        "op": "rectangle", "start": [0, 0, 10], "end": [1, 1, 10],
    })
    recovery = tmp_path / "Courtyard recovery.igz"
    recovery.write_bytes(request(route + "/recovery"))
    model = Scene()
    igz.load_into(model, recovery)
    assert [view.name for view in model.saved_views] == ["Perspective", "Ground Floor", "Elevation"]
    recovered_canopy = next(group for group in model.groups if group.uid == canopy["id"])
    assert max(v.position.z() for v in recovered_canopy.mesh.vertices) == 10
    current = request(route)
    assert current["edit_path"] == edit["edit_path"] == ["Canopy"]
    assert current["objects"] == edit["objects"]
