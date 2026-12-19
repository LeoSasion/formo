# SPDX-License-Identifier: GPL-3.0-or-later
"""Extension-provided normals, vertices and cutoffs stay live even late in a scan."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native, mesh, topology


@pytest.mark.parametrize("name", ["normal", "_newell", "vertices", "coplanar"])
def test_plane_predicate_reads_a_changed_class_method_on_the_last_face(monkeypatch, name):
    _native.qt_hypot()
    m = mesh.Mesh()
    for i in range(144):
        x, y = i % 12, i // 12
        m.add_face([V(x, y, 0.), V(x+1, y, 0.), V(x+1, y+1, 0.), V(x, y+1, 0.)])
    assert topology._mesh_is_flat(m)
    last = m.faces[-1]
    calls = []
    if name == "coplanar":
        def test(a, b):
            calls.append(1)
            return len(calls) < 143

        monkeypatch.setattr(topology, "_faces_coplanar", test)
    else:
        original = getattr(mesh.Face, name)

        def test(self):
            if self is last:
                calls.append(1)
                return [V(0, 0, 1)] if name == "vertices" else V(1, 0, 0)
            return original.__get__(self) if name == "vertices" else original(self)

        monkeypatch.setattr(mesh.Face, name, property(test) if name == "vertices" else test)
    assert not topology._mesh_is_flat(m)
    assert len(calls) == (143 if name == "coplanar" else 1)
