# SPDX-License-Identifier: GPL-3.0-or-later
"""An ordered registry is observable through snaps, welds and later undo."""

import math
import struct

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core import _native
from core.mesh import Mesh


def _chain():
    mesh = Mesh()
    for i in range(599):
        mesh.add_edge(V(i, 0., 0.), V(i + 1, 0., 0.))
    mesh.add_face([V(2., 0., 0.), V(3., 0., 0.), V(0., 1., 0.)])
    mesh.add_face([V(4., 0., 0.), V(5., 0., 0.), V(1., 2., 0.)])
    mesh.vertex(V(1.e18, -1.e18, 0.))
    return mesh


def _state(mesh):
    ids = {v: i for i, v in enumerate(mesh.vertices)}
    return (
        [struct.pack("<fff", *v.position.toTuple()) for v in mesh.vertices],
        [(key, ids[v]) for key, v in mesh._registry.items()],
        [(key, [ids[v] for v in queue]) for key, queue in mesh._displaced.items()],
        mesh._mut_serial, mesh._chunk_dirty,
        [(ids[e.v0], ids[e.v1]) for e in mesh.edges],
        [[ids[v] for v in f.loop] for f in mesh.faces],
    )


def test_long_move_preserves_order_and_promotes_waiters_across_batches():
    ref, actual = _chain(), _chain()
    containers = actual._registry, actual._displaced, actual.vertices
    sequence = [
        (slice(None), V(1., 0., -0.)),  # across every batch boundary
        (slice(None, None, -1), V(-1., 0., 0.)),
        (slice(0, 598, 2), V(1., 0., 0.)),  # each other holder is stationary
        (slice(1, 598, 2), V(1., .000149, 0.)),
        (slice(0, 598, 2), V(-1., .000051, -.00005)),
        (slice(None), V(-.03125, .09375, 1.e-7)),
        (slice(1, 1), V(7., 7., 7.)),
    ]
    saw_queue = False
    for which, shift in sequence:
        ref._chunk_dirty = actual._chunk_dirty = False
        for v in ref.vertices[which]:
            ref.move_vertex(v, shift)
        actual.move_vertices(actual.vertices[which], delta=shift)
        assert _state(ref) == _state(actual)
        assert all(a is b for a, b in zip(containers, (actual._registry, actual._displaced, actual.vertices)))
        saw_queue |= bool(actual._displaced)
    assert saw_queue


def test_mapping_honours_the_matrix_delta_even_when_it_loses_low_bits():
    ref, actual = _chain(), _chain()
    for m in (ref, actual):
        m.vertex(V(33554432., -0., 1.))
    matrix = QMatrix4x4()
    matrix.translate(1., 0., 2.**-25)
    matrix.scale(0.)
    assert matrix.map(actual.vertices[-1].position).x() == 1.
    for v in ref.vertices:
        ref.move_vertex(v, matrix.map(v.position) - v.position)
    actual.move_vertices(actual.vertices, matrix=matrix)
    assert _state(ref) == _state(actual)
    assert actual.vertices[-1].position.x() == 0.


@pytest.mark.parametrize("old,error", [(math.inf, OverflowError), (math.nan, ValueError),
                                       (None, OverflowError)])
def test_nonfinite_keys_fail_at_the_same_point_as_single_edits(old, error):
    ref, actual = _chain(), _chain()
    shift = V(1. if old is not None else math.inf, 1., 1.)
    if old is not None:
        for m in (ref, actual):
            m.vertices[247].position.setY(old)
    with pytest.raises(error) as expected:
        for v in ref.vertices:
            ref.move_vertex(v, shift)
    with pytest.raises(error) as result:
        actual.move_vertices(actual.vertices, delta=shift)
    assert str(expected.value) == str(result.value)
    assert _state(actual) == _state(ref)


def test_native_motion_contract_rejects_incomplete_or_ambiguous_shapes():
    plan = _native.require().motion_plan
    p = (1., 2., 3.)
    assert plan([], 1.e4, mapped=[]) == []
    for kw in ({}, {"delta": p, "mapped": [p]}, {"mapped": []}, {"mapped": [p, p]}):
        with pytest.raises(ValueError, match="translation or mapped rows"):
            plan([p], 1.e4, **kw)
    for scale in (0., -1., math.nan, math.inf):
        with pytest.raises(ValueError):
            plan([p], scale, delta=p)


@pytest.mark.parametrize('positions, expected', [
    ([3., .000049], ([1], [0, 1], False)),
    ([3., .000049, 1.0001], ([1], [0, 1], True)),
    ([3., .000049, 0., 1.0001, 3.], ([1, 2], [0, 1, 2, 4], True)),
    ([.000049, 1.0001], ([0], [], True)),
])
def test_real_landings_can_differ_from_requested_ones(positions, expected):
    from core._native import native

    mesh = [(x, 0., 0.) for x in positions]
    saved = [(0., 0., 0.), (2., 0., 0.)]
    rows, nearby, joined, keys = native.motion_targets(mesh, saved, 4, (1.000049, 0., 0.))
    assert (rows, nearby, joined) == expected
    assert keys == [(1., 0., 0.), (3., 0., 0.)]
    assert native.motion_targets(mesh, saved, 4) == (rows, [], False, [])
    with pytest.raises(ValueError, match='motion rounding'):
        native.motion_targets(mesh, saved, 9)


@pytest.mark.parametrize('x, joined', [(2**24, False), (2**24+2, True)])
def test_single_precision_midpoint_moves_to_even_neighbour(x, joined):
    from core._native import native
    points = [[x, 0., 0.], [x+2, 0., 0.]]
    rows, nearby, welded, dest = native.motion_targets(points, points[:1], 4, (1., 0., 0.))
    assert welded == joined and rows == [0]
    assert nearby == ([0, 1] if joined else [])
    assert dest == [tuple(points[int(joined)])]

def test_per_vertex_offsets_move_with_the_same_order_and_weld_keys():
    ref, actual = _chain(), _chain()
    deltas = [V(1. if i % 2 else -.125, .001 * (i % 3), (i % 10) / 11.)
              for i in range(len(ref.vertices))]
    deltas[0] = V(1, 0, 0)
    for v, step in zip(ref.vertices, deltas):
        ref.place_vertex(v, v.position + step)
    actual.move_vertices(actual.vertices, offsets=dict(zip(actual.vertices, deltas)))
    assert _state(ref) == _state(actual)
    plan = _native.require().motion_plan
    p = (1., 2., 3.)
    for extra in ({"delta": p}, {"mapped": [p]}):
        with pytest.raises(ValueError):
            plan([p], 1.e4, offsets=[p], **extra)
    with pytest.raises(ValueError):
        plan([p], 1.e4, offsets=[])
