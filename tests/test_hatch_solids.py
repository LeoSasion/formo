# SPDX-License-Identifier: GPL-3.0-or-later
"""DXF SOLID strips cover the same region with the same winding and start."""
import math

import pytest

from core.hatches import fill_quads


def test_order_of_edges_with_the_same_midpoint_is_the_ring_order():
    # An earlier lower end does not make that edge first for a tie.
    # Both diagonals cross x=1 at y=1.
    from core._native import native
    rings = [[(0., 0.), (2., 2.), (0., 2.), (3., -1.)]]
    assert native.fill_quads(rings, [0., 2.]) == [
        ((0., 0.), (2., 0.), (2., 2.), (0., 2.))]


def test_active_set_keeps_collinear_and_touching_heights():
    outer = [(0, -0.), (6, 0.), (6, 3.), (0, 3.)]
    hole = [(1, 1), (1, 2), (4, 2), (4, 1)]
    flat = [(1, .5), (2, .5), (1, .5)]
    strips = fill_quads([outer, hole, flat, [(0, 1)]])
    assert strips == [
        ((0, 0), (6, 0), (0, .5), (6, .5)),
        ((0, .5), (6, .5), (0, 1), (6, 1)),
        ((0, 1), (1, 1), (0, 2), (1, 2)),
        ((4, 1), (6, 1), (4, 2), (6, 2)),
        ((0, 2), (6, 2), (0, 3), (6, 3)),
    ]
    assert math.copysign(1., strips[0][0][1]) == -1.
    assert all(type(value) is float for q in strips for point in q for value in point)


def test_extreme_finite_edges_keep_the_float_key_sort():
    # The midpoint of the fourth live edge overflows to a NaN. Compare
    # against the interpreter's float-key sort, which can vary by version.
    rings = [[(1., 0.), (1., 2.), (0., 2.), (0., 0.)],
             [(0., 1e308), (0., -1e308), (2., 1e308)]]
    strips = fill_quads(rings)
    row = [p[0] for quad in strips if quad[0][1] == 0. for p in quad[:2]]
    expected = sorted([1., 0., 0., math.nan], key=lambda x: x)
    assert len(row) == len(expected)
    assert all(a == b or (math.isnan(a) and math.isnan(b))
               for a, b in zip(row, expected))


def test_normalize_before_interpolation_and_propagate_conversion_errors():
    ring = [(0, 0), (100000001, 100000002), (100000006, 100000001), (100000006, 0)]
    numeric = [[tuple(map(float, point)) for point in ring]]
    assert fill_quads([ring]) == fill_quads(numeric)
    assert fill_quads([[('a',), (2, 3)]]) == []  # too short to convert
    with pytest.raises(ValueError):
        fill_quads([[("bad", 1), (0, 1), (1, 1)]])
    with pytest.raises(TypeError):
        fill_quads([[(1, 0), (2, 3), None]])


def test_changed_ring_and_reused_iterable():
    ring = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)]

    def source():
        yield ring
        ring[:] = [(x + 3., y) for x, y in ring]
        yield ring
        ring.clear()

    assert fill_quads(source()) == [
        ((0., 0.), (1., 0.), (0., 1.), (1., 1.)),
        ((3., 0.), (4., 0.), (3., 1.), (4., 1.)),
    ]
