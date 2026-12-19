# SPDX-License-Identifier: GPL-3.0-or-later
"""Refining a rim must retain vertex order, ties and the Qt narrow phase."""
import math

import numpy as np
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native
from core import topology


def _index(rows, questions):
    return _native.require().RimPoints(rows, questions)


@pytest.mark.parametrize("size", [63, 64, 129, 1024, 8200])
@pytest.mark.parametrize("questions", [4, 15, 16, 127])
def test_closed_boxes_preserve_all_matching_rows_in_input_order(size, questions):
    rng = np.random.default_rng(12973 + size)
    xyz = rng.integers(-3, 4, (size, 3)).astype(float)
    xyz[:7] = [[1., 0., -0.], [-1., -0., 0.], [1., -0., 0.], [math.nan, 0., 0.],
               [0., math.inf, -1.], [-math.inf, 0., 0.], [np.nextafter(1., 2.), 0., 0.]]
    bounds = [([-1., 0., 0.], [1., 0., -0.]), ([1., 0., 0.], [1., 0., 0.]),
              ([-math.inf] * 3, [math.inf] * 3), ([-1.] * 3, [math.nan] * 3),
              ([0.] * 3, [-1.] * 3)]
    for a, b in rng.integers(-3, 4, (20, 2, 3)).astype(float):
        bounds.append((np.minimum(a, b), np.maximum(a, b)))
    for rows in (xyz, xyz[::-1, ::-1]):
        index = _index(rows, questions)
        for lo, hi in bounds:
            expected = np.flatnonzero(((rows >= lo) & (rows <= hi)).all(axis=1))
            assert index.inside(lo, hi) == expected.tolist()


def test_index_takes_a_snapshot_and_handles_empty_rows():
    a = np.empty((0, 3))
    assert _index(a, 10).inside((0., 0., 0.), (1., 1., 1.)) == []
    for n in (3, 101):
        a = np.zeros((n, 3))
        index = _index(a, 100)
        a[:] = 2.
        assert index.inside((0., 0., 0.), (1., 1., 1.)) == list(range(n))
        with pytest.raises((TypeError, ValueError)):
            index.inside((0., 0.), (1., 1., 1.))
    raw = np.empty(1 + 6 * 8, dtype=np.uint8)
    with pytest.raises(ValueError):
        _index(raw[1:].view(np.float64).reshape(2, 3), 8)
    for cols in (0, 2, 4):
        with pytest.raises(ValueError):
            _index(np.zeros((5, cols)), 4)


def test_t_junction_ties_copy_only_the_inserted_positions():
    a, b, c = V(0., 0., 0.), V(4., 0., 0.), V(0., 4., 0.)
    left = V(1., 0., 0.)
    right = V(3., 0., 0.)
    up, down = V(2., 7.e-5, 0.), V(2., -7.e-5, 0.)
    on_last = V(0., 2., 0.)
    rejected = [V(2., 1.1e-4, 0.), V(2., 0., 1.1e-4), V(0., 3.e-5, 0.)]
    for p, q in [(up, down), (down, up)]:
        points = [p, right, a, on_last, q, left, p, c, b, *rejected]
        loop = [a, b, c]
        result = topology.refine_loop_with_points(loop, iter(points))
        assert result == [a, left, p, q, p, right, b, c, on_last]
        assert all(result[i] is v for i, v in zip((0, 6, 7), loop))
        assert all(result[i] is not v for i in (1, 2, 3, 4, 5, 8) for v in points)
        result[2].setX(9.)
        assert p.x() == result[4].x() == 2.


def test_empty_and_short_edges_consume_points_once():
    seen = []

    def points():
        seen.append(True)
        yield V(1., 0., 0.)

    a, b = V(0., 0., 0.), V(1.e-6, 0., 0.)
    assert topology.refine_loop_with_points([], points()) == []
    assert topology.refine_loop_with_points([a, a, b], points()) == [a, a, b]
    assert seen == [True, True]


def test_face_refinement_queries_coordinates_before_any_split():
    class Probe:
        def __init__(self):
            self.count = 0

        def x(self):
            self.count += 1
            return 100.

        y = z = x

    p = Probe()
    ring = [V(0., 0., 0.), V(2., 0., 0.), V(2., 2., 0.)]
    assert topology.refine_loop_with_points(ring, [p]) == ring
    assert p.count == 3


@pytest.mark.parametrize("hook", ["_key", "same_position"])
def test_replacement_weld_functions_still_see_the_endpoints(monkeypatch, hook):
    original = getattr(topology, hook)
    calls = []

    def replacement(*args):
        calls.append(args)
        return original(*args)

    monkeypatch.setattr(topology, hook, replacement)
    loop = [V(), V(1., 0., 0.), V(0., 1., 0.)]
    assert topology.refine_loop_with_points(loop, loop) == loop
    assert all(any(args[0] is p for args in calls) for p in loop)


def test_endpoint_subclasses_keep_their_dynamic_weld_reads():
    class MutableReader(V):
        def x(self):
            self.reads += 1
            return super().x()

    a = MutableReader(0., 0., 0.)
    a.reads = 0
    loop = [a, V(1., 0., 0.), V(2., 1., 0.)]
    assert topology.refine_loop_with_points(loop, [a]) == loop
    # One snapshot, the two incident bounds (3 reads each), and endpoint
    # comparisons (two with itself, then one with the other endpoint).
    assert a.reads == 12


@pytest.mark.parametrize("owner", ["instance", "class", "module"])
def test_overridden_endpoint_readers_keep_the_weld_checks(monkeypatch, owner):
    original = V.x
    touched = []

    def read(p):
        touched.append(p)
        return original(p)

    class Reader(V):
        x = read

    cls = V
    if owner == "module":
        cls = Reader
        monkeypatch.setattr(topology, "QVector3D", cls)
    a = cls()
    loop = [a, cls(1., 0., 0.), cls(2., 1., 0.)]
    if owner == "instance":
        monkeypatch.setattr(a, "x", lambda: read(a))
    if owner == "class":
        monkeypatch.setattr(V, "x", read)
    assert topology.refine_loop_with_points(loop, [a]) == loop
    assert sum(p is a for p in touched) == 12


@pytest.mark.parametrize("upper", [False, True])
def test_padded_bounds_keep_numpy_errors_and_precision(upper):
    for xyz, pad in [((1., -1., -0.), -0.), ((1.e90, -0., 1.), 1.e85),
                     ((0., 1., 2.), np.float32(1.e-5)),
                     ((np.float32(1.), np.float32(2.), np.float32(3.)), 1.e-5),
                     ((float("nan"), 0., 1.), .001)]:
        expected = np.array(xyz) + pad if upper else np.array(xyz) - pad
        got = np.array(topology._rim_bound(*xyz, pad, upper))
        assert expected.dtype == got.dtype and got.tobytes() == expected.tobytes()
    with np.errstate(invalid="raise", over="raise"):
        with pytest.raises(FloatingPointError):
            topology._rim_bound(-math.inf if upper else math.inf, 0., 0., math.inf, upper)
        with pytest.raises(FloatingPointError):
            topology._rim_bound(1.e308 if upper else -1.e308, 0., 0., 1.e308, upper)
