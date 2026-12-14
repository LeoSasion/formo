# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""The bulk mesh builders (Mesh.bulk_weld / add_faces_welded) must produce
exactly what the sequential add_face path produces — same vertices (welds
included), same edge order/orientation/incidence, same faces and attrs.
The import and .igz-load fast paths depend on this equivalence."""
import random

import numpy as np
import pytest
from PySide6.QtGui import QVector3D

from core.mesh import Mesh, Vertex


def test_bulk_weld_owns_positions_and_rounds_after_promotion():
    p = QVector3D(2, 3, 4)
    existing = Vertex(p)
    p.setX(99)
    assert existing.position.toTuple() == (2, 3, 4)
    # Multiplying in f32 instead can hit a spurious half-integer.
    positions = np.array([[0.00015, -0.00015, -0.0], [10.00015, 8, 9]],
                         dtype=np.float32)
    expected = [tuple(round(float(x) * 10000) for x in row) for row in positions]
    assert expected != [tuple(row) for row in np.rint(positions * np.float32(10000))]
    before = positions.tobytes()
    mesh = Mesh()
    vertices, ids = mesh.bulk_weld(positions)
    assert list(mesh._registry) == expected
    assert ids.tolist() == [0, 1]
    assert positions.tobytes() == before
    positions[:] = 0
    assert np.asarray([v.position.toTuple() for v in vertices],
                      dtype=np.float32).tobytes() == before


def _gen_faces(n, seed):
    """A grid of quads with sub-weld-tolerance jitter (some corners cross
    key-cell boundaries — the hard welding cases), plus a face with a hole
    and a degenerate sliver whose corners weld to one vertex."""
    rng = random.Random(seed)
    faces = []
    for i in range(n):
        x, y = (i % 10) * 1.0, (i // 10) * 1.0
        quad = [(x, y, 0.0), (x + 1, y, 0.0), (x + 1, y + 1, 0.0),
                (x, y + 1, 0.0)]
        quad = [(px + rng.uniform(-9e-5, 9e-5), py + rng.uniform(-9e-5, 9e-5),
                 pz + rng.uniform(-9e-5, 9e-5)) for px, py, pz in quad]
        faces.append((quad, [], {"color": [0.5, 0.2, 0.1]}
                      if i % 3 == 0 else None))
    faces.append(([(20, 0, 0), (24, 0, 0), (24, 4, 0), (20, 4, 0)],
                  [[(21, 1, 0), (22, 1, 0), (22, 2, 0), (21, 2, 0)]],
                  {"mat": "X"}))
    faces.append(([(30, 0, 0), (30 + 1e-6, 0, 0), (30, 1e-6, 0)], [], None))
    return faces


def _build_sequential(faces):
    mesh = Mesh()
    for outer, holes, attrs in faces:
        f = mesh.add_face([QVector3D(*p) for p in outer],
                          [[QVector3D(*p) for p in h] for h in holes] or None)
        if attrs:
            f.attrs.update(attrs)
    return mesh


def _build_bulk(faces):
    mesh = Mesh()
    flat, ring_sizes, ring_counts, attrs_list = [], [], [], []
    for outer, holes, attrs in faces:
        rings = [outer] + list(holes)
        ring_counts.append(len(rings))
        for r in rings:
            ring_sizes.append(len(r))
            flat.extend(r)
        attrs_list.append(attrs)
    mesh.add_faces_bulk(np.array(flat, dtype=np.float64),
                        ring_sizes, ring_counts, attrs_list)
    return mesh


def _fingerprint(mesh):
    def pk(p):
        return (p.x(), p.y(), p.z())

    fidx = {id(f): i for i, f in enumerate(mesh.faces)}
    return {
        "verts": [pk(v.position) for v in mesh.vertices],
        "faces": [([pk(v.position) for v in f.loop],
                   [[pk(v.position) for v in h] for h in f.hole_loops],
                   sorted(f.attrs.items(), key=str)) for f in mesh.faces],
        "edges": [(pk(e.v0.position), pk(e.v1.position), e.soft, e.curve,
                   [fidx[id(x)] for x in e.faces]) for e in mesh.edges],
    }


@pytest.mark.parametrize("seed", range(8))
def test_bulk_faces_match_sequential(seed):
    faces = _gen_faces(120, seed)
    seq = _fingerprint(_build_sequential(faces))
    blk = _fingerprint(_build_bulk(faces))
    # Vertex creation ORDER may differ (non-candidate cells build first);
    # the welded SET, and everything faces/edges reference, must not.
    assert sorted(seq.pop("verts")) == sorted(blk.pop("verts"))
    assert seq == blk


def test_bulk_edges_dedup_flags_and_degenerates():
    mesh = Mesh()
    pos = np.array([(0, 0, 0), (1, 0, 0),          # edge A
                    (1, 0, 0), (0, 0, 0),          # duplicate, reversed
                    (2, 0, 0), (2 + 1e-6, 0, 0)],  # degenerate: welds shut
                   dtype=np.float64)
    vobjs, ids = mesh.bulk_weld(pos)
    flags = [(True, 7, None), (False, None, "L1"), (False, None, None)]
    mesh.add_edges_welded(vobjs, ids[0::2], ids[1::2], flags)
    assert len(mesh.edges) == 1                    # dedup + degenerate skip
    e = mesh.edges[0]
    assert e.soft is True and e.curve == 7 and e.layer == "L1"


def test_bulk_weld_reuses_preexisting_vertices():
    mesh = Mesh()
    v0 = mesh.vertex(QVector3D(0.0, 0.0, 0.0))
    vobjs, ids = mesh.bulk_weld(np.array([(0.0, 0.0, 0.0), (5.0, 0.0, 0.0)]))
    assert vobjs[ids[0]] is v0
    assert len(mesh.vertices) == 2


def _reference_bulk_weld(mesh, points):
    """Scalar oracle: isolated cells first, then candidate points in order."""
    from core.mesh import _key

    points = [QVector3D(*p) for p in np.asarray(points, dtype=np.float32).tolist()]
    keys = [_key(p) for p in points]
    first = {}
    for i, key in enumerate(keys):
        first.setdefault(key, i)
    cells = set(first)
    candidates = {
        key for key in cells if any(
            (key[0] + dx, key[1] + dy, key[2] + dz) in mesh._registry
            or ((dx or dy or dz)
                and (key[0] + dx, key[1] + dy, key[2] + dz) in cells)
            for dx in (-1, 0, 1) for dy in (-1, 0, 1) for dz in (-1, 0, 1))
    }
    touched, indices = [], {}

    def index(vertex):
        if vertex not in indices:
            indices[vertex] = len(touched)
            touched.append(vertex)
        return indices[vertex]

    for key, i in first.items():
        if key not in candidates:
            index(mesh.vertex(points[i]))
    ids = [index(mesh.vertex(p)) for p in points]
    return touched, np.array(ids, dtype=np.int64)


@pytest.mark.parametrize("seed", range(24))
@pytest.mark.parametrize("existing", [False, True])
def test_bulk_weld_preserves_exact_order_at_cell_boundaries(seed, existing):
    rng = np.random.default_rng(seed)
    offsets = np.array([0, 1e-6, -1e-6, 4.9e-5, 5.1e-5, 9.9e-5, 1.01e-4])
    points = rng.integers(-3, 4, size=(180, 3)) * 0.5
    points += rng.choice(offsets, size=points.shape)
    line = np.zeros((40, 3))
    line[:, 0] = np.arange(40) * 4.9e-5
    points = np.concatenate([points, line, points[:40],
                             [[-1e8, 0, 0], [1e8, 0, 0]]])
    rng.shuffle(points)
    a, b = Mesh(), Mesh()
    if existing:
        for p in points[::11]:
            a.vertex(QVector3D(*p))
            b.vertex(QVector3D(*p))
    av, ai = _reference_bulk_weld(a, points)
    bv, bi = b.bulk_weld(points)
    assert [v.position.toTuple() for v in a.vertices] == \
        [v.position.toTuple() for v in b.vertices]
    assert [v.position.toTuple() for v in av] == [v.position.toTuple() for v in bv]
    assert ai.tolist() == bi.tolist()
    assert {k: a.vertices.index(v) for k, v in a._registry.items()} == \
        {k: b.vertices.index(v) for k, v in b._registry.items()}


def test_bulk_weld_resave_matches_scalar_oracle(tmp_path, monkeypatch):
    from core import _native
    from core.scene import Scene
    from formats import igz
    from tests.test_deferred_mesh import _painted_scene
    from tests.test_igz_format3 import _canonical

    monkeypatch.setattr(_native, "wanted", lambda: False)
    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
    monkeypatch.setattr(igz, "_BULK_MIN", 1)
    source = tmp_path / "source.igz"
    igz.save_scene(_painted_scene(8, tmp_path), source)
    actual, expected = Scene(), Scene()
    igz.load_into(actual, source)
    with monkeypatch.context() as mp:
        mp.setattr(Mesh, "bulk_weld", _reference_bulk_weld)
        igz.load_into(expected, source)
    assert _canonical(actual) == _canonical(expected)
    before, after = tmp_path / "before.igz", tmp_path / "after.igz"
    igz.save_scene(expected, before)
    igz.save_scene(actual, after)
    assert before.read_bytes() == after.read_bytes()


def test_weld_candidate_padding_and_integer_overflow_fallback(monkeypatch):
    from types import SimpleNamespace
    from core.mesh import _weld_candidates

    # Sparse gaps and axis boundaries must not turn a packed carry into a
    # neighbouring cell. Compare against literal 26-neighbour membership.
    keys = np.array([[-10, 0, 0], [-9, 1, -1], [0, 0, 0], [0, 0, 1000],
                     [0, 3, 0], [1, -1000, 0], [1, -999, 1], [1000, 1, 1]])
    cells = {tuple(k) for k in keys.tolist()}
    expected = [any((x + dx, y + dy, z + dz) in cells
                    for dx in (-1, 0, 1) for dy in (-1, 0, 1) for dz in (-1, 0, 1)
                    if dx or dy or dz) for x, y, z in keys.tolist()]
    assert _weld_candidates(keys).tolist() == expected
    # Force the unbounded-integer branch without allocating millions of cells.
    monkeypatch.setattr(np, "iinfo", lambda dtype: SimpleNamespace(max=31))
    assert _weld_candidates(keys).tolist() == expected


def test_weld_candidates_accept_strided_32_bit_cell_coordinates():
    from core.mesh import _weld_candidates

    keys = np.array([[3, 99, 5, 99, 7], [4, 99, 4, 99, 6], [6, 99, 5, 99, 7]],
                    dtype=np.int32)[:, ::2]
    assert not keys.flags.c_contiguous
    assert _weld_candidates(keys).tolist() == [True, True, False]


@pytest.mark.parametrize("padding", [0, 1, 360])
def test_native_weld_cells_keep_existing_hits_and_unbounded_neighbours(padding):
    from core._native import require

    lo, hi = -(2**63), 2**63 - 1
    # First two keys cannot touch by wrapping. The third only has a
    # diagonal neighbour. The fourth has an exact hit in the registry.
    keys = np.array([(lo, 1, 0), (hi, 1, 0), (4, -3, 2), (6, 8, 9),
                     (4, -3, 2), (103, 24, -30), (102, 23, -31)], dtype=np.int64)
    registry = {(3, -4, 3): object(), (6, 8, 9): object()}
    if padding:
        registry[(2**100, 0, 0)] = object()
    registry.update({(k, 40, 50): object() for k in range(padding)})
    group = require().weld_cells
    first, inverse, mask = group(keys, registry)
    assert first.tolist() == [0, 1, 2, 3, 5, 6]
    assert inverse.tolist() == [0, 1, 2, 3, 2, 4, 5]
    np.testing.assert_array_equal(keys[first][inverse], keys)
    assert mask.tolist() == [False, False, True, True, True, True]
    registry[(lo - 1, 1, 0)] = object()
    registry[(hi + 1, 1, 0)] = object()
    assert group(keys, registry)[2].all()
    assert all(not len(a) for a in group(keys[:0], registry))


def test_native_weld_cell_array_contract():
    from core._native import require

    group = require().weld_cells
    packed = np.arange(12, dtype=np.int64).reshape(-1, 3)
    misaligned = np.frombuffer(bytearray(97), dtype="i8", offset=1).reshape(4, 3)
    for invalid in (packed[:, :2], packed[::-1], np.asfortranarray(packed), misaligned):
        with pytest.raises(ValueError, match="packed, aligned"):
            group(invalid)


@pytest.mark.parametrize("size", [0, 55])
def test_weld_cells_respect_dictionary_membership_for_noncanonical_keys(size):
    from core._native import require

    table = {(0., 0, 0): True, (1, 2): False}
    table.update({(500, x, 10): False for x in range(size)})
    keys = np.array([[0, 0, 0], [4, 5, 6]], dtype="i8")
    assert require().weld_cells(keys, table)[2].tolist() == [True, False]

def test_bulk_boundaries_keep_radial_multiplicity_across_import_batches():
    mesh = Mesh()
    v, _ = mesh.bulk_weld(np.arange(18, dtype="f8").reshape(-1, 3))
    emap = mesh.add_edges_welded(v, [2], [4], [(True, 5, "Layer", True)])
    edge = mesh.edges[0]
    ids = [4, 2, 1, 4, 2, 4, 2, 1, 0, 4, 2, 4, 3, 5]
    faces = mesh.add_faces_welded(v, ids, [3, 2, 4, 1, 4], [2, 1, 2],
                                  [{"name": "outer"}, None, {"k": 1}], emap)
    assert edge is mesh.edges[0] and (edge.v0, edge.v1) == (v[2], v[4])
    assert edge.soft and edge.hidden and edge.layer == "Layer" and edge.curve == 5
    assert edge.faces == [faces[i] for i in (0, 0, 0, 1, 2)]
    assert faces[0].hole_loops == [[v[4], v[2]]]
    assert faces[2].attrs == {"k": 1}
    assert all(e in emap.values() and e in e.v0.edges and e in e.v1.edges
               for e in mesh.edges)
    # Edges introduced by another source block need not have unique ends.
    # Reuse the first in the mesh, even when the next batch reverses ids.
    other = mesh.add_edges_welded(v, [4], [2])
    repeated = next(iter(other.values()))
    more = mesh.add_faces_welded([v[4], v[2], v[5]], [0, 1, 2], [3], [1])
    assert edge.faces[-1] is more[0]
    assert repeated.faces == []


def test_legacy_bulk_json_empty_ring_slots():
    mesh = Mesh()
    v, _ = mesh.bulk_weld(np.arange(18).reshape(-1, 3))
    faces = mesh.add_faces_welded(v, range(6), [3, 0, 3], [1, 1, 1])
    assert faces[1].loop == []
    assert [(v.index(e.v0), v.index(e.v1)) for e in mesh.edges] == [
        (0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 3)]
    with pytest.raises(IndexError, match="index 3 is out of bounds"):
        mesh.add_faces_welded(v, range(3), [3, 0], [1, 1])
    with pytest.raises(IndexError, match="index -1 is out of bounds"):
        mesh.add_faces_welded(v, [], [0], [1])


def test_welded_boundary_contract_and_unaligned_indices():
    from core._native import require
    boundary = require().welded_boundaries

    def i64(data):
        return np.asarray(data, dtype="i8")

    pairs, offsets, uses = boundary(0, i64([]), i64([]), i64([]))
    assert pairs.shape == (0, 2) and offsets.tolist() == [0] and not len(uses)
    with pytest.raises(ValueError, match="vertex index"):
        boundary(2, i64([1, 2]), i64([2]), i64([1]))
    with pytest.raises(ValueError, match="ring sizes"):
        boundary(2, i64([0]), i64([1, 2**63 - 1]), i64([2]))
    with pytest.raises(ValueError, match="ring counts"):
        boundary(2, i64([0]), i64([1]), i64([0]))
    # A large, virtual vertex table exercises int64 wrapping without any
    # large allocation. Preserve the original NumPy packed-key convention.
    pairs, offsets, uses = boundary(
        2**32 + 1, i64([0, 2**32 - 1, 2**32]), i64([3]), i64([1]))
    assert pairs.tolist() == [[0, 2**32 - 1], [2**32, 0]]
    assert offsets.tolist() == [0, 2, 3] and uses.tolist() == [0, 0, 0]
    mesh = Mesh()
    v, _ = mesh.bulk_weld(np.arange(9).reshape(-1, 3))
    packed = np.frombuffer(b"x" + i64([1, 0, 2]).tobytes(), offset=1, dtype="i8")
    assert not packed.flags.aligned
    face, = mesh.add_faces_welded(v, packed, [3], [1])
    assert face.loop == [v[1], v[0], v[2]]


def test_batch_incidence_matches_order_on_a_fresh_mesh():
    mesh = Mesh()
    faces, offsets, uses = mesh.add_faces_welded([], [], [], [], with_incidence=True)
    assert faces == [] and offsets.tolist() == [0] and not uses.size
    v, _ = mesh.bulk_weld(np.arange(15).reshape(-1, 3))
    faces, offsets, uses = mesh.add_faces_welded(
        v, [2, 0, 1, 0, 2, 4, 2, 0, 3, 3, 3, 4], [3, 3, 3, 3], [1] * 4,
        with_incidence=True)
    assert len(offsets) == len(mesh.edges) + 1
    assert len(uses) == 12
    for edge, first, end in zip(mesh.edges, offsets, offsets[1:]):
        assert [faces[i] for i in uses[first:end]] == edge.faces


@pytest.mark.parametrize("preexisting", [False, True])
def test_bulk_coordinates_are_resolved_positions_including_old_vertices(preexisting):
    mesh = Mesh()
    vertices, ids, table = mesh.bulk_weld([], with_positions=True)
    assert vertices == [] and ids.size == 0 and table.shape == (0, 3)
    points = np.array([[0.000049, 0., 0.], [0.000051, 0., 0.],
                       [1., -0., 0.], [2., 0., 0.], [1.000002, 0., 0.],
                       [0.000189, 0., 0.]])
    if preexisting:
        mesh.vertex(QVector3D(.000048, 0., 0.))
    vertices, ids, table = mesh.bulk_weld(points, with_positions=True)
    actual = np.asarray([v.position.toTuple() for v in vertices], dtype=np.float32)
    assert table.flags.c_contiguous
    assert table.dtype == np.float32 and table.tobytes() == actual.tobytes()
    assert ids[0] == ids[1] and ids[2] == ids[4]
    if preexisting:
        assert vertices[ids[0]] is mesh.vertices[0]


def test_ordered_batch_interleaves_weld_candidates_and_existing_vertices():
    left, right = Mesh(), Mesh()
    for mesh in (left, right):
        mesh.add_edge(QVector3D(0., 0., 0.), QVector3D(1., 0., 0.)).soft = True
    points = np.array([[.000051, 0., 0.], [2., 0., 0.], [2.000051, 0., 0.],
                       [5., 1., 0.], [3.000049, 0., 0.], [3.000051, 0., 0.],
                       [1., 0., 0.], [6., 0., 1.], [0., 0., 0.]])
    attrs = [{"n": i} for i in range(3)]
    for i, ring in enumerate(points.reshape(-1, 3, 3)):
        left.add_face([QVector3D(*xyz) for xyz in ring]).attrs.update(attrs[i])
    old = right.edges[0]
    assert right.add_ordered_faces(points, [3] * 3, [1] * 3, attrs)
    assert right.edges[0] is old and old.soft
    assert left._mut_serial == right._mut_serial
    assert list(left._registry) == list(right._registry)
    assert [v.position.toTuple() for v in left.vertices] == [
        v.position.toTuple() for v in right.vertices]
    for a, b in zip(left.faces, right.faces, strict=True):
        assert a.vertices == b.vertices and a.attrs == b.attrs
    for a, b in zip(left.edges, right.edges, strict=True):
        assert (a.a, a.b) == (b.a, b.b)
        assert [left.faces.index(f) for f in a.faces] == [
            right.faces.index(f) for f in b.faces]


def test_ordered_face_grid_limits_do_not_mutate_input_mesh():
    mesh = Mesh()
    old = mesh.vertex(QVector3D(5., 2., 0.))
    serial = mesh._mut_serial
    assert mesh.add_ordered_faces([], [], [], [])
    for x in (float("nan"), float("inf"), -1e16, 1e16):
        assert not mesh.add_ordered_faces(
            [[1., 0., 0.], [0., 0., 0.], [x, 1., 0.]], [3], [1], [{}])
        assert mesh.vertices == [old] and mesh._mut_serial == serial
        assert not mesh.edges and not mesh.faces


def test_ordered_fresh_plan_keeps_corner_order_and_repeated_incidence():
    from core._native import require

    # Neighbour probe seen before the cell is claimed, two faces sharing
    # an edge, a hole and a collapsed segment in a third face.
    rows = [(-4e-5, -0., 0.), (2., 0., 0.), (0., 2., 0.),
            (.25, .25, 0.), (.25, .5, 0.), (.5, .25, 0.),
            (5.1e-5, 0., 0.), (0., 2., 0.), (-2., 0., 0.),
            (14.9e-5, 0., 0.), (5.1e-5, 0., 0.), (2., 0., 0.)]
    actual, expected = Mesh(), Mesh()
    attrs = [{"name": "Panel"}, None, {"side": 2}]
    q = [QVector3D(*p) for p in rows]
    expected.add_face(q[:3], [q[3:6]]).attrs.update(attrs[0])
    expected.add_face(q[6:9])
    expected.add_face(q[9:]).attrs.update(attrs[-1])
    assert actual.add_ordered_faces(rows, [3] * 4, [2, 1, 1], attrs)
    assert actual._mut_serial == expected._mut_serial
    assert list(actual._registry) == list(expected._registry)
    assert list(actual._registry.values()) == actual.vertices
    assert np.signbit(actual.vertices[0].position.y())
    for v, w in zip(actual.vertices, expected.vertices, strict=True):
        assert v.position == w.position and len(v.edges) == len(w.edges)
    for e, f in zip(actual.edges, expected.edges, strict=True):
        assert (e.a, e.b) == (f.a, f.b)
        assert [actual.faces.index(x) for x in e.faces] == [
            expected.faces.index(x) for x in f.faces]
    for f, g in zip(actual.faces, expected.faces, strict=True):
        assert f.vertices == g.vertices and f.holes == g.holes and f.attrs == g.attrs

    plan = require().ordered_region_plan
    for x in (float("nan"), float("inf"), -1e16, 1e16):
        assert plan([(x, 0., 0.)], [1], [1], 1e4, 1e-8) is None
    for sizes, counts in (([1], [0]), ([0], [1]), ([4], [1]), ([3], [2]),
                          ([3, 2**63 - 1], [2]), ([3], [2**63 - 1])):
        with pytest.raises(ValueError):
            plan(rows[:3], sizes, counts, 1e4, 1e-8)



def test_import_empty_rings_keep_face_indices_and_do_not_bridge_boundaries():
    """An empty explicit polygon must not change either adjacent closing edge."""
    mesh = Mesh()
    vertices, _ = mesh.bulk_weld(np.arange(18).reshape(-1, 3))
    faces, offsets, uses = mesh.add_faces_welded(
        vertices, range(6), [3, 0, 0, 3, 0], [2, 1, 1, 1],
        [{"i": i} for i in range(4)], with_incidence=True, preserve_empty_rings=True)
    assert [f.attrs["i"] for f in faces] == list(range(4))
    assert faces[0].hole_loops == [[]]
    assert not faces[1].loop and not faces[-1].loop
    assert offsets.tolist() == list(range(7))
    assert uses.tolist() == [0, 0, 0, 2, 2, 2]
    assert [(vertices.index(e.v0), vertices.index(e.v1)) for e in mesh.edges] == [
        (0, 1), (1, 2), (2, 0), (3, 4), (4, 5), (5, 3)]
    assert [e.faces for e in mesh.edges] == [[faces[i]] for i in uses]
    only_empty = Mesh()
    added, offsets, uses = only_empty.add_faces_welded(
        [], [], [0, 0, 0], [1, 2], preserve_empty_rings=True, with_incidence=True)
    assert len(added) == 2 and not only_empty.edges and not only_empty.vertices
    assert added[-1].hole_loops == [[]]
    assert offsets.tolist() == [0] and not len(uses)
