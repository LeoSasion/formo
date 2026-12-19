# SPDX-License-Identifier: GPL-3.0-or-later
"""The graph publishes a native trim plan in input order."""

import math

import numpy as np
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native, topology
from core.mesh import Mesh


def _line(a, b, offset=0.):
    return (a, offset, -0.), (b, offset, -0.)


def _trim(segments, slots, formula, owners=None):
    if owners is None:
        owners = list(range(len(segments)))
    return _native.require().orphan_trims(
        segments, owners, slots, 1e-3, formula, qt_vector=V,
        check_extremes=topology._check_extreme_edges)


@pytest.mark.parametrize("formula", [None, "msvc", "libc++", "libstdc++"])
def test_cut_order_and_first_equidistant_corner(formula):
    for offset in (.0005, -.0005):
        edges = [_line(0., 10.), _line(2., 4., offset), _line(2., 4., -offset)]
        [(row, [(a, b), (c, d)])] = _trim(edges, [0], formula)
        assert row == 0 and a == edges[0][0] and d == edges[0][1]
        assert b == (2., V(0., offset, 0.).y(), -0.)
        assert c == (4., b[1], -0.)
        assert math.copysign(1., a[2]) == math.copysign(1., d[2]) == -1.
    identical = [_line(0., 2.), _line(2., 0.)]
    assert _trim(identical, [0, 1], formula) == [(0, [])]
    assert _trim(identical, [1, 0], formula) == [(1, [])]
    owner = object()
    assert _trim(identical, [0, 1], formula, [owner, owner]) == []


@pytest.mark.parametrize("formula", [None, "msvc", "libc++", "libstdc++"])
def test_short_intersections_gap_tolerance_and_direction(formula):
    assert _trim([_line(0., 1.), _line(0., 1e-4)], [0], formula) == []
    assert _trim([_line(0., 1.), _line(0., .0001001)], [0], formula)
    assert _trim([_line(0., 1.), _line(0., .50), _line(.50099, 1.)], [0], formula) == [(0, [])]
    [(row, [(s, t)])] = _trim([_line(1., 0.), _line(0., .50), _line(.50101, 1.)], [0], formula)
    assert row == 0 and s[0] == V(.50101, 0., 0.).x() and t[0] == .5
    # A line can start within tolerance then diverge. The cut keeps the
    # projection when the closest corner would exceed the snap radius.
    off = ((20., .0018, 0.), (80., .0072, 0.))
    [(row, [(a, b), (c, d)])] = _trim([_line(0., 100.), off], [0], formula)
    assert b == (20., 0., 0.) and c == (80., 0., 0.)


def test_irregular_box_inputs_preserve_numpy_policy_before_mutation():
    mesh = Mesh()
    mesh.add_edge(V(), V(1., 2., 3.))
    for vertex in mesh.vertices:
        vertex.position = V(1e15, 1e15, 1e15)
    edges = mesh.edges.copy()
    with np.errstate(invalid="raise"), pytest.raises(FloatingPointError, match="cast"):
        topology.prune_collinear_orphan_edges(mesh)
    assert mesh.edges == edges
    with np.errstate(invalid="warn"), pytest.warns(RuntimeWarning, match="cast") as warnings:
        assert not topology.prune_collinear_orphan_edges(mesh)
    assert len(warnings) == 2 and mesh.edges == edges


def test_first_sparse_edit_does_not_force_qt_probe(monkeypatch):
    decisions = []
    monkeypatch.setattr(_native, "qt_hypot",
                        lambda *, calibrate: decisions.append(calibrate))
    mesh = Mesh()
    for i in range(300):
        mesh.add_edge(V(i, 0., 0.), V(i, 1., 0.))
    assert topology.prune_collinear_orphan_edges(mesh) == []
    assert decisions == [False]


def test_empty_negative_unaligned_and_malformed_queries():
    empty = np.empty((0, 3), dtype=np.float64)
    with pytest.raises(IndexError):
        topology._box_grid(empty, empty)(0)
    padded = np.frombuffer(bytearray(49), dtype=np.float64, offset=1).reshape(2, 3)
    padded[1] = 1.
    index = topology._box_grid(padded, padded)
    assert index(-1) == [1]
    padded[0] = 1.
    assert index(-1) == [1]
    with pytest.raises(ValueError, match="matching"):
        topology._box_grid(empty, padded)
    with pytest.raises(ValueError, match="identity"):
        _trim([_line(1., 2.)], [1], "msvc")
    with pytest.raises(ValueError, match="identity"):
        _trim([_line(1., 2.)], [0], None, [])
    with pytest.raises(ValueError, match="nonnegative"):
        _native.require().orphan_trims([], [], [], -1.)
    with pytest.raises(ValueError, match="Qt"):
        _native.require().orphan_trims([], [], [], 1e-3)


@pytest.mark.parametrize("calibrated", [True, False])
def test_graph_keeps_flags_and_existing_boundary_owners(monkeypatch, calibrated):
    if not calibrated:
        monkeypatch.setattr(_native, "qt_hypot", lambda **kwargs: None)
    else:
        _native.qt_hypot()
    m = Mesh()
    a = m.add_edge(V(-2., 0., 0.), V(6., 0., 0.))
    a.material, a.layer, a.hidden = {"mat": "Pine"}, "West", True
    face = m.add_face([V(), V(4., 0., 0.), V(4., 5., 0.)])
    existing = m.find_edge(*face.loop[:2])
    existing.layer = "East"
    before = m.capture_state()
    for _ in range(2):
        assert topology.prune_collinear_orphan_edges(m) == [a]
        assert existing in m.edges and existing.layer == "East"
        assert existing.faces == [face]
        pieces = [e for e in m.edges if not e.faces]
        assert [(e.a.x(), e.b.x()) for e in pieces] == [(-2., 0.), (4., 6.)]
        assert all(e.material == a.material and e.layer == "West" and e.hidden for e in pieces)
        assert not topology.prune_collinear_orphan_edges(m)
        m.restore_state(before)
        assert m.capture_state() == before
