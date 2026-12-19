# SPDX-License-Identifier: GPL-3.0-or-later
"""Apply native face matches in request order without re-searching the mesh."""
import numpy as np
import pytest
from PySide6.QtGui import QVector3D as V

from core._native import native
from core.history import EraseSelectionCommand, History
from core.scene import Scene


def _square(x, y=0, side=4):
    return [V(x, y, 0), V(x + side, y, 0), V(x + side, y + side, 0), V(x, y + side, 0)]


def test_native_erase_query_keeps_its_order_without_holding_mesh_rows():
    a = [p.toTuple() for p in _square(0)]
    b = [p.toTuple() for p in _square(8)]
    requested = [b, a[::-1], a, [], b]
    query = native.EraseFaceQuery(requested, 4)
    for loops, expected in [
        ([a, a, a, b], [3, 0, 1, None, None]),
        ([b, a, b, []], [0, 1, None, 3, 2]),
        ([b, b, b, a], [0, 3, None, None, 1]),
        ([], [None] * 5),
    ]:
        xyz = np.asarray([p for loop in loops for p in loop], dtype=np.float32).reshape(-1, 3)
        starts = [0, *np.cumsum(list(map(len, loops)), dtype=np.int64).tolist()]
        assert query.resolve(xyz, starts) == expected
        assert native.erase_face_rows(xyz, starts, requested, 4) == expected
        assert query.resolve(xyz, starts) == expected


def test_native_erase_query_accepts_padded_float_fields_and_rejects_invalid_ranges():
    loop = [p.toTuple() for p in _square(0)]
    raw = np.zeros(len(loop), dtype=[("tag", "u1"), ("pos", "f4", (3,))])
    points = raw["pos"]
    points[:] = loop
    assert not points.flags.aligned
    query = native.EraseFaceQuery([loop], 4)
    assert query.resolve(points[::-1], [0, 4]) == [0]
    index = native.SegmentFaces(points, [0, 4], 4)
    assert index.faces(loop[1], loop[2]) == [0]
    for starts in ([], [0, 2], [1, 4], [0, 3, 1, 4]):
        with pytest.raises(ValueError):
            query.resolve(points, starts)
    with pytest.raises(ValueError):
        query.resolve(points[:, :2], [0, 4])
    with pytest.raises(ValueError):
        native.EraseFaceQuery([loop], 9)


@pytest.mark.parametrize("removed", [[], [1], [3, 0, 3], [2, 0, 1, 3]])
def test_native_segment_index_skips_removed_rows_and_numbers_insertions_after_survivors(removed):
    a, b, c, d = [p.toTuple() for p in _square(0)]
    loops = [[a, b, c], [], [a, b, d, b], [d, c, b, a]]
    retained = [row for i, row in enumerate(loops) if i not in removed]
    corners = np.asarray([p for loop in loops for p in loop], dtype=np.float32)
    index = native.SegmentFaces(corners, [0, 3, 3, 7, 11], 4, removed=removed)
    index.insert(len(retained), [b, c, d])
    retained.append([b, c, d])
    for u, v in [(b, a), (b, c), (b, d), (c, d), (d, a)]:
        expected = [i for i, row in enumerate(retained)
                    for p, q in zip(row, row[1:] + row[:1]) if {p, q} == {u, v}]
        assert index.faces(u, v) == expected
    with pytest.raises(ValueError, match="invalid removed face row"):
        native.SegmentFaces(corners, [0, 3, 3, 7, 11], 4, removed=[len(loops)])


def test_mixed_erase_compacts_edges_once_per_batch_and_preserves_order(monkeypatch):
    scene = Scene()
    mesh = scene.mesh
    history = History(scene)
    left, right = [mesh.add_face(_square(x)) for x in (0, 4)]
    common, = [e for e in mesh.edges if len(e.faces) == 2]
    a, b, soft = [e for e in mesh.edges if e.faces == [left]]
    soft.soft = True
    edges = mesh.edges
    before = mesh.capture_state()
    compact = mesh.compact_detached_edges
    batches = []

    def verify(detached):
        assert all(e not in e.v0.edges and e not in e.v1.edges for e in detached)
        if detached:
            batches.append(set(detached))
        compact(detached)

    monkeypatch.setattr(mesh, "compact_detached_edges", verify)
    assert history.execute(EraseSelectionCommand([b, b, a], [left]))
    assert batches == [{a, b}, {soft}]
    assert edges is mesh.edges and edges == [e for e in before["edges"] if e not in (a, b, soft)]
    assert common.faces == [right]
    assert history.undo() and mesh.capture_state() == before
    assert history.redo() and batches[2:] == batches[:2]
    assert history.undo() and mesh.capture_state() == before


def test_erase_reads_distinct_saved_points_again_on_each_execution(monkeypatch):
    from core.geometry import Edge

    scene = Scene()
    history = History(scene)
    m = scene.mesh
    # The saved point and its current vertex are in neighbouring weld
    # cells. Both selected edges must use the existing lookup semantics.
    p, q, r = V(0, 1, 0), V(1.000049, 1, 0), V(2, 1, 0)
    requested = [Edge(p, q), Edge(q, r)]
    command = EraseSelectionCommand(requested + requested[:1])
    q.setX(17)
    current = V(1.000051, 1, 0)
    left = m.add_edge(p, current)
    right = m.add_edge(current, r)
    other = m.add_edge(q, r)
    resolved = []
    vertex_at = m.vertex_at

    def lookup(point):
        result = vertex_at(point)
        resolved.append(result)
        return result

    monkeypatch.setattr(m, "vertex_at", lookup)
    assert history.execute(command)
    assert m.edges == [other]
    assert resolved == [left.v0, left.v1, right.v1]
    assert history.undo() and m.edges == [left, right, other]
    assert history.redo() and m.edges == [other]
    assert resolved[3:] == resolved[:3]


def test_failure_while_detaching_edges_rolls_back_order_and_incidence(monkeypatch, tmp_path):
    scene = Scene()
    mesh = scene.mesh
    history = History(scene)
    history.error_log = str(tmp_path / "erase-edge.log")
    edges = [mesh.add_edge(V(i, 0, 0), V(i + 1, 0, 0)) for i in range(5)]
    before = mesh.capture_state()
    detach = mesh._detach_edge

    def fail(edge):
        detach(edge)
        if edge is edges[1]:
            raise ValueError("after detaching two edges")

    monkeypatch.setattr(mesh, "_detach_edge", fail)
    assert not history.execute(EraseSelectionCommand(edges))
    assert "after detaching two edges" in history.last_error
    assert not history.undo_stack and not history.redo_stack
    assert mesh.capture_state() == before


@pytest.mark.parametrize("rows", [[], [1], [3, 0], [4, 0, 2, 1, 3]])
def test_batch_detaches_radials_like_individual_removals(rows):
    mesh = Scene().mesh
    outer = _square(0)
    hole = _square(1, 1, 2)
    ring = mesh.add_face(outer, [hole[::-1]])
    mesh.add_face(_square(4))
    mesh.add_face(hole)
    mesh.add_face(outer)
    loop = _square(10)
    mesh.add_face([loop[0], loop[1], V(12, 2, 0), *loop[1:]])
    ring.attrs["color"] = [.3, .5, .75]
    faces = mesh.faces
    edges = mesh.edges
    before = mesh.capture_state()
    selected = [faces[i] for i in rows]
    for f in selected:
        mesh.remove_face(f)
    expected = mesh.capture_state()
    mesh.restore_state(before)
    serial = mesh._mut_serial
    assert mesh.remove_face_rows(rows) == selected
    assert mesh._mut_serial == serial + len(rows)
    assert mesh.faces is faces and mesh.edges is edges
    assert mesh.capture_state() == expected


def test_face_erase_resolves_coincident_candidates_in_mesh_order_during_do_and_redo():
    scene = Scene()
    history = History(scene)
    mesh = scene.mesh
    first = mesh.add_face(_square(0))
    kept = mesh.add_face(_square(7))
    second = mesh.add_face(_square(0)[::-1])
    third = mesh.add_face(_square(0))
    for i, f in enumerate(mesh.faces):
        f.attrs["mat"] = str(i)
    scene.select([first, second, kept, third])
    state = mesh.capture_state()
    # The command stores coordinates. The two matching requests consume
    # the first two occurrences, regardless of the source face's identity.
    cmd = EraseSelectionCommand([], [third, third])
    assert history.execute(cmd)
    assert mesh.faces == [kept, third] and scene.selection == {kept, third}
    assert history.undo() and mesh.capture_state() == state
    assert history.redo() and mesh.faces == [kept, third]
    assert history.undo() and mesh.capture_state() == state


def test_saved_face_query_does_not_follow_a_moved_vertex():
    scene = Scene()
    mesh = scene.mesh
    history = History(scene)
    moved = mesh.add_face(_square(0))
    target = mesh.add_face(_square(7))
    command = EraseSelectionCommand([], [moved, target])
    mesh.move_vertex(moved.loop[0], V(-1, 0, 0))
    before = mesh.capture_state()
    assert history.execute(command) and mesh.faces == [moved]
    assert history.undo() and mesh.capture_state() == before
    assert history.redo() and mesh.faces == [moved]


def test_failure_after_partial_detach_restores_every_edge(monkeypatch, tmp_path):
    scene = Scene()
    mesh = scene.mesh
    history = History(scene)
    history.error_log = str(tmp_path / "erase.log")
    faces = [mesh.add_face(_square(i * 4)) for i in range(5)]
    before = mesh.capture_state()
    detach = mesh._detach_face

    def fail(face):
        detach(face)
        if face is faces[0]:
            raise ValueError("after detaching two faces")

    monkeypatch.setattr(mesh, "_detach_face", fail)
    assert not history.execute(EraseSelectionCommand([], [faces[3], faces[0], faces[4]]))
    assert "after detaching two faces" in history.last_error
    assert not history.undo_stack and not history.redo_stack
    assert mesh.capture_state() == before
