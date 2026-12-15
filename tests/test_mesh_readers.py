# SPDX-License-Identifier: GPL-3.0-or-later
"""Class descriptors installed by plugins must not be probed by a batching check."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import mesh


@pytest.mark.parametrize("cls,attr", [
    (mesh.Face, "loop"), (mesh.Face, "hole_loops"), (mesh.Vertex, "position"),
])
def test_class_descriptor_keeps_mesh_on_ordered_read_path(monkeypatch, cls, attr):
    m = mesh.Mesh()
    face = m.add_face([V(), V(2, 0, 0), V(2, 1, 0), V(0, 1, 0)])
    reads = []
    slot = getattr(cls, attr)

    def read(self):
        reads.append(self)
        return slot.__get__(self, cls)

    with monkeypatch.context() as patch:
        patch.setattr(cls, attr, property(read))
        assert not mesh.plain_mesh_rows(m)
        assert not mesh.plain_mesh_rows(m, placement=True)
        assert not reads
        assert len(face.vertices) == 4


@pytest.mark.parametrize("cls", [mesh.Face, mesh.Vertex])
def test_class_attribute_interceptor_keeps_the_ordered_path(monkeypatch, cls):
    m = mesh.Mesh()
    m.add_face([V(), V(2, 0, 0), V(0, 1, 0)])
    seen = []

    def read(self, name):
        seen.append(name)
        return object.__getattribute__(self, name)

    monkeypatch.setattr(cls, "__getattribute__", read)
    assert not mesh.plain_mesh_rows(m)
    assert not seen
