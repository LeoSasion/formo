# SPDX-License-Identifier: GPL-3.0-or-later
"""IFC broad phase, independently of the solid intersection result."""
from decimal import Decimal
import math

import numpy as np
import pytest
from PySide6.QtGui import QVector3D

from core._native import native
from core import delivery_workflow as workflow
from core.mesh import Face, Vertex


def _hits(a, b):
    al, ah = a
    bl, bh = b
    return all(min(ah[k], bh[k]) - max(al[k], bl[k]) > 1e-6 for k in range(3))


def _check(boxes):
    lo, hi = zip(*boxes)
    q = native.MeetingBoxes(np.array(lo, dtype=float), np.array(hi, dtype=float))
    for i, a in enumerate(boxes):
        expected = [j for j in range(i+1, len(boxes)) if _hits(a, boxes[j])]
        assert q.rooms_after(i) == expected
        assert [j for j in range(i+1, len(boxes))
                if q.room_pair(a, boxes[j])] == expected
    with pytest.raises(IndexError):
        q.rooms_after(len(boxes))


@pytest.mark.parametrize("axis", range(3))
def test_strict_threshold_and_non_finite_operands(axis):
    rows = [((0.,)*3, (1.,)*3)]
    for v in [0., -0., math.nextafter(1e-6, 0.), 1e-6,
              math.nextafter(1e-6, 1.), 0.5, 1., float("nan"), math.inf, -math.inf]:
        b = [0., 0., 0., 1., 1., 1.]
        b[axis+3] = v
        rows.append((tuple(b[:3]), tuple(b[3:])))
        b = [0., 0., 0., 1., 1., 1.]
        b[axis] = v
        rows.append((tuple(b[:3]), tuple(b[3:])))
    _check(rows + rows[::-1])


def test_original_room_order_even_when_a_box_meets_many_branches():
    rng = np.random.default_rng(624)
    low = rng.integers(-3, 4, size=(187, 3)).astype(float)
    high = low + rng.integers(0, 6, size=low.shape)
    _check([(tuple(a), tuple(b)) for a, b in zip(low.tolist(), high.tolist())])


def test_custom_numbers_are_compared_before_subtraction():
    v = Decimal("1.00000000000000001") + Decimal("0.000001")
    a = ((Decimal(1),)*3, (v,)*3)
    assert native.MeetingBoxes.room_pair(a, a) == _hits(a, a)
    b = ((0.0,)*3, (2.0,)*3)
    with pytest.raises(TypeError, match="unsupported operand"):
        native.MeetingBoxes.room_pair((a[0], b[1]), b)


def _space(name, x):
    return {"name": name, "faces": [Face([Vertex(QVector3D(x, 0., 0.)),
                                           Vertex(QVector3D(x+1., 1., 1.)),
                                           Vertex(QVector3D(x+1., 0., 1.))])]}


def test_indices_are_local_to_one_check():
    rooms = [_space("a", 0.), _space("b", .5), _space("c", 1.)]
    assert list(workflow._room_pairs(rooms)) == [(rooms[0], rooms[1]), (rooms[1], rooms[2])]
    for vertex in rooms[1]["faces"][0].loop:
        vertex.position.setX(4.)
    assert not list(workflow._room_pairs(rooms))
    assert not list(workflow._room_pairs([]))


def test_live_boxes_are_read_after_the_preceding_intersection(monkeypatch):
    read = []
    rooms = [_space(n, 0.) for n in ("a", "b", "c")]
    original = workflow.bounds

    def track(room):
        read.append(room["name"])
        return original(room)

    monkeypatch.setattr(workflow, "bounds", track)
    pairs = workflow._room_pairs(rooms)
    assert next(pairs) == (rooms[0], rooms[1])
    assert read == ["a", "b"]
    rooms[2] = _space("c", 3.)
    # The original inner slice still holds the first C until this row ends.
    assert next(pairs)[0] is rooms[0]
    assert not list(pairs)
    assert read == ["a", "b", "c", "b", "c", "c"]


def test_vertex_protocol_is_never_batched():
    class Point(Vertex):
        pass

    a, b, c = [_space(x, 0.) for x in "abc"]
    c["faces"][0].loop[0] = Point(QVector3D(0., 0., 0.))
    pairs = workflow._room_pairs([a, b, c])
    assert next(pairs) == (a, b)
    for v in c["faces"][0].loop:
        v.position.setX(9.)
    assert not list(pairs)


def test_large_python_integers_and_missing_axes_on_custom_sources():
    x = 2**53
    box = ((x, 0, 0), (x+1, 1, 1))
    assert native.MeetingBoxes.room_pair(box, box)
    with pytest.raises(TypeError):
        native.MeetingBoxes.room_pair((None, box[1]), box)


def test_non_finite_boxes_keep_reference_operand_order():
    unit = ((0.,)*3, (1.,)*3)
    nan = ((math.nan,)*3, (math.nan,)*3)
    big = ((-1e308, 0., 0.), (1e308, 1., 1.))
    _check([unit, nan, big, big, nan, unit]*4)
