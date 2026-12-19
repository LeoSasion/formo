# SPDX-License-Identifier: GPL-3.0-or-later
"""Direct Python callers and the native intersection snap share one solver."""
import struct

import numpy as np
import pytest
from PySide6.QtGui import QVector3D as V

from core import snap
from core.topology import segment_intersection
from tests.segment_reference import segment_intersection as reference


def result(fn, *args):
    try:
        p = fn(*args)
    except (ValueError, TypeError, ZeroDivisionError, OverflowError) as exc:
        return type(exc), str(exc)
    return None if p is None else struct.pack("<3f", *p.toTuple())


def compare(*args):
    assert result(segment_intersection, *args) == result(reference, *args)


@pytest.mark.parametrize("tol", (0., -1., float("nan"), float("inf"), 1.e-4, None))
def test_zero_length(tol):
    compare(V(), V(), V(-1, 1, 0), V(1, 1, 0), tol)
    compare(V(), V(1, 1, 0), V(), V(), tol)


def test_subnormal_square_is_not_overflow():
    big = 2. ** 100
    tiny = 2. ** -100
    args = V(), V(big, 0, tiny), V(0, -2. ** -125, 0), V(tiny, big, 0)
    compare(*args)
    assert segment_intersection(*args) == V()


@pytest.mark.parametrize("tol", (np.float32(1.e-7), np.float64(1.e-7), 1.e-7))
def test_endpoint_precision_follows_tolerance(tol):
    x = 1. + 2. ** -23
    compare(V(), V(1, 0, 0), V(x, -1, 0), V(x, 1, 0), tol)


def test_long_guide_gap_neighbors():
    a, b = V(-5.e6, 0, 0), V(5.e6, 0, 0)
    for gap in (1. - 2. ** -24, 1., 1. + 2. ** -23):
        c, d = V(0, -5.e6, gap), V(0, 5.e6, gap)
        compare(a, b, c, d)
        assert (segment_intersection(a, b, c, d) is None) == (gap > 1.)


def test_scalar_against_original_directed_pairs(monkeypatch):
    # No platform probe is necessary on a scalar call.
    def unexpected(*args, **kwargs):
        pytest.fail("cold scalar call probed vector arithmetic")

    monkeypatch.setattr("core._native.qt_hypot", unexpected)
    points, pairs = snap._hit_sample(seed=8142, n=2400)
    ends = [(V(*a), V(*b)) for a, b in points.tolist()]
    for i, j in pairs:
        compare(*ends[i], *ends[j])
        compare(*ends[j], *ends[i])


@pytest.mark.parametrize("size", (1, 3, 4, 11, 260))
def test_stroke_contacts_preserve_anchor_identity_and_edge_order(size):
    from core.geometry import Edge
    from core.topology import plan_edge_split

    a, b = V(0, 0, 0), V(2, 0, 0)
    first, second = V(1, 0, 0), V(1, 1, 0)
    graze = Edge(first, second)
    e = Edge(V(.5, -1, 0), V(.5, 1, 0))
    shift = Edge(V(.25, 2, 0), V(.25, 3, 0))
    far = Edge(V(3, -1, 0), V(3, 1, 0))
    seq = [graze, e, shift, far, graze]
    seq = [seq[k % len(seq)] for k in range(size)]
    for rows in (seq, tuple(seq), iter(seq)):
        lines, cuts = plan_edge_split(rows, a, b)
        assert lines[0][0] is a and lines[-1][1] is b
        assert lines[-1][0] is first and lines[-2][1] is first
        assert list(cuts) == ([e] if size > 1 else [])
        if cuts:
            assert lines[0][1] == cuts[e] == V(.5, 0, 0)
            # The first hit contributes the segment endpoint. The last
            # occurrence of this edge overwrites the value in the mapping.
            assert (lines[0][1] is cuts[e]) == (size < 7)


def test_stroke_contact_batches_do_not_repeat_or_drop_boundary_edges():
    from core.geometry import Edge
    from core.topology import plan_edge_split
    from tests.segment_reference import segment_intersection

    start, end = V(-1, 0, 0), V(1500, 0, 0)
    hits = {0, 190, 191, 192, 193, 382, 383, 384, 385, 1148, 1149, 1150}
    seq = [Edge(V(i, -1, 0), V(i, 1 if i in hits else -2, 0)) for i in range(1151)]
    ref = [(e, segment_intersection(start, end, e.a, e.b)) for e in seq]
    expect = [(e, v) for e, v in ref if v is not None]
    assert len(expect) == len(hits)
    for rows in (seq, tuple(seq), iter(seq)):
        lines, cuts = plan_edge_split(rows, start, end)
        assert len(lines) == len(hits) + 1
        assert list(cuts.items()) == expect
        assert lines[0][0] is start and lines[-1][1] is end


@pytest.mark.parametrize("calibrated", (False, True))
def test_first_cut_wins_by_real_distance_with_axis_swaps(monkeypatch, calibrated):
    import math
    from core import _native, topology

    mode = _native.qt_hypot() if calibrated else None
    monkeypatch.setattr(_native, "qt_hypot", lambda **kw: mode)
    k = 1.e-4 / math.sqrt(53.)
    a, b = V(), V(1, 0, 0)
    points = [V(*xyz) for xyz in ((4*k, 6*k, k), (4*k, k, 6*k),
                                  (.5, 0, 0), (.50008, 0, 0), (.50016, 0, 0),
                                  (.5, 1, 0), (.5, -1, 0), (1, 0, 0))]
    for src in (points, points[::-1], points[1:] + points[:1]):
        expected = []
        for p in src:
            if not any((p - q).length() <= 1.e-4 for q in [a, b, *expected]):
                expected.append(p)
        expected.sort(key=lambda p: V.dotProduct(p - a, b - a))
        actual = topology._order_along(a, b, src)
        assert list(map(id, actual)) == list(map(id, expected))


def test_cut_rows_require_whole_points():
    from core._native import native
    for n in (0, 1, 3, 5, 7, 10):
        with pytest.raises(ValueError, match="expected two endpoints"):
            native.cut_indices([0.] * n, 1.e-4, None, qt_vector=V)
    with pytest.raises(ValueError):
        native.cut_indices([0.] * 6, 0., None, qt_vector=V)
