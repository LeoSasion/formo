# SPDX-License-Identifier: GPL-3.0-or-later
"""Coordinates shared by the active mesh's snapshot must stay local to that reply."""
from PySide6.QtGui import QVector3D as V

from scripts.formo_workbench import Document, _compact_json


def points(data):
    for row in data["triangles"] + data["edges"]:
        yield from row["points"]
    for outline in data["face_outlines"]:
        for loop in outline["loops"]:
            yield from loop


def test_shared_coordinates_follow_mesh_edits_without_changing_previous_snapshot():
    doc = Document()
    mesh = doc.scene.mesh
    face = mesh.add_face([V(), V(1, 0, 0), V(1, 1, 0), V(0, 1, 0)])
    before = doc.snapshot("test")["mesh"]
    original = _compact_json(before)
    assert len({id(p) for p in points(before)}) == 4

    # The position keeps its identity while its coordinates change.
    face.loop[0].position.setX(-1)
    after = doc.snapshot("test")
    assert after["objects"][0]["bounds"][0][0] == -1
    assert (-1., 0., 0.) in points(after["mesh"])
    assert (0., 0., 0.) not in points(after["mesh"])
    assert _compact_json(before) == original


def test_shared_vertices_and_hole_rims_keep_coordinates_and_face_ownership():
    doc = Document()
    mesh = doc.scene.mesh
    rim = [V(1, 1, 0), V(1, 2, 0), V(2, 2, 0), V(2, 1, 0)]
    outer = mesh.add_face([V(), V(3, 0, 0), V(3, 3, 0), V(0, 3, 0)], [rim])
    inner = mesh.add_face(rim[::-1])
    data = doc.snapshot("test")["mesh"]
    assert len(data["face_outlines"][0]["loops"]) == 2
    assert {row["object"] for row in data["triangles"]} == {
        doc.face_ids[outer], doc.face_ids[inner]}
    assert all(row["object"] == doc.face_ids[outer] for row in data["edges"])
    assert set(points(data)) == {v.position.toTuple() for v in mesh.vertices}
    assert len({id(p) for p in points(data)}) == 8
