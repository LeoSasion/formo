# SPDX-License-Identifier: GPL-3.0-or-later
"""Scalar probes of an editable mesh preserve registration and visit order."""
from itertools import product

import pytest
from PySide6.QtGui import QVector3D

from core.mesh import Mesh, Vertex


def test_first_neighbour_wins_even_if_another_is_closer():
    mesh = Mesh()
    q = QVector3D()
    keys = [k for k in product((-1, 0, 1), repeat=3) if k != (0, 0, 0)]
    for i, cell in enumerate(reversed(keys)):
        mesh._registry[cell] = Vertex(QVector3D((i + 1) * 1e-6, 0, 0))
    for cell in keys:
        assert mesh.vertex_at(q) is mesh._registry[cell]
        del mesh._registry[cell]
    assert mesh.vertex_at(q) is None


@pytest.mark.parametrize("x, direction", [(2**63 - 1, 1), (-2**63, -1),
                                           (10**70, 1), (-10**70, -1)])
def test_no_overflow_or_wrapping_in_the_editable_grid(x, direction):
    mesh = Mesh()
    q = QVector3D()
    other = Vertex(q)
    mesh._registry[-x - 1, 0, 0] = other
    assert mesh._probe_neighbours((x, 0, 0), q) is None
    mesh._registry[x + direction, 0, 0] = other
    assert mesh._probe_neighbours((x, 0, 0), q) is other


def test_custom_map_exceptions_and_short_circuit():
    order = []
    origin = QVector3D()

    class Grid(dict):
        def get(self, key):
            order.append(key)
            if key == (-1, 0, -1):
                raise ValueError("registration changed")
            return super().get(key)

    m = Mesh()
    m._registry = Grid()
    with pytest.raises(ValueError, match="registration changed"):
        m.vertex_at(origin)
    assert order == [(0, 0, 0), (-1, -1, -1), (-1, -1, 0), (-1, -1, 1), (-1, 0, -1)]
    m._registry[-1, -1, 1] = v = Vertex(origin)
    assert m.vertex_at(origin) is v
