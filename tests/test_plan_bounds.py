# SPDX-License-Identifier: GPL-3.0-or-later
"""Drawing plans observe the live outer vertices in order, including hooks."""
import math
import struct
import weakref
from decimal import Decimal

import pytest
from PySide6.QtGui import QVector3D as V

from core._native import native
from core.edits import _Nearby
from core.geometry import Edge, Face


class Row:
    def __init__(self, xyz):
        self.xyz = xyz

    def toTuple(self):
        return self.xyz


@pytest.mark.parametrize("a,b", [
    ((-0., -1., -0.), (0., 1., 0.)),
    ((0., 1., 0.), (-0., -1., -0.)),
    ((math.nan, 1., -9.), (3., 5., math.nan)),
    ((math.inf, -math.inf, 0.), (-math.inf, math.inf, 2.)),
    ((16777217., 1.e308, -5.e-324), (16777216., -1.e308, 0.)),
])
def test_bounds_keep_first_ties_and_f64_coordinates(a, b):
    item = Edge(Row(a), Row(b))
    lo, hi = tuple(map(min, a, b)), tuple(map(max, a, b))
    assert struct.pack("<6d", *_Nearby._box(item)) == struct.pack("<6d", *lo, *hi)
    near = _Nearby([item], [])
    for i in range(3):
        for endpoint in (lo[i], hi[i], math.nextafter(lo[i], -math.inf),
                         math.nextafter(hi[i], math.inf)):
            w = [-math.inf] * 3 + [math.inf] * 3
            w[i] = w[i + 3] = endpoint
            want = all(lo[j] <= w[j + 3] and hi[j] >= w[j] for j in range(3))
            assert near._index.pick([item], w, near._box) == ([item] if want else [])


def test_empty_and_missing_coordinates_have_different_meanings():
    old = Face([])
    hole = Row((1.e100, 1.e100, 1.e100))
    surface = Face([V(1., 0., 1.), V(2., 0., 1.)], [[hole]])
    near = _Nearby([], [old, surface])
    assert near.faces([old, surface], V(), V()) == [old]
    assert near.faces([old, surface], V(1., 0., 1.), V(1., 0., 1.)) == [surface]
    assert not near.faces([surface], V(8., 8., 8.), V(8., 8., 8.))
    with pytest.raises(ValueError, match="not enough values"):
        _Nearby([], [Face(iter(()))])
    with pytest.raises(ValueError, match="too many values"):
        _Nearby([], [Face([Row((1., 2., 3., 4.))])])


def test_custom_components_and_shortest_row_preserve_python_comparisons():
    p = Decimal("16777217.00000000001")
    q = Decimal("16777217.00000000002")
    edge = Edge(Row([p, 1., 2., None]), Row((q, 1., 2.)))
    raw = _Nearby._box(edge)
    assert raw[0] is p and raw[3] is q
    index = _Nearby([edge], [])
    w = (float(q), 1., 2.) * 2
    assert index._index.pick([edge], w, index._box) == [edge]


def test_read_order_and_failures_do_not_evaluate_later_items():
    calls = []

    class Reader:
        @property
        def vertices(self):
            calls.append("vertices")
            return [self, self]

        def toTuple(self):
            calls.append("row")
            return (1., 2.)

    class Later:
        @property
        def vertices(self):
            pytest.fail("second item read after a failure")

    with pytest.raises(ValueError, match="not enough values"):
        _Nearby([], [Reader(), Later()])
    assert calls == ["vertices", "vertices", "row", "row"]


def test_dynamic_box_replacement_and_deferred_conversion(monkeypatch):
    calls = []

    class Number:
        def __float__(self):
            calls.append("conversion")
            return 0.

    def override(it):
        calls.append(it)
        return (Number(),) + (0.,) * 5

    class First:
        def toTuple(self):
            calls.append(self)
            monkeypatch.setattr(_Nearby, "_box", staticmethod(override))
            return (1., 2., 3.)

    p = First()
    first, a, b = Edge(p, p), object(), object()
    near = _Nearby([first, a, b], [])
    assert calls == [p, p, a, b, "conversion", "conversion"]
    changed = object()
    assert near.edges([a, first, changed, a], V(), V()) == [a, changed, a]
    assert calls[-2:] == [changed, "conversion"]


@pytest.mark.parametrize("kind", ["instance", "class", "subclass"])
def test_qt_readers_are_invoked_once_per_occurrence(kind, monkeypatch):
    calls = []

    def read(point):
        calls.append(point)
        return (float(len(calls)), 0., 0.)

    class Other(V):
        toTuple = read

    a = (Other if kind == "subclass" else V)()
    if kind == "instance":
        monkeypatch.setattr(a, "toTuple", lambda: read(a))
    elif kind == "class":
        monkeypatch.setattr(V, "toTuple", read)
    item = Edge(a, a)
    near = _Nearby([item, item], [])
    assert calls == [a, a, a, a]
    assert near._index.pick([item], (0.,) * 6, near._box) == []
    assert near._index.pick([item], (3., 0., 0.) * 2, near._box) == [item]
    assert calls == [a, a, a, a]

def test_coordinate_proxies_keep_their_source_alive_through_unpacking():
    class Point:
        def toTuple(self):
            return weakref.proxy(self)

        def __iter__(self):
            yield from (1., 2., 3.)

    class Source:
        @property
        def vertices(self):
            return [Point()]

    item = Source()
    assert _Nearby._box(item) == (1., 2., 3.) * 2
    near = _Nearby([], [item])
    assert near._index.pick([item], (1., 2., 3.) * 2, near._box) == [item]


def test_box_winners_preserve_nan_identity():
    x = float("nan")
    item = Face([Row((x, 1., 2.))])
    bounds = _Nearby._box(item)
    assert bounds[0] is bounds[3] is x
    assert bounds[:3] == bounds[3:]


def test_earlier_boxes_live_until_all_scalar_conversions_finish(monkeypatch):
    refs = []

    class Number:
        def __float__(self):
            assert all(f() is not None for f in refs)
            return 0.

    def override(item):
        x = Number()
        refs.append(weakref.ref(x))
        return (x,) + (0.,) * 5

    monkeypatch.setattr(_Nearby, "_box", staticmethod(override))
    _Nearby([object(), object()], [])
    assert len(refs) == 2
    assert all(f() is None for f in refs)


def test_invalid_box_notes_match_the_public_constructor():
    item = Face([Row((None, 0., 0.))])
    with pytest.raises(TypeError) as original:
        native.PlanBoxes([item], [_Nearby._box(item)])
    with pytest.raises(TypeError) as actual:
        _Nearby([], [item])
    assert actual.value.args == original.value.args
    assert getattr(actual.value, "__notes__", []) == getattr(original.value, "__notes__", [])

def test_window_keeps_all_columns_through_margin_computation():
    class N(float):
        pass

    class Temp:
        def toTuple(self):
            x = N(1)
            x.y = N(1)
            return x, weakref.proxy(x.y), 1.

    pts = [Row((0., 2., 0.)), Temp(), Row((2., 3., 2.))]
    m = .01 + 3.e-6
    assert _Nearby._window(pts) == (-m, 1. - m, -m, 2. + m, 3. + m, 2. + m)

def test_both_edge_endpoints_are_read_before_the_first_coordinate():
    calls = []

    class Item:
        @property
        def a(self):
            calls.append("a")
            return self

        @property
        def b(self):
            calls.append("b")
            return self

        def toTuple(self):
            calls.append("point")
            return (1., 2., 3.)

    _Nearby([Item()], [])
    assert calls == ["a", "b", "point", "point"]


@pytest.mark.parametrize("second", [False, True])
def test_edge_reader_stop_is_an_error(second):
    stop = StopIteration("empty position")

    class Missing:
        def toTuple(self):
            raise stop

    a, b = V(), Missing()
    item = Edge(a, b) if second else Edge(b, a)
    with pytest.raises(RuntimeError, match="generator raised StopIteration") as caught:
        _Nearby([item], [])
    assert caught.value.__cause__ is stop
