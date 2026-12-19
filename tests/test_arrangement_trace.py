# SPDX-License-Identifier: GPL-3.0-or-later
"""A split graph has two observable iteration orders before its cycle walk."""
import math
import random
import struct

import pytest

from core import _native
from core import arrangement as ar


class Angles:
    def __init__(self, tied):
        self.tied = tied
        self.calls = []

    def atan2(self, dy, dx):
        self.calls.append(struct.pack("dd", dy, dx))
        return 0. if self.tied else math.atan2(dy, dx)


def _expected(segs, with_edges, trig):
    keys, points, neighbours = ar._split_graph(segs)
    ids = {k: j for j, k in enumerate(keys)}
    edges, rows = [], []
    for i, ring in enumerate(neighbours):
        if with_edges:
            edges.extend((points[i], points[ids[k]]) for k in ring if i < ids[k])
        x, y = points[i]
        fan = []
        for k in set(ring):
            j = ids[k]
            a, b = points[j]
            fan.append((j, trig.atan2(b - y, a - x) if len(ring) > 2 else 0.))
        rows.append(fan)
    return edges, points, _native.require().arrangement_cycles(rows)


def _trace(segs, with_edges=True, trig=math):
    return _native.require().arrangement_trace(
        segs, ar._TOL, ar._ON_SEG, ar._EPS, with_edges, trig)


def _check(segs, with_edges, tied):
    before, after = Angles(tied), Angles(tied)
    expected = _expected(segs, with_edges, before)
    edges, points, loops = _trace(segs, with_edges, after)
    assert (edges, points, loops) == expected
    assert after.calls == before.calls
    positions = {id(p) for p in points}
    assert all(id(q) in positions for edge in edges for q in edge)
    assert [struct.pack("dd", *p) for p in points] == [
        struct.pack("dd", *p) for p in expected[1]]


def _spokes(count):
    rays = [(math.cos(math.tau * j / count), math.sin(math.tau * j / count))
            for j in range(count)]
    return list(zip(rays, rays[1:] + rays[:1])) + [((-0., 0.), p) for p in rays]


@pytest.mark.parametrize("with_edges", [False, True])
@pytest.mark.parametrize("tied", [False, True])
def test_original_order_for_edges_copied_order_for_seeds(with_edges, tied):
    for count in (3, 4, 5, 6, 16, 23, 31):
        segs = _spokes(count)
        _check(segs, with_edges, tied)
        _check(segs[::-1], with_edges, tied)


def test_spurs_crossings_duplicate_edges_and_large_weld_keys():
    segs = [((0., 0.), (3., 0.)), ((3., 0.), (0., 0.)), ((1., -1.), (1., 2.))]
    edges, _, loops = _trace(segs)
    assert len(edges) == 4 and loops == []
    for jump in (-1e20, 1e20):
        a, b = jump, jump + 1e8
        _check([((a, 0.), (b, 0.)), ((b, 0.), (b, 1.)), ((b, 1.), (a, 0.))], True, False)
    _check([], True, False)
    rng = random.Random(96541)
    for i in range(32):
        def point():
            return rng.randrange(-6, 7) + rng.choice([0., 4.e-5]), float(rng.randrange(-6, 7))

        _check([(point(), point()) for _ in range(10)], bool(i & 1), bool(i & 2))


@pytest.mark.parametrize("bad, error", [(math.nan, ValueError), (math.inf, OverflowError)])
def test_split_errors_precede_any_angle_call(bad, error):
    probe = Angles(False)
    with pytest.raises(error, match="cannot convert float"):
        _trace([*_spokes(5), ((bad, 2.), (1., 1.))], trig=probe)
    assert not probe.calls


def test_two_rays_need_no_angle_and_junctions_propagate_errors():
    class Hook:
        @staticmethod
        def atan2(*args):
            raise LookupError("angle")

    _trace([((0., 0.), (1., 0.)), ((1., 0.), (1., 2.))], trig=Hook)
    with pytest.raises(LookupError, match="angle"):
        _trace(_spokes(5), trig=Hook)


def test_hook_result_conversion_follows_all_angle_calls():
    events = []
    released = []

    class Reading:
        def __init__(self, i):
            self.i = i

        def __del__(self):
            released.append(self.i)

        def __float__(self):
            assert not released
            events.append(("convert", self.i))
            return 0.

    def hook(dy, dx):
        i = len(events)
        events.append(("angle", i))
        return Reading(i)

    from types import SimpleNamespace

    _trace(_spokes(5), trig=SimpleNamespace(atan2=hook))
    assert events == [(step, i) for step in ("angle", "convert") for i in range(20)]

    def fails(dy, dx):
        if events:
            raise LookupError("second call")
        events.append(1)
        return None

    events.clear()
    with pytest.raises(LookupError, match="second call"):
        _trace(_spokes(5), trig=SimpleNamespace(atan2=fails))


def test_repeated_directions_and_custom_angle_module_are_kept_separate(monkeypatch):
    grid = [((x, 0.), (x, 5.)) for x in range(6)]
    grid.extend([((0., y), (5., y)) for y in range(6)])
    grid.extend([((12., 0.), (11., -0.)), ((12., 0.), (13., 0.)),
                 ((12., 0.), (12., -1.)), ((12., 0.), (12., 1.))])
    before = Angles(False)
    reference = _expected(grid, True, before)
    assert _trace(grid) == reference
    assert len(set(before.calls)) < len(before.calls)
    assert struct.pack("dd", -0., -1.) in before.calls
    assert struct.pack("dd", +0., -1.) in before.calls
    actual = []
    saved = math.atan2

    def custom(y, x):
        actual.append(struct.pack("dd", y, x))
        return saved(y, x)

    monkeypatch.setattr(math, "atan2", custom)
    assert _trace(grid) == reference
    assert actual == before.calls


def test_angle_lookup_keeps_a_replacement_during_the_walk(monkeypatch):
    calls = []
    original = math.atan2

    def second(dy, dx):
        calls.append("second")
        return original(dy, dx)

    def first(dy, dx):
        calls.append("first")
        monkeypatch.setattr(math, "atan2", second)
        return original(dy, dx)

    monkeypatch.setattr(math, "atan2", first)
    _trace(_spokes(5))
    assert calls == ["first"] + ["second"] * 19


def test_many_distinct_angles_keep_seed_order():
    segs = _spokes(160)
    assert _trace(segs) == _expected(segs, True, Angles(False))
