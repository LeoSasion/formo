# SPDX-License-Identifier: GPL-3.0-or-later
"""The workbench's diagnoses point to world geometry and repairs have history."""
from urllib.error import HTTPError

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core.group import Group
from core.scene import Scene
from formats import igz
from tests.test_cut_opening_1272 import _wall
from tests.test_formo_workbench import request_workbench  # noqa: F401


def test_diagnostics_locate_and_repair_current_then_all(request_workbench, tmp_path):
    scene = Scene()
    _wall(scene.mesh)
    scene.mesh.remove_face(next(face for face in scene.mesh.faces if face.normal().z() > 0.9))
    scene.mesh.add_edge(V(4, 0, 0), V(5, 0, 0))
    projected = Group(name="Placed profile")
    projected.mesh.add_edge(V(0, 0, 0), V(1, 0, 0))
    projected.xform = QMatrix4x4()
    projected.xform.translate(8, 9, 0)
    scene.groups.append(projected)
    locked = Group(name="Locked profile")
    locked.mesh.add_edge(V(50, 0, 0), V(51, 0, 0))
    locked.locked = True
    scene.groups.append(locked)
    source = tmp_path / "Solid issues.igz"
    igz.save_scene(scene, source)
    request = request_workbench
    opened = request("/api/session/open?name=diagnostic.igz", source.read_bytes(), "application/octet-stream")
    route = f"/api/session/{opened['session']}"

    def scan(query=""):
        return request(route + "/solid-inspector" + query)

    def command(op, **values):
        return request(route + "/command", {"op": op, **values})

    result = scan()
    assert [issue["kind"] for issue in result["issues"]] == ["open", "stray"]
    assert len(result["geometry"]["segments"]) == 4
    assert all(p[2] == 2.5 for line in result["geometry"]["segments"] for p in line)
    stray = scan("?row=active&index=1")
    assert stray["geometry"]["segments"] == [[[4, 0, 0], [5, 0, 0]]]
    placed = scan(f"?preferred={projected.uid}")
    assert placed["row"] == projected.uid
    assert placed["geometry"]["segments"] == [[[8, 9, 0], [9, 9, 0]]]
    assert placed["geometry"]["selection"] == [projected.uid]
    protected = scan(f"?row={locked.uid}")
    assert protected["issues"] == [{"kind": "stray", "repairable": False, "blocked": "protected"}]
    with pytest.raises(HTTPError, match="400"):
        command("solid_inspector_repair", row=locked.uid, index=0)

    command("solid_inspector_repair", row="active", index=1)
    assert [issue["kind"] for issue in scan()["issues"]] == ["open"]
    command("undo")
    assert scan()["issues"] == result["issues"]
    command("redo")
    assert len(scan()["issues"]) == 1
    command("solid_inspector_repair", all=True)
    assert scan("?row=active")["rows"][0]["sound"]
    assert scan(f"?row={projected.uid}")["issues"] == []
    assert scan(f"?row={locked.uid}")["issues"] == protected["issues"]
    command("undo")
    assert scan(f"?row={projected.uid}")["issues"] == placed["issues"]
    command("redo")
    reopened = request(route + "/open?name=repairs.igz", request(route + "/download"), "application/octet-stream")
    assert reopened["name"] == "repairs.igz"
    assert scan("?row=active")["rows"][0]["sound"]
