# SPDX-License-Identifier: GPL-3.0-or-later
"""Section cuts retain edge direction, depth and the first minimum-area parent."""
import numpy as np
import pytest

from core._native import require


def _inside(points, poly):
    """Even-odd point-in-polygon for many points: (K,) bools."""
    import numpy as np
    x = points[:, 0][:, None]
    y = points[:, 1][:, None]
    x1, y1 = poly[:, 0][None, :], poly[:, 1][None, :]
    x2 = np.roll(poly[:, 0], -1)[None, :]
    y2 = np.roll(poly[:, 1], -1)[None, :]
    straddle = (y1 > y) != (y2 > y)
    dy = np.where(y2 == y1, 1.0, y2 - y1)
    xint = x1 + (y - y1) * (x2 - x1) / dy
    return ((straddle & (x < xint)).sum(axis=1) % 2) == 1


def _expected(rings, areas):
    lo = [r.min(axis=0) for r in rings]
    hi = [r.max(axis=0) for r in rings]
    rows = []
    for i, ring in enumerate(rings):
        owners = [j for j, other in enumerate(rings)
                  if areas[j] > areas[i] and np.all(lo[j] <= lo[i])
                  and np.all(hi[j] >= hi[i]) and _inside(ring, other).mean() >= .9]
        rows.append((len(owners), min(owners, key=areas.__getitem__) if owners else None))
    return rows


@pytest.mark.parametrize("count", [0, 1, 31, 32, 64, 193])
def test_nesting_matches_directed_numpy_rule(count):
    square = np.array([[0., 0.], [1., 0.], [1., 1.], [0., 1.]])
    rings = [square, square[::-1], np.array([[.3, .3]] * 9 + [[1., .5]]),
             np.array([[.3, .3]] * 8 + [[1., .5]] * 2)]
    areas = [1., 1., .2, .2]
    rng = np.random.default_rng(129)
    for _ in range(count):
        radius = int(rng.integers(1, 6))
        rings.append(square * radius + rng.integers(-4, 4, size=(2,)))
        areas.append(float(radius**2))
    got = require().section_nesting(np.concatenate(rings), list(map(len, rings)), areas)
    assert got == _expected(rings, areas)
    if not count:
        assert got[2:] == [(2, 0), (0, None)]


def test_nesting_checks_ring_widths_before_computing_bounds():
    nesting = require().section_nesting
    points = np.zeros((3, 2))
    assert nesting(points[:0], [], []) == []
    for sizes, areas in [([0, 3], [0., 0.]), ([3], []), ([2], [0.]), ([4], [0.])]:
        with pytest.raises(ValueError, match="section rings"):
            nesting(points, sizes, areas)
    with pytest.raises(ValueError, match="section rings"):
        nesting(points.T, [2], [1.])

def test_section_triangles_offsets_holes_and_empty_groups():
    from tests.earcut_reference import earcut_py
    fn = require().section_triangles
    box = np.array([[0., 0.], [4., 0.], [4., 4.], [0., 4.]])
    points = np.concatenate([box[:3], box, box / 2 + 1, box, box[:3] * 0.])
    indices = fn(points, [[3], [4, 4], [4], [3]])
    expected = np.concatenate([earcut_py(points[:3].tolist(), []),
                               np.array(earcut_py(points[3:11].tolist(), [4])) + 3,
                               np.array(earcut_py(points[11:15].tolist(), [])) + 11])
    np.testing.assert_array_equal(indices, expected)
    assert fn(points[:0], []).shape == (0, 3)
    assert fn(points[-3:], [[3]]).shape == (0, 3)
    for rows in ([], [[]], [[4]], [[2, 16]], [[23]], [[3], [3, 3], [8]]):
        with pytest.raises(ValueError, match="section groups"):
            fn(points, rows)
    for array in (points[::-1], points[:, :1]):
        with pytest.raises(ValueError, match="section groups"):
            fn(array, [[len(points)]])

def test_hatched_fill_uses_one_grouping_with_identical_results(monkeypatch):
    from core import section
    from PySide6.QtGui import QVector3D as V

    square = np.array([[0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]])
    chords = np.stack([square, np.roll(square, -1, axis=0)], axis=1)
    normal = V(0, 0, 1)
    expected = section.fill_triangles(chords, normal)
    lines = section.hatch_segments(chords, normal, .2, True)
    collect = section._fill_groups
    calls = []

    def groups(*args):
        calls.append(True)
        return collect(*args)

    monkeypatch.setattr(section, "_fill_groups", groups)
    triangles, strokes = section.hatched_fill(chords, normal, .2, True)
    np.testing.assert_array_equal(expected, triangles)
    np.testing.assert_array_equal(lines, strokes)
    assert len(calls) == 1

def test_hatch_hits_use_directed_strict_crossings_in_input_order():
    edges = np.array([[0., 2., 3., 5., 0., 3.],
                      [0., 2., -1., 1., 0., -1.]])
    fn = require().hatch_crossings
    points, offsets = fn(edges, [-1., 0., 2., 3.])
    assert offsets == [0, 1, 2, 3, 3]
    np.testing.assert_array_equal(points, [[-1., 1.], [0., 2.], [2., 4.]])
    assert fn(edges, [3.])[0].shape == (0, 2)
    assert fn(edges, [])[1] == [0]
    for invalid in (edges[:, :5], edges[::-1]):
        with pytest.raises(ValueError, match="hatch segments"):
            fn(invalid, [.5])


def test_tangent_keeps_both_coincident_hits_and_repeated_levels():
    rows = np.asarray([[0., 0., 1., 1., 0., 1.],
                       [1., 1., 0., 1., 1., 1.],
                       [0., 1., 0., 0., 1., 0.]])
    points, offsets = require().hatch_crossings(rows, [0., 1., .5, 0.])
    assert offsets == [0, 2, 2, 4, 6]
    np.testing.assert_array_equal(points, [[0., 0.], [0., 0.], [.5, .5], [0., .5],
                                           [0., 0.], [0., 0.]])
