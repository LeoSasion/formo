# SPDX-License-Identifier: GPL-3.0-or-later
"""Preview follows the very same clipboard anchor and placement as PasteTool."""
from urllib.error import HTTPError

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D

from core.group import Group
from scripts.formo_workbench import Document
from scripts.workbench_components import paste_preview
from tests.test_formo_workbench import request_workbench  # noqa: F401


def _translated(edges, delta=(0, 0, 0)):
    return {tuple(sorted(tuple(x + d for x, d in zip(point, delta))
                         for point in segment["points"])) for segment in edges}


def test_nested_clipboard_preview_matches_stamp_after_cut_and_undo():
    doc = Document()
    parent, child = Group(name="Assembly"), Group(name="Frame")
    child.mesh.add_face([QVector3D(x, y, 0) for x, y in ((0, 0), (3, 0), (3, 1), (0, 1))])
    child.xform = QMatrix4x4()
    child.xform.translate(3, 2, 5)
    parent.xform = QMatrix4x4()
    parent.xform.translate(7, 3, 2)
    parent.children.append(child)
    doc.scene.groups.append(parent)
    original = doc.snapshot("test")
    doc.command({"op": "cut", "ids": [parent.uid]})
    state = doc.history.state
    wire = paste_preview(doc.scene, doc.clipboard)
    assert doc.history.state == state
    assert wire["reference"] == (10, 5, 7)
    assert _translated(wire["mesh"]["edges"], wire["reference"]) == _translated(original["mesh"]["edges"])
    target = [3, -4, 6]
    doc.command({"op": "paste", "point": target})
    assert _translated(wire["mesh"]["edges"], target) == _translated(doc.snapshot("test")["mesh"]["edges"])
    doc.command({"op": "undo"})
    assert doc.history.state == state
    assert not doc.scene.groups


def test_holes_edges_and_dense_clipboards_are_relative_to_the_reference():
    doc = Document()
    ref = QVector3D(10, 4, 5)
    def ring(lo, hi):
        return [ref + QVector3D(x, y, 0) for x, y in ((lo, lo), (hi, lo), (hi, hi), (lo, hi))]
    clip = {"ref": ref, "groups": [], "faces": [(ring(0, 5), [ring(1, 3)], {})],
            "edges": [(ref, ref + QVector3D(0, 0, 2), False, None)]}
    edges = _translated(paste_preview(doc.scene, clip)["mesh"]["edges"])
    assert len(edges) == 9
    assert ((1, 1, 0), (3, 1, 0)) in edges
    assert ((0, 0, 0), (0, 0, 2)) in edges
    clip["edges"] *= 16000
    assert len(paste_preview(doc.scene, clip)["mesh"]["edges"]) <= 6000


def test_workbench_paste_preview_is_read_only_and_session_local(request_workbench):
    request = request_workbench
    route = "/api/session/" + request("/api/session", {"kind": "new"})["session"]
    preview = route + "/paste-preview"
    with pytest.raises(HTTPError, match="400"):
        request(preview)
    face = request(route + "/command", {"op": "rectangle", "start": [8, 3], "end": [10, 6]})
    before = request(route + "/command?sync=3", {"op": "copy", "ids": [face["selected"]]})
    wire = request(preview)
    assert wire["reference"] == [8, 3, 0]
    assert _translated(wire["mesh"]["edges"], wire["reference"]) == _translated(face["mesh"]["edges"])
    assert request(route + "?sync=3")["revision"] == before["revision"]
    with pytest.raises(HTTPError, match="403"):
        request(preview, Origin="https://example.test")
    with pytest.raises(HTTPError, match="404"):
        request("/api/session/missing/paste-preview")
