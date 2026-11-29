# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Erasing a hole's edge must not leave a hole without a boundary (#1191).

The report came from an offset: a rectangle offset outward leaves a ring
face whose hole is the original rectangle. Erasing one of the hole's
edges removed the segment but left the face still claiming the hole —
the opening stayed in the drawing (and in the saved file) with part of
its boundary gone and unpickable. A face cannot outlive a *bounding*
edge, but it can outlive a hole edge: the hole goes with the edge and
the face fills in. The hole's other edges stay as free lines."""
from __future__ import annotations

from PySide6.QtGui import QVector3D

from core.history import (AddFaceCommand, CompoundCommand, DeleteFaceCommand,
                          EraseSelectionCommand, History)
from core.scene import Scene
from core.topology import offset_loop


def V(x: float, y: float, z: float = 0.0) -> QVector3D:
    return QVector3D(float(x), float(y), float(z))


def test_segment_index_matches_outer_loop_keys_and_append_order():
    from itertools import product

    import numpy as np

    from core._native import native
    from core.topology import _KEY_DECIMALS, _key, _loop_edges

    a, b, c = V(0.03125, -0.0), V(-0.09375, 5), V(3.0e35, 0)
    d, e = V(0.0312, 0), V(-0.0938, 5)
    initial = [[a, b, c, b], [], [e, d, V(0, 8)]]
    appended = [d, b, a, V(0, -1)]
    starts = [0]
    for loop in initial:
        starts.append(starts[-1] + len(loop))
    coords = np.asarray([p.toTuple() for loop in initial for p in loop], dtype=np.float32)
    index = native.SegmentFaces(coords, starts, _KEY_DECIMALS)
    index.insert(len(initial), [p.toTuple() for p in appended])
    reference = {}
    for row, loop in enumerate([*initial, appended]):
        for edge in _loop_edges(loop):
            reference.setdefault(edge, []).append(row)
    for p, q in product([a, b, c, d, e, appended[-1]], repeat=2):
        key = frozenset((_key(p), _key(q)))
        assert index.faces(p.toTuple(), q.toTuple()) == reference.get(key, [])


def test_erase_face_lookup_matches_rounded_loop_sets_in_mesh_order():
    import numpy as np

    from core._native import native
    from core.topology import _KEY_DECIMALS

    a, b, c, d = V(0.03125, -0.0), V(3, 0), V(3, 4), V(0, 4)
    near = V(0.0312, 0)
    loops = [[a, b, c], [a, b, d], [c, b, near, b]]
    requested = [[near, c, b], [d, b, a], [b, c, a], [a, b, c]]
    starts = [0, 3, 6, 10]
    corners = np.asarray([p.toTuple() for loop in loops for p in loop], dtype=np.float32)
    queries = [[p.toTuple() for p in loop] for loop in requested]
    assert native.erase_face_rows(corners, starts, queries, _KEY_DECIMALS) == [0, 1, 2, None]


def test_cascade_reads_the_new_outer_loop_after_an_earlier_merge():
    scene = Scene()
    mesh = scene.mesh

    def rectangle(x):
        return mesh.add_face([V(x, 0), V(x + 1, 0), V(x + 1, 1), V(x, 1)])

    original = [rectangle(x) for x in (0, 1, 5)]
    shared = _edge(scene, (1, 0), (1, 1))
    rim = _edge(scene, (0, 0), (0, 1))
    history = History(scene)
    assert history.execute(EraseSelectionCommand([shared, rim], [original[-1]]))
    assert not mesh.faces
    assert history.undo() and mesh.faces == original
    assert history.redo() and not mesh.faces


def _offset_ring():
    """A 4×4 face offset outward by 0.5, built the way OffsetTool._commit
    builds it: a ring (offset loop, original as its hole) + the original
    face inside."""
    scene = Scene()
    hist = History(scene)
    loop = [V(0, 0), V(4, 0), V(4, 4), V(0, 4)]
    face = scene.mesh.add_face(loop)
    outer = offset_loop(loop, V(0, 0, 1), -0.5)
    hist.execute(CompoundCommand([
        DeleteFaceCommand(face),
        AddFaceCommand(list(outer), auto=False, holes=[list(loop)]),
        AddFaceCommand(list(loop), auto=False),
    ]))
    return scene, hist


def _edge(scene, p, q):
    m = scene.mesh
    return m.find_edge(m.vertex_at(V(*p)), m.vertex_at(V(*q)))


def _ring(scene):
    return next(f for f in scene.mesh.faces if f.holes)


def _inner(scene):
    return next(f for f in scene.mesh.faces if not f.holes)


def test_erasing_a_hole_edge_fills_the_hole_and_keeps_the_face():
    scene, hist = _offset_ring()
    hist.execute(EraseSelectionCommand([], [_inner(scene)]))
    assert len(scene.mesh.faces) == 1 and _ring(scene).holes

    hist.execute(EraseSelectionCommand([_edge(scene, (0, 0), (4, 0))]))

    (ring,) = scene.mesh.faces
    assert ring.holes == []                       # the opening filled in
    assert abs(ring.area() - 25.0) < 1e-6         # the whole 5×5 outline
    assert len(scene.mesh.edges) == 7             # 4 outer + 3 hole lines
    leftover = _edge(scene, (4, 0), (4, 4))
    assert leftover is not None and leftover.faces == []   # a free line


def test_erasing_the_inner_face_with_two_of_its_edges_keeps_the_ring():
    scene, hist = _offset_ring()
    edges = [_edge(scene, (0, 0), (4, 0)), _edge(scene, (4, 0), (4, 4))]
    hist.execute(EraseSelectionCommand(edges, [_inner(scene)]))

    (ring,) = scene.mesh.faces
    assert ring.holes == []
    assert abs(ring.area() - 25.0) < 1e-6
    assert len(scene.mesh.edges) == 6             # 4 outer + 2 left lines


def test_erasing_the_inner_face_with_all_its_edges_keeps_the_ring():
    scene, hist = _offset_ring()
    loop = [((0, 0), (4, 0)), ((4, 0), (4, 4)),
            ((4, 4), (0, 4)), ((0, 4), (0, 0))]
    edges = [_edge(scene, a, b) for a, b in loop]
    hist.execute(EraseSelectionCommand(edges, [_inner(scene)]))

    (ring,) = scene.mesh.faces
    assert ring.holes == []
    assert len(scene.mesh.edges) == 4             # the outer outline only


def test_undo_brings_the_hole_back():
    scene, hist = _offset_ring()
    hist.execute(EraseSelectionCommand([], [_inner(scene)]))
    hist.execute(EraseSelectionCommand([_edge(scene, (0, 0), (4, 0))]))
    (ring,) = scene.mesh.faces
    assert ring.holes == []

    hist.undo()
    assert len(_ring(scene).holes) == 1
    assert _edge(scene, (0, 0), (4, 0)) is not None


def test_erasing_an_outer_edge_still_takes_the_ring_with_it():
    scene, hist = _offset_ring()
    hist.execute(EraseSelectionCommand(
        [_edge(scene, (-0.5, -0.5), (4.5, -0.5))]))

    (inner,) = scene.mesh.faces                   # the ring died, as before
    assert inner.holes == []
    assert abs(inner.area() - 16.0) < 1e-6
    assert len(scene.mesh.edges) == 7


def test_erasing_a_shared_edge_still_merges_the_two_faces():
    scene, hist = _offset_ring()
    hist.execute(EraseSelectionCommand([_edge(scene, (0, 0), (4, 0))]))

    (merged,) = scene.mesh.faces                  # the split line dissolved
    assert merged.holes == []
    assert abs(merged.area() - 25.0) < 1e-6
    # Only the erased side goes: the inner square's other three stay as
    # lines on the merged face (#631, PR #647), besides the outer four.
    assert len(scene.mesh.edges) == 7
