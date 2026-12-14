# SPDX-License-Identifier: GPL-3.0-or-later
"""Paper-space placement for the Workbench sheet_place command."""
import math
from types import SimpleNamespace

import pytest

from core.outliner import free_slot


def page(*xywh, size=(20., 20.), **opts):
    return SimpleNamespace(
        page_size_mm=lambda: size,
        frames=[SimpleNamespace(x_mm=x, y_mm=y, w_mm=w, h_mm=h)
                for x, y, w, h in xywh],
        **opts,
    )


def test_placement_and_fallback_are_distinct():
    s = page((10, 10, 10, 10), (90, 71, 1, 1), margin_mm=0.)
    assert free_slot(s, 10., 10.) == (110., 91.)
    assert free_slot(s, 10., 10., fallback=False) is None
    assert repr(free_slot(s, 10., 10., 10)) == "(110, 91)"
    assert free_slot(page(margin_mm=None), 99., 99.) == (10., 10.)
    assert free_slot(page(margin_mm=""), 99., 99., fallback=False) is None
    assert free_slot(page(size=(60., 80.)), 12., 19.) == (20., 20.)
    assert free_slot(page(size=(60., 80.), margin_mm="2"), 12., 19.) == (12., 12.)
    with pytest.raises(ValueError, match="could not convert"):
        free_slot(page(margin_mm="bad"), 90., 90.)


def test_extent_equality_and_numeric_width_are_exact():
    # Integer addition is exact before conversion to paper millimetres.
    s = page((-9007199254740993, 10, 9007199254740998, 10), margin_mm=0.)
    assert free_slot(s, 10., 10., fallback=False) == (10., 10.)
    for width in (5., math.nextafter(5., math.inf)):
        for row in ((0., 10., width, 10.), (10., 0., 10., width)):
            spot = free_slot(page(row, margin_mm=0), 10., 10., fallback=False)
            assert spot == ((10., 10.) if width == 5. else None)
    for size in ((math.nextafter(20., 0.), 20.), (20., math.nextafter(20., 0.))):
        assert free_slot(page(size=size, margin_mm=0), 10., 10., fallback=False) is None


@pytest.mark.parametrize("gap", [0., -1., 2.5, 5., 10., 101.25, 340.])
def test_first_empty_cell_is_not_limited_by_recording_grid(gap):
    s = page(size=(2000., 1800.), margin_mm=201.)
    assert free_slot(s, 75., 12., gap, fallback=False) == (201. + gap, 201. + gap)


def test_incremental_grid_order_and_repeated_occupied_rectangles():
    frames = [(7.3, 0., 24.2, 10.)] * 120
    s = page(*frames, size=(80., 80.), margin_mm=0.)
    x = 7.3
    while x - 7.3 / 2 < 7.3 + 24.2:
        x += 7.3
    assert free_slot(s, 10., 10., 7.3, fallback=False) == (x, 7.3)
    s.frames[-1].w_mm = 80.
    assert free_slot(s, 10., 10., 7.3, fallback=False) == (7.3, 14.6)
    s.frames.reverse()
    assert free_slot(s, 10., 10., 7.3, fallback=False) == (7.3, 14.6)
