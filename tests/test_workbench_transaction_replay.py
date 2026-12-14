# SPDX-License-Identifier: GPL-3.0-or-later
"""Exercise both Workbench request contracts, including disk and failure boundaries."""
import json
from urllib.error import HTTPError
from zipfile import ZipFile

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core.group import Group
from core.history import History, SnapshotCompound
from core.scene import Scene
from formats import igz
from tests.test_workbench_projects import project_request  # noqa: F401


def _headers(client):
    return {"X-Formo-Client": client, "X-Formo-Sync": "3", "X-Formo-Geometry": "prototypes-v1"}


def _drawing(path, version, monkeypatch):
    scene = Scene()
    a = Group(name="Frame")
    b = Group(a.mesh, name="Frame")
    face = a.mesh.add_face(
        [V(), V(3, 0, 0), V(3, 3, 0), V(0, 3, 0)],
        [[V(1, 1, 0), V(1, 2, 0), V(2, 2, 0), V(2, 1, 0)]])
    face.attrs.update(mat="red", color=[.8, 0., .2], opacity=.75)
    a.mesh.edges[0].material = {"mat": "blue", "color": [0., 0., 1.]}
    for offset, group in enumerate((a, b)):
        group.component = True
        group.xform = QMatrix4x4()
        group.xform.translate(5 * offset, 0, 0)
        scene.groups.append(group)
    if version == 3:
        # Force the real binary writer on a small fixture.
        monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
        monkeypatch.setattr(igz, "_BULK_MIN", 1)
    igz.save_scene(scene, path)
    if version == 2:
        document = json.loads(path.read_bytes())
        document["igz_format"] = 2
        with ZipFile(path, "w") as archive:
            archive.writestr("document.json", json.dumps(document))
    if version == 1:
        assert json.loads(path.read_bytes())["igz_format"] == 1
    else:
        with ZipFile(path) as archive:
            assert json.loads(archive.read("document.json"))["igz_format"] == version
            assert any(p.startswith("geom/") for p in archive.namelist()) == (version == 3)
    return a.uid, b.uid


@pytest.mark.parametrize("version", [1, 2, 3])
def test_shared_component_log_survives_save_at_every_step(
        project_request, tmp_path, monkeypatch, version):
    source = tmp_path / "original.fm"
    a, b = _drawing(source, version, monkeypatch)
    steps = [None, dict(op="move", id=a, delta=[.125, -1, 2]), dict(op="delete", id=b),
             dict(op="undo"), dict(op="redo"), dict(op="undo"), dict(op="undo")]
    logs = []
    for client in ("desktop", "web"):
        headers = _headers(client)
        log = []
        state = project_request("/open?name=original.fm", source.read_bytes(), **headers)
        route = "/" + state["session"]
        for index, args in enumerate(steps):
            if args:
                ack = project_request(route + "/command?base=" + state["revision"], args, **headers)
                state = project_request(route, **headers)
                assert state["revision"] == ack["revision"]
                assert state["history_state"] == ack["history_state"]
            deleted = index in (2, 4)
            assert state["can_undo"] == (index not in (0, 6))
            assert state["can_redo"] == (index in (3, 5, 6))
            mesh = state["mesh"]
            assert len(mesh.get("geometry_prototypes", [])) == (0 if deleted else 1)
            assert {row["id"] for row in state["objects"]} == ({a} if deleted else {a, b})
            if not deleted:
                assert [p["object"] for p in mesh["prototype_placements"]] == [a, b]
                assert len(mesh["geometry_prototypes"][0]["triangles"]) == 8
            placement = mesh["instance_placements"][a]
            assert placement[12:15] == ([0, 0, 0] if index in (0, 6) else [.125, -1, 2])
            saved = project_request(route + "/download?base=" + state["revision"], **headers)
            reopened = project_request("/open?name=copy.fm", saved, **headers)
            assert not reopened["can_undo"] and not reopened["can_redo"]
            # Reopening creates a new runtime target. Placement UIDs survive.
            assert reopened["document_id"] != state["document_id"]
            assert reopened["objects"] == state["objects"]
            assert reopened["mesh"] == mesh
            assert project_request("/" + reopened["session"], method="DELETE", **headers) == {}
            assert project_request(route, **headers) == state
            log.append((state["objects"], mesh))
        assert log[0] == log[-1] and log[1] == log[3] == log[5] and log[2] == log[4]
        assert project_request(route, method="DELETE", **headers) == {}
        logs.append(log)
    assert logs[0] == logs[1]


@pytest.mark.parametrize("client", ["desktop", "web"])
def test_failed_commit_refreshes_revision_without_replaying_edit(
        project_request, monkeypatch, tmp_path, client):
    headers = _headers(client)
    monkeypatch.setattr(History, "error_log", str(tmp_path / "test-failure.log"))
    initial = project_request("", {"kind": "new"}, **headers)
    route = "/" + initial["session"]
    rectangle = {"op": "rectangle", "start": [0, 0, 0], "end": [3, 2, 0]}
    project_request(route + "/command?base=" + initial["revision"], rectangle, **headers)
    ready = project_request(route, **headers)
    base = route + "/command?base=" + ready["revision"]
    diagonal = {"op": "line", "start": [0, 0, 0], "end": [3, 2, 0]}
    original = SnapshotCompound.do
    calls = []

    def interrupted(self, scene, **options):
        original(self, scene, **options)
        calls.append(len(scene.mesh.faces))
        raise ValueError("interrupted after split")

    with monkeypatch.context() as m:
        m.setattr(SnapshotCompound, "do", interrupted)
        with pytest.raises(HTTPError) as conflict:
            project_request(base, diagonal, **headers)
        with conflict.value as error:
            assert error.code == 409
            current = json.load(error)["current"]
    assert calls == [2]
    assert current["revision"] != ready["revision"]
    for key in ("document_id", "history_state", "can_undo", "can_redo", "mesh", "objects"):
        assert current[key] == ready[key]
    with pytest.raises(HTTPError) as stale:
        project_request(base, diagonal, **headers)
    with stale.value as error:
        assert error.code == 409 and json.load(error)["current"] == current
    project_request(route + "/command?base=" + current["revision"], diagonal, **headers)
    split = project_request(route, **headers)
    assert len(split["objects"]) == 2
    project_request(route + "/command?base=" + split["revision"], {"op": "undo"}, **headers)
    undone = project_request(route, **headers)
    assert undone["history_state"] == ready["history_state"] and undone["can_redo"]
    # Face handles are revision-local. This one was absent in the split
    # snapshot. Check its new handle everywhere before comparing the data.
    face, = undone["objects"]
    before, = ready["objects"]
    assert dict(face, id=before["id"]) == before
    for key in ("triangles", "face_outlines", "edges"):
        assert {row["object"] for row in undone["mesh"][key]} == {face["id"]}
        for row in undone["mesh"][key]:
            row["object"] = before["id"]
    assert undone["mesh"] == ready["mesh"]
    assert project_request(route, method="DELETE", **headers) == {}
