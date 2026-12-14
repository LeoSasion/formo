# SPDX-License-Identifier: GPL-3.0-or-later
"""The patch uses the exact row order and winding of the three strips."""
import pytest
from PySide6.QtGui import QVector3D as V

from core._native import native, qt_hypot
from core.fillet import _oriented


@pytest.mark.parametrize("n", [0, 1, 2, 3, 7, 32])
@pytest.mark.parametrize("sign", [-1., 1.])
def test_triangular_patch(n, sign):
    center = V(2, 4, 0)
    grid = {(i, j): V(i, j, 5 + (i % 3)) for i in range(n + 1) for j in range(n - i + 1)}
    index = {id(p): k for k, p in enumerate(grid.values())}
    want, edges = [], []

    def face(*keys):
        oriented = _oriented([grid[k] for k in keys], center, sign)
        want.append(tuple(index[id(p)] for p in oriented))

    for (i, j), p in grid.items():
        if i + j < n:
            face((i, j), (i + 1, j), (i, j + 1))
        if i + j + 1 < n:
            face((i + 1, j), (i + 1, j + 1), (i, j + 1))
        for di, dj in ((1, 0), (0, 1), (-1, 1)):
            q = grid.get((i + di, j + dj))
            if q is not None:
                edges.append((index[id(p)], index[id(q)]))
    for mode in (None, qt_hypot()):
        tri, soft = native.bevel_patch(n, [p.toTuple() for p in grid.values()],
                                       center.toTuple(), sign, mode, qt_vector=V)
        assert list(map(tuple, tri)) == want
        assert list(map(tuple, soft)) == edges


def test_invalid_dimensions_do_not_allocate_from_the_declared_side():
    for n in (-1, 0, 3, 2 ** 40, 2 ** 101):
        with pytest.raises(ValueError, match="expected triangular grid"):
            native.bevel_patch(n, [], [0, 0, 0], 1.0, None, qt_vector=V)

def test_only_uncertain_winding_needs_a_qt_product():
    products = []

    class Vector:
        def __new__(cls, *args):
            return V(*args)

        @staticmethod
        def dotProduct(a, b):
            products.append((a, b))
            return V.dotProduct(a, b)

    positions = [(0, 0, 2), (1, 0, 2), (0, 1, 2)]
    for z, sign, expected in [(0., 1., 0), (4., -1., 0), (2., 1., 1),
                               (4., 1.e-310, 1), (0., 0., 1)]:
        products.clear()
        args = (1, positions, (0., 0., z), sign, None)
        assert native.bevel_patch(*args, qt_vector=Vector) == native.bevel_patch(
            *args, qt_vector=V)
        assert len(products) == expected
