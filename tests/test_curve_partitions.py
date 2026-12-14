# SPDX-License-Identifier: GPL-3.0-or-later
"""Closed contours, split runs and shared junctions preserve curve identity."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import mesh as topology
from core._native import native


def test_partition_labels_open_first_and_repeated_edge_references():
    ring = [10, 1, 2, 11, 2, 3, 12, 3, 1]
    assert native.curve_partitions(ring, []) is None
    assert native.curve_partitions([*ring, 13, 4, 5, *ring[:3]], []) == [1, 1, 1, 0, 1]
    assert native.curve_partitions(ring, [2, 3]) == [0, 1, 0]
    with pytest.raises(ValueError, match="inconsistent"):
        native.curve_partitions([1, 0, 1, 1, 1, 0], [])
    with pytest.raises(ValueError, match="triples"):
        native.curve_partitions([1, 0], [])


def test_two_curve_ids_through_one_vertex_have_independent_planes(monkeypatch):
    m = topology.Mesh()
    monkeypatch.setattr(topology, "_CURVE_COUNTER", 501)
    arms = []
    for point, cid in [(V(1, 0, 0), 10**40), (V(0, 1, 0), 10**40),
                       (V(0, 0, 1), 0), (V(1, 1, 1), 0)]:
        e = m.add_edge(V(), point)
        e.curve = cid
        arms.append(e)
    m.resplit_curves()
    assert [e.curve for e in arms] == [10**40, 10**40, 0, 0]
    m.add_edge(V(), V(-1, 0, 0))
    m.resplit_curves()
    assert [e.curve for e in arms] == [10**40, 501, 0, 0]
    assert topology._CURVE_COUNTER == 502
    m.resplit_curves()
    assert topology._CURVE_COUNTER == 502


@pytest.mark.parametrize("calibrated", [True, False])
def test_in_place_normalization_preserves_the_small_plane_vector(calibrated):
    from core._native import qt_hypot

    mode = qt_hypot() if calibrated else None
    p, a, b = (0., 0., 0.), (1., 0., 0.), (0., 1., 0.)
    z = (0., 0., 1.)
    rows = [(p, a, b, z), (p, a, b, a), (p, a, (0., 1e-6, 0.), z),
            (p, a, a, z), (p, a, b, p)]
    coords = [x for group in rows for site in group for x in site]
    assert native.curve_junction_cuts(coords, mode, qt_vector=V) == [1, 2, 3, 4]
    with pytest.raises(ValueError, match="four xyz"):
        native.curve_junction_cuts(coords[:-1], mode, qt_vector=V)
