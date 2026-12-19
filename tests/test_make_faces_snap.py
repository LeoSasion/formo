# SPDX-License-Identifier: GPL-3.0-or-later
"""Snap projected plan corners to their original vertices before edge splitting."""
from __future__ import annotations

import math
from types import SimpleNamespace

import pytest
from PySide6.QtGui import QVector3D as V

from core import _native, make_faces


@pytest.mark.parametrize("arithmetic", [None, "msvc", "libstdc++", "libc++"])
def test_closest_corner_ties_keep_the_last_visited_vertex(arithmetic):
    update = _native.require().plane_corner_updates
    origin = (0., 0., 0.)

    def winner(vertices, p=origin):
        return update(vertices, [p], .001, arithmetic, qt_vector=V)

    # Visit x, then y, then z. Signed zeros share cells.
    a, b = (-0., .0004, -.0004), (0., -.0004, .0004)
    assert winner([a, b]) == [(0, 0)]
    assert winner([b, a]) == [(0, 1)]
    assert winner([(.0002, 0., 0.), (0., .0002, 0.)]) == [(0, 1)]
    # Grid division uses the double tolerance. Rounding it to f32 first
    # would place both candidates in cell 124 and reverse this tie.
    assert winner([(.125, 2**-12, 0.), (.125 - 2**-12, 0., 0.)],
                  (.125, 0., 0.)) == [(0, 0)]
    assert winner([(1e25, .0003, 0.)], (1e25, 0., 0.)) == [(0, 0)]
    assert winner([(1e25, 0., 0.)], (2e25, 0., 0.)) == []
    assert winner([origin]) == []
    assert winner([(-0., 0., 0.)]) == [(0, 0)]
    assert winner([(.001, 0., 0.)]) == []  # that f32 is just above .001


def test_changed_rows_span_outer_and_hole_without_mutable_aliases():
    first, second = V(-0., 0., 0.), V(2., 3., 4.)
    v0, v1 = SimpleNamespace(position=first), SimpleNamespace(position=second)
    edges = [SimpleNamespace(v0=v0, v1=v1)]
    untouched = V(44., 1., 2.)
    outer = [V(), untouched, V(2., 3., 3.9995)]
    hole = [V(-.0004, 0., 0.), V(2., 3., 4.), V(2., 3., 4.0003)]
    far = [V(6., 0., 0.), V(7., 0., 0.), V(8., 0., 0.)]
    another = [V(0., .0001, 0.), V(9., 1., 3.), V(2., 3.0002, 4.)]
    make_faces._snap_to_vertices([(outer, [hole]), (far, []), (another, [])], edges)
    assert math.copysign(1., outer[0].x()) < 0
    assert outer[1] is untouched
    assert outer[0] == hole[0] == another[0] == first
    assert outer[2] == hole[1] == hole[2] == another[2] == second
    points = [*outer, *hole, *another, first, second]
    assert len(set(map(id, points))) == len(points)
    hole[2].setX(-3.)
    assert outer[2].x() == another[2].x() == second.x() == 2.


def test_plane_grid_reports_nonfinite_positions_in_input_order():
    update = _native.require().plane_corner_updates
    q = (math.nan, math.inf, 0.)
    with pytest.raises(ValueError, match="NaN"):
        update([(0., 0., 0.), q], [q[::-1]], .001, None, qt_vector=V)
    with pytest.raises(OverflowError, match="infinity"):
        update([q[::-1]], [q], .001, None, qt_vector=V)
    with pytest.raises(ValueError, match="positive finite"):
        update([], [], 0., None, qt_vector=V)
