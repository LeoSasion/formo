# SPDX-License-Identifier: GPL-3.0-or-later
"""Coverage of indexed edit triangles must map back to the owning face."""
import numpy as np
import pytest

from core import _native


def packed(rows, kind):
    return np.array(rows, dtype=kind).reshape(-1, 3)


@pytest.mark.parametrize("hypot", ["msvc", "libstdc++", "libc++", None])
def test_indexed_owners_preserve_slivers_empty_faces_and_query_order(hypot):
    core = _native.require()
    points = packed([(0, 0, 0), (1, 0, 0), (0, 1, 0), (1, 1, 0)], np.float32)
    triangles = packed([(0, 0, 1), (0, 1, 2), (3, 2, 1), (2, 0, 1)], np.uint32)
    counts = np.array([0, 2, 0, 1, 1, 0], np.uintp)
    probes = [.2, .2, 0., .5, .5, 0., .75, .75, 0., 5., 0., 0.]
    assert core.covering_faces(points, triangles, counts, probes, hypot) == ([1, 1, 3, -1], [])
    assert core.covering_faces(points, triangles, counts, [], hypot) == ([], [])
    assert core.covering_faces(points, triangles[:0], counts[:1], probes, hypot) == ([-1] * 4, [])

    # Cross the parallel-query boundary. Repeated and overlapping triangles
    # can only win if they appeared before the others in the input.
    large = np.tile(triangles, (512, 1))
    counts = np.tile(counts, 512)
    probes *= 200
    owners = np.repeat(np.arange(len(counts)), counts.astype(np.intp)).tolist()
    old = core.covering_triangles(points[large].ravel().tolist(), probes, hypot)
    expected = [owners[i] if i >= 0 else -1 for i in old]
    assert expected == [1, 1, 3, -1] * 200
    assert core.covering_faces(points, large, counts, probes, hypot) == (expected, [])


def test_bad_index_buffers_are_rejected_before_query():
    owners = _native.require().covering_faces
    p = packed([(0, 0, 0), (1, 0, 0), (0, 1, 0)], np.float32)
    i = packed([(0, 1, 2), (1, 2, 0)], np.uint32)
    counts = np.array([1, 1], np.uintp)
    for points, indices, sizes, probes in [
        (p, i, counts, [.1, .2]),
        (p, i[:, :2].copy(), counts, []),
        (p[:, :2].copy(), i, counts, []),
        (p, i, counts[:1], []),
        (p, i, np.array([2, np.iinfo(np.uintp).max, 1], np.uintp), []),
        (p[:2], i, counts, []),
        (p, np.asfortranarray(i), counts, []),
        (p[::-1], i, counts, []),
        (p, i, counts[::-1], []),
        (np.ndarray(p.shape, p.dtype, bytearray(p.nbytes + 1), 1), i, counts, []),
    ]:
        with pytest.raises(ValueError):
            owners(points, indices, sizes, probes, "msvc")
    with pytest.raises(ValueError, match="unknown hypot"):
        owners(p, i, counts, [], "test")


@pytest.mark.parametrize("normal", [(0, 0, 1), (1, 0, 0), (2, -3, 1)])
@pytest.mark.parametrize("calibrated", [True, False])
def test_region_ownership_matches_individual_qt_probes(monkeypatch, normal, calibrated):
    from PySide6.QtGui import QVector3D as V
    from core.history import _covering_faces, _plane_owners
    from core.mesh import Face, Vertex
    from core.triangulate import _newell, plane_axes, triangulate

    if not calibrated:
        monkeypatch.setattr(_native, "qt_hypot", lambda **kwargs: None)
    n = V(*normal).normalized()
    u, v = plane_axes(n)

    def ring(points):
        return [u * x + v * y for x, y in points]

    def face(points):
        return Face([Vertex(p) for p in points])

    box = ring([(0, 0), (3, 0), (3, 3), (0, 3)])
    hole = ring([(1, 1), (1, 2), (2, 2), (2, 1)])
    left, right = face([box[0], box[2], box[3]]), face(box[:3])
    faces = [face(box[:2]), left, right, face(box[::-1])]
    regions = [
        (box, []), (box[::-1], []), (box, [hole]), (box, [hole[:2], hole]),
        (ring([(0, 0), (.0001, .00001), (2, 0), (2, 3), (1, 1), (0, 2)]), []),
        (box[:2], []), ([], []), (ring([(4, 0), (5, 0), (4, 1)]), []),
    ]
    expected = []
    old = [(f.triangulate(), f) for f in faces]
    for outer, holes in regions:
        triangles = triangulate(outer, holes, n)
        if not triangles:
            expected.append(None)
            continue
        a, b, c = max(triangles, key=lambda t: V.crossProduct(
            t[1] - t[0], t[2] - t[0]).lengthSquared())
        match, = _covering_faces(old, [(a + b + c) / 3.0])
        expected.append(None if match is None else match[1])
    matches = list(_plane_owners(faces, regions, normal=n))
    assert [owner for owner, _ in matches] == expected
    for (owner, reverse), (outer, _) in zip(matches, regions, strict=True):
        assert reverse == (owner is not None and V.dotProduct(_newell(outer), owner.normal()) < 0)
    assert list(_plane_owners([], regions, normal=n)) == [(None, False)] * len(regions)
    assert list(_plane_owners(faces, [], normal=n)) == []
    if normal == (0, 0, 1):
        assert expected[0] is right and expected[1] is left
        assert expected[-3:] == [None] * 3



def test_rebuilt_region_accumulates_one_qt_vector_per_edge():
    # The old Face itself uses double accumulation, returning +Z before
    # normalization here. The rebuilt loop deliberately rounds each term.
    native = _native.require()
    points = np.empty((0, 3), np.float32)
    indices = np.empty((0, 3), np.uint32)
    counts = np.empty(0, np.uintp)
    regions = [([(0, 0, 0), (1, y, 0), (0, 1, 0)], []) for y in (16777216., 16777217.)]
    hits, areas = native.covering_faces(points, indices, counts, regions, "msvc",
                                        axes=((1, 0, 0), (0, 1, 0)))
    assert hits == [-1, -1]
    assert areas == [[0., 0., 0.], [0., 0., 0.]]
