# SPDX-License-Identifier: GPL-3.0-or-later
"""Paper hatch geometry, including dynamic coordinate types."""
from decimal import Decimal
import math

import numpy as np
import pytest

from core.hatches import clip_segments, hatch_lines


RING = [(0, 0), (8, 0), (8, 8), (0, 8)]


def test_hole_tangent_and_reversed_mark_order():
    hole = [(3, 2), (5, 2), (5, 6), (3, 6)]
    rings = [RING + RING[:1], hole[::-1]]
    marks = [(12, 4, -4, 4), (0, 0, 8, 8)]
    assert clip_segments(marks, rings) == [
        (8., 4., 5., 4.), (3., 4., 0., 4.), (0., 0., 3., 3.), (5., 5., 8., 8.)]
    assert clip_segments(marks, [RING, RING]) == []


def test_mark_boundary_and_coincident_ends():
    lines = [(0., 0., 8., 0.), (0., 8., 8., 8.), (1., 1., 1., 1.)]
    assert clip_segments(lines, [[], [(1, 2)], RING]) == [lines[0], lines[2]]
    assert clip_segments(lines, []) == []


def test_consume_a_reused_buffer_once():
    def marks():
        row = [0., 0., 8., 0.]
        for i in range(5):
            row[1] = row[3] = float(i)
            yield row
        row.clear()
    assert clip_segments(marks(), [RING]) == [(0., i, 8., i) for i in range(5)]


def test_numeric_protocol_and_order_of_failures():
    row = np.asarray([[-3.35, 1.6, 12.4, 4.1]], dtype=np.float32)
    item, = clip_segments(row, [RING])
    if np.lib.NumpyVersion(np.__version__) >= "2.0.0":
        assert all(type(value) is np.float32 for value in item)
    assert 0. <= item[0] + 1e-5 and abs(item[2] - 8.) < 1e-5
    with pytest.raises(ValueError, match="not enough values"):
        clip_segments([(1., 2., 3.)], [RING])
    with pytest.raises(TypeError):
        clip_segments([(Decimal(1), Decimal(1), Decimal(2), Decimal(2))], [RING])
    with pytest.raises(TypeError):
        clip_segments([(None, 0., 2., 3.)], [RING])


def test_small_distances_signed_zero_and_nonfinite_bounds():
    k = math.nextafter(0., 1.)
    got = clip_segments([(-0., k, 8., k)], [RING])
    assert got == [(0., k, 8., k)]
    assert math.copysign(1., got[0][0]) == 1.
    assert clip_segments([(0., 1., 7., 1.)], [[(math.nan, 0.), *RING]]) == []
    assert clip_segments([(0., 1., 7., 1.)], [[*RING, (math.nan, 0.)]]) == [(0., 1., 7., 1.)]


@pytest.mark.parametrize("key", ["diagonal", "brick", "concrete", "insulation"])
def test_clipped_sheet_ink_stays_in_the_frame(key):
    ring = [(0., 0.), (60., 0.), (60., 2.15), (0., 2.15)]
    out = hatch_lines(key, [ring], {"cut": "plan", "scale": 5., "scale_n": 10.})
    assert out
    for x0, y0, x1, y1 in out:
        assert 0 <= min(x0, x1) + 1e-6 and max(x0, x1) < 60 + 1e-6
        assert 0 <= min(y0, y1) + 1e-6 and max(y0, y1) < 2.15 + 1e-6


def test_coordinates_larger_than_binary64_integer_precision():
    x = 2 ** 53
    rings = [[(x, 0.), (x + 4, 0.), (x + 4, 1.), (x, 1.)]]
    # The difference of the endpoints is the integer 5, not 6.
    assert clip_segments([(x + 1, .25, x + 6, .75)], rings) == [
        (float(x), .25, float(x + 4), .65)]
    with pytest.raises(OverflowError):
        clip_segments([(10**500, 0, 3, 4)], [RING])
