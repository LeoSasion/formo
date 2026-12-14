# SPDX-License-Identifier: GPL-3.0-or-later
"""The COLLADA polylist decision uses the original Qt corner turns."""

import math

import pytest
from PySide6.QtGui import QVector3D as V

from core._native import native, qt_hypot


@pytest.mark.parametrize("calibrate", [False, True])
def test_turns_follow_single_precision_and_strict_threshold(calibrate):
    rows = [
        ([], (0., 0., 1.)),
        ([(0., 0., 0.)], (0., 0., 1.)),
        ([(0, 0, 0), (1, 1, 0), (0, 1, 1)], (16777216, -1, -16777216)),
        ([(0, 0, 0), (2, 0, 0), (1, 1, 0), (2, 2, 0), (0, 2, 0)], (0, 0, 1)),
        ([(0, 0, 0), (1, 0, 0), (1, 1, 1), (0, 1, 0)], (0, 0, 1)),
        ([(0, 0, 0), (1, 0, 0), (0, 1, 0)], (0., 0., math.nan)),
    ]
    for h in [1.999e-9, 2.0000000544584395e-9, 2.000000054458439e-9, 2.001e-9]:
        rows.append(([(0, 0, 0), (1, 0, 0), (0, h, 0)], (0, 0, 1)))
    rings, normals, expected = [], [], []
    for ring, normal in rows:
        pts = [V(*p) for p in ring]
        n = V(*normal)
        want = True
        for i, b in enumerate(pts):
            u = b - pts[i - 1]
            v = pts[(i + 1) % len(pts)] - b
            if V.dotProduct(V.crossProduct(u, v), n) < 2e-9:
                want = False
                break
        expected.append(want)
        rings.append([v.toTuple() for v in pts])
        normals.append(n.toTuple())
    mode = qt_hypot() if calibrate else None
    assert native.strict_polygons(rings, normals, mode, qt_vector=V) == (expected, None)
    with pytest.raises(ValueError, match="one normal"):
        native.strict_polygons(rings, normals[1:], mode, qt_vector=V)
    with pytest.raises(ValueError, match="Qt vector"):
        native.strict_polygons(rings, normals, None)


def test_mesh_polygons_share_newell_normals_with_qt_for_export():
    from core.mesh import Face, Vertex
    rings = [
        [(0., 0., 0.), (1., 0., 0.), (1., 0., .0000001)],
        [(0., 0., 0.), (1., 0., 0.), (1., 0., .0000000001)],
        [(0., 0., 0.), (1., 2., 3.), (2., 4., 6.)],
        [(0., 2., 1.), (2., 0., -1.), (3., 0., 1.), (0., 1., 3.)],
    ]
    normals = [Face([Vertex(V(*p)) for p in ring]).normal().toTuple() for ring in rings]
    with pytest.raises(ValueError, match="one normal"):
        native.strict_polygons(rings, None, None, qt_vector=V)
    mode = qt_hypot()
    if mode is not None:
        want, supplied = native.strict_polygons(rings, normals, mode)
        assert supplied is None
        actual, derived = native.strict_polygons(rings, None, mode)
        assert actual == want and list(map(tuple, derived)) == normals


def test_dae_index_text_keeps_order_multiplicity_and_whitespace():
    assert native.dae_indices([]) == ""
    indices = [0, 4192, 0, 1, 999, 1 << 32, 1 << 54, (1 << 63) - 1]
    assert native.dae_indices(indices) == " ".join(map(str, indices))
