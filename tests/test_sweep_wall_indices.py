# SPDX-License-Identifier: GPL-3.0-or-later
"""Collapsed walls, repeated stations, holes and actual Workbench previews."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native, sweep


@pytest.mark.parametrize("closed", [False, True])
@pytest.mark.parametrize("probe", [False, True])
def test_sweep_walls_match_the_order_of_station_corners(closed, probe, monkeypatch):
    formula = _native.qt_hypot() if probe else None
    monkeypatch.setattr(_native, "qt_hypot", lambda **kw: formula)
    rings = [[[V(0, 0, 0), V(0, 0, 0), V(1, 0, h), V(1, 1, h)],
              [V(.2, .3, h), V(.4, .3, h), V(.3, .5, h)]]
             for h in (0., .5e-9, 2e-9, .1, .1)]
    expected = []
    for start, end in zip(rings, rings[1:] + (rings[:1] if closed else [])):
        for a, b in zip(start, end):
            for i in range(len(a)):
                j = (i + 1) % len(a)
                poly = sweep._wall([a[i], a[j], b[j], b[i]])
                if poly is not None:
                    expected.append(poly)
    got = list(sweep._sweep_walls(rings, closed))
    assert [[id(p) for p in loop] for loop in got] == [[id(p) for p in l] for l in expected]


def test_station_width_and_zero_point_checks():
    native = _native.native
    assert native.sweep_wall_indices([], [], True) == []
    with pytest.raises(ValueError, match="complete sweep"):
        native.sweep_wall_indices([(0., 0., 0.)], [3], False)


@pytest.mark.parametrize("calibrated", [False, True])
def test_projection_keeps_previous_station_and_stops_on_parallel(calibrated):
    formula = _native.qt_hypot() if calibrated else None
    dot = None if formula else sweep._qt_dot
    p = [(2., 1., 0.), (3., 1., 0.)]
    step = ((1., 0., 0.), (2., 2., 2.), (1., 1., 0.))
    other = ((0., 1., 0.), (0., 5., 0.), (0., 1., 0.))
    parallel = ((0., 1., 0.), (0., 5., 0.), (1., 0., 0.))
    assert _native.native.sweep_project(p, [step, other], formula, dot) == [
        [(3., 1., 0.), (3., 1., 0.)], [(3., 5., 0.), (3., 5., 0.)]]
    assert _native.native.sweep_project(p, [step, parallel], formula, dot) is None


def test_preview_reuses_tuples_and_checks_close_corners_with_qt():
    points = [(k, 0., z) for z in (0., 1e-9, 2.) for k in (0., 1., 2.)]
    calls = []

    def length(i, j):
        calls.append((i, j))
        return (V(*points[i]) - V(*points[j])).length()

    walls = _native.native.sweep_preview_walls(points, [3], False, None, length)
    assert calls and all(i % 3 == j % 3 for i, j in calls)
    assert walls and all(any(p is pt for pt in points) for row in walls for p in row)

@pytest.mark.parametrize("calibrated", [False, True])
def test_projection_returns_ordered_loops_with_one_cap_per_hole(calibrated):
    formula = _native.qt_hypot() if calibrated else None
    dot = None if formula else sweep._qt_dot
    pts = [(0., 0., 0.), (2., 0., 0.), (0., 2., 0.),
           (.1, .1, 0.), (.1, .2, 0.), (.2, .1, 0.)]
    axis = (0., 0., 1.)
    steps = [(axis, (0., 0., h), axis) for h in (0., 1e-9, 1.)]
    preview = _native.native.sweep_project_preview
    for closed in (False, True):
        rows = _native.native.sweep_project(pts, steps, formula, dot)
        rings = [[row[:3], row[3:]] for row in rows]
        expected = list(sweep._sweep_walls(rings, closed, coordinates=True))
        if not closed:
            expected.extend(rings[-1])
        assert preview(pts, steps, [3, 3], closed, formula, dot, sweep._qt_length) == expected
        assert not preview(pts, [], [3, 3], closed, formula, dot)
        with pytest.raises(ValueError, match="sweep loops"):
            preview(pts, steps, [3], closed, formula, dot)

def test_stitch_scope_keeps_the_original_rounded_box_including_inner_loops():
    import numpy as np
    from core.topology import _key

    assert not sweep._stitch_scope([])
    for size in (1, 2, 16, 512):
        numbers = np.random.default_rng(637).uniform(-3., 3., size=(size, 3))
        rings = [[[V(*p) for p in numbers], [V(-1.2345665, 1.e-8, -6.)]],
                 [[V(0., 1.2345675, 6.), V(1.2, 3., 0.)]]]
        expected = [_key(p) for station in rings for loop in station for p in loop]
        actual = list(sweep._stitch_scope(rings))
        for fn in (np.min, np.max):
            np.testing.assert_array_equal(fn(expected, axis=0), fn(actual, axis=0))
