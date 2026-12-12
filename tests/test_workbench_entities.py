# SPDX-License-Identifier: GPL-3.0-or-later
"""Entity-specific workbench commands share the native document/history path."""
from urllib.error import HTTPError

import pytest
from PySide6.QtGui import QVector3D as V

from core import openings
from core.scene import Scene
from formats import igz
from tests.test_cut_opening_1272 import _wall, _window
from tests.test_formo_workbench import request_workbench  # noqa: F401


def test_snapshot_groups_curves_once_and_keeps_visible_seed_order(monkeypatch):
    from scripts.formo_workbench import Document
    from core.layers import Layer
    from core.mesh import Mesh

    doc = Document()
    mesh = doc.scene.mesh
    doc.scene.layers.append(Layer("Hidden", visible=False))
    first, second, invalid = (Mesh.next_curve_id() for _ in range(3))
    for x, key in [(0, first), (4, second)]:
        points = [V(x + 1, 0, 0), V(x, 1, 0), V(x - 1, 0, 0), V(x, -1, 0)]
        for p, q in zip(points, points[1:] + points[:1]):
            mesh.add_edge(p, q).curve = key
    mesh.edges[0].layer = "Hidden"
    mesh.edges.insert(1, mesh.edges.pop(4))
    mesh.add_edge(V(7, 0, 0), V(8, 0, 0)).curve = invalid
    monkeypatch.setattr(mesh, "curve_edges", lambda edge: pytest.fail("Unexpected full mesh scan"))
    assert doc.snapshot("test")["mesh"]["circle_centers"] == [(4., 0., 0.), (0., 0., 0.)]


def test_entity_curve_resamples_real_geometry_and_retains_history_selection(request_workbench):
    request = request_workbench
    start = request("/api/session", {})
    route = f"/api/session/{start['session']}"

    def command(op, **fields):
        return request(route + "/command", {"op": op, **fields})

    command("new")
    arc = command("arc3", start=[-4, 0, 0], through=[-3, 1, 0], end=[-2, 0, 0], segments=8)
    ids = arc["editable_edges"]
    details = request(route + "/entity-properties", {"ids": ids})
    assert details["curve"] == {"segments": 8, "minimum": 2, "maximum": 999,
                                "closed": False, "flat": True, "radius": 1.0, "layers": ["Layer 0"]}
    assert not request(route + "/entity-properties", {"ids": ids[:1]})["curve"]
    with pytest.raises(HTTPError, match="400"):
        command("curve_segments", ids=ids, count=1)
    assert request(route) == arc
    changed = command("curve_segments", ids=ids, count=16)
    assert len(changed["selection"]) == len(changed["mesh"]["edges"]) == 16
    assert {-4.0, -2.0} <= {point[0] for edge in changed["mesh"]["edges"] for point in edge["points"]}
    undone = command("undo")
    assert undone["curve_history"] and len(undone["selection"]) == 8
    redone = command("redo")
    assert redone["curve_history"] and len(redone["selection"]) == 16
    reopened = request(route + "/open?name=arc.igz", request(route + "/download"), "application/octet-stream")
    assert request(route + "/entity-properties", {"ids": reopened["editable_edges"]})["curve"]["segments"] == 16


def test_entity_soften_and_harden_share_the_inner_seam(request_workbench, tmp_path):
    request = request_workbench
    scene = Scene()
    a, b, c, d = V(0, 0, 1), V(2, 0, 1), V(2, 2, 1), V(0, 2, 2)
    scene.mesh.add_face([a, b, c])
    scene.mesh.add_face([a, c, d])
    source = tmp_path / "Seam.igz"
    igz.save_scene(scene, source)
    opened = request("/api/session/open?name=seam.igz", source.read_bytes(), "application/octet-stream")
    route = f"/api/session/{opened['session']}"
    ids = [obj["id"] for obj in opened["objects"]]

    def soften(value):
        return request(route + "/command", {"op": "edge_soften", "ids": ids, "soft": value})

    details = request(route + "/entity-properties", {"ids": ids})
    assert details["soften"] and not details["harden"]
    soft = soften(True)
    assert len(opened["mesh"]["edges"]) - len(soft["mesh"]["edges"]) == 1
    details = request(route + "/entity-properties", {"ids": ids})
    assert not details["soften"] and details["harden"]
    assert len(soften(False)["mesh"]["edges"]) == len(opened["mesh"]["edges"])
    assert request(route + "/command", {"op": "undo"})["mesh"] == soft["mesh"]


def test_entity_cut_opening_actually_opens_the_host_and_round_trips(request_workbench, tmp_path):
    request = request_workbench
    scene = Scene()
    _wall(scene.mesh)
    window = _window(mark=False)
    scene.groups.append(window)
    source = tmp_path / "Window.igz"
    igz.save_scene(scene, source)
    opened = request("/api/session/open?name=window.igz", source.read_bytes(), "application/octet-stream")
    route = f"/api/session/{opened['session']}"
    target = {"ids": [window.uid]}
    assert request(route + "/entity-properties", target)["opening"] == {"all": False, "any": False, "cut": 0}
    cut = request(route + "/command", {"op": "cut_opening", "enabled": True, **target})
    assert len(cut["mesh"]["triangles"]) > len(opened["mesh"]["triangles"])
    assert request(route + "/entity-properties", target)["opening"] == {"all": True, "any": True, "cut": 1}
    undone = request(route + "/command", {"op": "undo"})
    assert len(undone["mesh"]["triangles"]) == len(opened["mesh"]["triangles"])
    request(route + "/command", {"op": "redo"})
    saved = tmp_path / "Window cut.igz"
    saved.write_bytes(request(route + "/download"))
    reopened = Scene()
    igz.load_into(reopened, saved)
    assert openings.wants_opening(reopened.groups[0])
    assert sum(len(face.hole_loops) for face in reopened.mesh.faces) == 2
