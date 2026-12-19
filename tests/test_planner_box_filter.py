# SPDX-License-Identifier: GPL-3.0-or-later
"""The broad phase may change cost but cannot change planning order."""
import gc
import weakref

import pytest
from PySide6.QtGui import QVector3D as V

from core._native import native
from core.edits import _Nearby, _PlanEdges
from core.geometry import Edge, Face


def test_live_pieces_keep_order_and_identity():
    first = Edge(V(), V(2, 3, 0))
    far = Edge(V(5, 5, 5), V(6, 6, 6))
    other = Edge(V(), V(2, 3, 0))
    old = Face([V(), V(1, 0, 0), V(0, 1, 0)])
    edges = _PlanEdges([far, first])
    faces = [old]
    near = _Nearby(edges, faces)
    edges.append(other)
    edges.append(first)
    query = V(.25, .25, 0)
    assert list(map(id, near.edges(edges, query, query))) == list(map(id, (first, other, first)))
    edges.remove(first)
    assert list(map(id, near.edges(edges, query, query))) == list(map(id, (other, first)))
    assert near.faces(faces, query, query)[0] is old
    faces[0] = Face([V(8, 6, 2), V(8, 7, 1), V(8, 8, 2)])
    assert not near.faces(faces, query, query)


def test_nearby_boundaries_and_dynamic_calls():
    low, high = (0., 0., 0., 1., 1., 1.), (1., 1., 1., 5., 2., 4.)
    a, b = object(), object()
    table = native.PlanBoxes([a], [low])
    calls = []

    def box(x):
        calls.append(x)
        return high

    assert table.pick([b, a, b], low, box) == [b, a, b]
    assert table.pick([b], low, box) == [b]
    assert not table.pick([b, a], (float("nan"), *low[1:]), box)
    assert calls == [b]
    with pytest.raises(ValueError):
        native.PlanBoxes([], [low])


def test_plan_lifetime_and_collector():
    class Item:
        pass
    row = Item()
    token = weakref.ref(row)
    table = native.PlanBoxes([row], [(0.,) * 6])
    row.table = table
    del row
    gc.collect()
    assert token() is not None
    del table
    gc.collect()
    assert token() is None
