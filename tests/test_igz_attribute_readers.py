# SPDX-License-Identifier: GPL-3.0-or-later
"""Inspect storage eligibility without invoking a face's class descriptors."""
import pytest
from PySide6.QtGui import QVector3D as V

from core.mesh import Face, Mesh, Vertex
from formats import igz


def _block():
    points = [Vertex(V(x, y, 0.)) for x, y in ((0., 0.), (1., 0.), (0., 1.))]
    mesh = Mesh()
    mesh.faces = [Face(points[:]) for _ in range(270)]
    for face in mesh.faces:
        face.attrs = {"ifc": {"id": 1, "name": "墙", "class": "IfcWall"}}
    return mesh


@pytest.mark.parametrize("field", ["attrs", "loop", "hole_loops"])
def test_batched_save_never_invokes_a_class_descriptor(monkeypatch, field):
    mesh = _block()
    expected = {}
    meta = igz._pack_geometry(mesh, expected)
    slot = vars(Face)[field]
    seen = []

    class Delegate:
        def __get__(self, face, owner):
            if face is None:
                raise RuntimeError("only instance reads are supported")
            seen.append(face)
            return slot.__get__(face, owner)

    with monkeypatch.context() as patch:
        patch.setattr(Face, field, Delegate())
        written = {}
        assert igz._pack_geometry(mesh, written) == meta
        assert written == expected
    assert len(seen) == len(mesh.faces) * (2 if field == "attrs" else 1)


def test_key_hook_can_change_the_next_tag(monkeypatch):
    mesh = _block()
    encode = igz._attrs_key
    calls = []

    def tag_key(value):
        calls.append(value["ifc"]["id"])
        if len(calls) == 1:
            mesh.faces[1].attrs["ifc"]["id"] = 4
        return encode(value)

    monkeypatch.setattr(igz, "_attrs_key", tag_key)
    data = igz._pack_geometry(mesh, {})
    assert [x["ifc"]["id"] for x in data["face_attrs"]] == [1, 4]
    assert calls == [1, 4] + [1] * (len(mesh.faces) - 2)
