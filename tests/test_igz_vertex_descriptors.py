# SPDX-License-Identifier: GPL-3.0-or-later
"""Only instance reads are part of an IGZ coordinate capture."""
import pytest
from PySide6.QtGui import QVector3D as V

from core.mesh import Face, Mesh, Vertex
from formats import igz


@pytest.mark.parametrize("owner,field", [(V, "toTuple"), (Face, "__eq__"), (Face, "__hash__")])
def test_save_has_no_class_level_point_or_face_read(owner, field):
    xyz = [Vertex(V(x, y, 0)) for x, y in [(0, 0), (1, 0), (1, 1)]]
    mesh = Mesh()
    mesh.faces = [Face(xyz[:]) for _ in range(350)]
    expected = {}
    before = igz._pack_geometry(mesh, expected)
    original = getattr(owner, field)
    direct = field in vars(owner)
    seen = []

    class Delegate:
        def __get__(self, obj, kind):
            if obj is None:
                raise AssertionError("access requires an instance")
            seen.append(obj)
            return original.__get__(obj, kind)

    try:
        setattr(owner, field, Delegate())
        members = {}
        actual = igz._pack_geometry(mesh, members)
    finally:
        if direct:
            setattr(owner, field, original)
        else:
            delattr(owner, field)
    assert actual == before and members == expected
    assert seen == ([v.position for v in xyz] if owner is V else [])
