# SPDX-License-Identifier: GPL-3.0-or-later
"""Projected offset contacts are independent of layer, winding and material."""
import pytest
from PySide6.QtGui import QVector3D as V

from core._native import native
from tools.offset import _place_holes


def test_contacts_including_shared_vertices_and_collinear_edges():
    outside = [(0., 0.), (8., 0.), (8., 4.), (0., 4.)]
    inside = [(2., 1.), (3., 1.), (2., 2.)]
    touch = [(2., 0.), (3., 0.), (2., 2.)]
    cut = [(2., -1.), (3., 1.), (2., 2.)]
    assert native.offset_contacts([inside, touch, cut], [outside], 1e-6) == [False, True, True]
    assert native.offset_contacts([touch], [], 1e-6) == [False]
    assert native.offset_contacts([], [outside], 1e-6) == []
    with pytest.raises((TypeError, ValueError)):
        native.offset_contacts([[(2., 3., 4.)]], [outside], 1e-6)


def test_hole_must_clear_every_outline_even_when_inside_an_earlier_one():
    normal = V(0., 0., 1.)

    def rect(x, y, width):
        return [V(x + a * width, y + b * width, 0.)
                for a, b in [(0, 0), (1, 0), (1, 1), (0, 1)]]

    interior, strip = rect(1, 1, 1), rect(6, 6, 1)
    first = rect(0, 0, 4)
    per, loose = _place_holes([strip, interior], [first], normal)
    assert per == [[interior]] and loose == [strip]
    assert per[0][0] is not interior and per[0][0][0] is interior[0]
    assert _place_holes([interior], [first, rect(2, 2, 1)], normal) is None


def test_projected_outline_keeps_strict_and_inclusive_rules_separate():
    pts = [(0., 0.), (2., 0.), (2., 2.), (0., 2.)]
    shape = native.Outline2D(pts)
    pts.clear()
    assert shape.contains((1., 1.))
    assert not shape.contains((2., 1.))
    assert shape.contains_all([(1., 1.), (2., 1.)], boundary=True)
    assert not shape.contains_all([(1., 1.), (2., 1.)])
    assert shape.contains_any([(1., 1.), (2., 1.)])
    assert not shape.contains_any([(3., 3.)])
    assert not shape.contains_any([]) and shape.contains_all([])
    assert not native.Outline2D([]).contains((0., 0.))
    assert shape.touches((0., 2.))


def test_projected_segment_overflow_occurs_only_after_the_cross_and_dot_checks():
    a, b = (0., 0.), (1e200, 0.)
    with pytest.raises(OverflowError):
        native.projected_on_segment(a, a, b, 1e-7)
    assert not native.projected_on_segment((1., 1.), a, b, 1e-7)
    assert not native.projected_on_segment((-1., 0.), a, b, 1e-7)
