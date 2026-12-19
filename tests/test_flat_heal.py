# SPDX-License-Identifier: GPL-3.0-or-later
"""Post-junction snapshots and equal-area pruning must respect actual geometry."""
import numpy as np
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native, topology
from core.mesh import Face, Mesh, Vertex


def tile(i, scale):
    x, y = i % 16, i // 16
    return [V(x, y, -0.), V(x+scale, y, 0.), V(x+scale, y+1, -0.), V(x, y+1, -0.)]


@pytest.mark.parametrize("qt", [False, True])
def test_planar_heal_reloads_the_live_edges_after_splits(monkeypatch, qt):
    if qt:
        monkeypatch.setattr(_native, "qt_hypot", lambda **kwargs: None)
    m = Mesh()
    for i in range(160):
        m.add_face(tile(i, 1.))
    before = topology._heal_geometry(m.faces)
    m.faces[-1].loop.insert(1, Vertex(V(15.5, 9.25, -0.)))
    live = topology._heal_geometry(m.faces)
    packed = topology._heal_geometry(m.faces, keep_loops=False)
    assert before[1][-1] != live[1][-1]
    for left, right in zip(live[:4], packed[:4]):
        assert left.shape == right.shape and left.tobytes() == right.tobytes()
    assert len(live[4][-1]) == 5


def test_planar_heal_keeps_the_access_order_of_live_positions():
    seen = []

    class Point(V):
        def toTuple(self):
            seen.append(self.x())
            return super().toTuple()

    faces = [Face([Vertex(p) for p in tile(i, 1.)]) for i in range(144)]
    p = Point(12., -5., 0.)
    faces[2].loop[0].position = p
    faces[-1].loop[0].position = p
    topology._heal_geometry(faces, keep_loops=False)
    assert seen == [12., 12.]


def test_equality_is_exact_and_preserves_the_next_larger_partner():
    normals = np.tile([0., 0., 1.], (144, 1))
    areas = np.ones(144, dtype=float)
    lo, hi = np.zeros_like(normals), np.ones_like(normals)
    assert not topology._heal_partners(normals, areas, lo, hi)
    areas[-1] = np.nextafter(1., 2.)
    found = topology._heal_partners(normals, areas, lo, hi)
    assert list(found) == [143]
    assert list(found[143]) == list(range(143))


def test_equal_tiles_still_apply_a_custom_coverage_threshold():
    m = Mesh()
    for i in range(144):
        m.add_face(tile(i, 1.))
    faces = m.faces.copy()
    assert topology.heal_overlapping_faces(m, coverage=-1.) == faces
    assert not m.faces
