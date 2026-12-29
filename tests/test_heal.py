# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Heal: drop a redundant 'mother' face left overlapping its own subdivisions."""
from __future__ import annotations

import pytest
from PySide6.QtGui import QVector3D

from core.mesh import Mesh
from core.topology import heal_overlapping_faces


def V(x: float, y: float, z: float = 0.0) -> QVector3D:
    return QVector3D(float(x), float(y), float(z))


@pytest.mark.parametrize("qt_lengths", [False, True])
def test_batched_heal_geometry_matches_face_geometry(monkeypatch, qt_lengths):
    import numpy as np

    from core import _native
    from core.mesh import Face, Vertex
    from core.topology import _heal_geometry

    outer = [V(1, 2, 4), V(4, 2, 7), V(4, 5, 8), V(1, 5, 5)]
    thin = [V(0, 0), V(1e-4, 0), V(0, 2e-5)]
    collinear = [V(-2, 0), V(-1, 0), V(1, 0)]
    faces = [Face([Vertex(p) for p in loop])
             for loop in (outer, list(reversed(outer)), thin, collinear, outer[:2])]
    faces[0].hole_loops.append([Vertex(p) for p in (V(-8, -8), V(-9, -8), V(-9, -9))])
    if qt_lengths:
        monkeypatch.setattr(_native, "qt_hypot", lambda: None)
    normals, areas, lower, upper, loops = _heal_geometry(faces)
    assert normals.tolist() == [list(f.normal().toTuple()) for f in faces]
    assert areas.tolist() == [f.area() for f in faces]
    assert loops == [tuple(p.toTuple() for p in f.vertices) for f in faces]
    for lo, hi, loop in zip(lower, upper, loops, strict=True):
        assert np.array_equal(lo, np.min(loop, axis=0))
        assert np.array_equal(hi, np.max(loop, axis=0))


def test_heal_removes_mother_covered_by_inset_subdivisions():
    # The planta bug: a big slab left on top of the inset rooms drawn inside it.
    m = Mesh()
    m.add_face([V(0, 0), V(8, 0), V(8, 8), V(0, 8)])               # big slab (64)
    m.add_face([V(0.2, 0.2), V(3.8, 0.2), V(3.8, 7.8), V(0.2, 7.8)])  # room (~27)
    m.add_face([V(4.2, 0.2), V(7.8, 0.2), V(7.8, 7.8), V(4.2, 7.8)])  # room (~27)
    removed = heal_overlapping_faces(m)
    assert len(removed) == 1                # only the big slab
    assert len(m.faces) == 2                # the two rooms stay
    assert all(f.area() < 30 for f in m.faces)


def test_heal_keeps_a_face_with_a_small_island_inside():
    # A big face with a small square inside it is NOT a redundant mother (4% «
    # 50%). Isolate the mother rule with partial=False (the flat partial pass
    # would treat the island as an overlap and remove it — covered elsewhere).
    m = Mesh()
    m.add_face([V(0, 0), V(10, 0), V(10, 10), V(0, 10)])   # big (100)
    m.add_face([V(4, 4), V(6, 4), V(6, 6), V(4, 6)])       # small island (4%)
    removed = heal_overlapping_faces(m, partial=False)
    assert removed == []
    assert len(m.faces) == 2


def test_heal_no_op_on_clean_subdivision():
    # A cleanly split face (two halves sharing a chord) has no overlap to heal.
    m = Mesh()
    m.add_face([V(0, 0), V(4, 0), V(4, 4), V(0, 4)])
    m.add_face([V(4, 0), V(8, 0), V(8, 4), V(4, 4)])
    assert heal_overlapping_faces(m) == []


def test_heal_dedupes_nested_holes_keeps_the_ring():
    # The planta2 bug: a wall ring whose interior was subdivided accumulated
    # overlapping holes (a hole inside a hole). Heal keeps the outermost hole and
    # the ring itself — it must NOT delete the ring or leave nested holes.
    m = Mesh()
    outer = [V(0, 0), V(10, 0), V(10, 10), V(0, 10)]
    big_hole = [V(2, 2), V(8, 2), V(8, 8), V(2, 8)]          # the real interior
    nested = [V(3, 3), V(7, 3), V(7, 5), V(3, 5)]            # strictly inside it
    m.add_face(list(outer), [list(big_hole), list(nested)])  # ring, 2 holes
    m.add_face(list(big_hole))                               # fills the interior
    removed = heal_overlapping_faces(m)
    assert removed == []                                     # ring kept
    ring = next(f for f in m.faces if f.holes)
    assert ring.holes == [big_hole]
    assert len(m.faces) == 2


def test_heal_keeps_a_hole_that_shares_edges_with_a_larger_hole():
    # Shared boundaries carry subdivision vertices. Only strictly nested
    # holes can be discarded by the legacy file repair path.
    m = Mesh()
    outer = [V(0, 0), V(10, 0), V(10, 10), V(0, 10)]
    big = [V(2, 2), V(8, 2), V(8, 8), V(2, 8)]
    touching = [V(2, 2), V(8, 2), V(8, 5), V(2, 5)]
    m.add_face(list(outer), [list(big), list(touching)])
    m.add_face(list(big))
    assert heal_overlapping_faces(m) == []
    assert len(m.faces) == 2
    ring = next(f for f in m.faces if f.holes)
    assert len(ring.holes) == 2
    assert touching in ring.holes
    assert any(all(p in hole for p in big + touching) for hole in ring.holes)


def test_heal_keeps_a_legit_ring_with_an_inner_face():
    # A face with one hole, filled by an inner face (an offset wall + room), is
    # valid: the inner only fills the hole, so the ring is not "covered".
    m = Mesh()
    m.add_face([V(1, 1), V(3, 1), V(3, 3), V(1, 3)])                 # inner room
    m.add_face([V(0, 0), V(4, 0), V(4, 4), V(0, 4)],
               [[V(1, 1), V(3, 1), V(3, 3), V(1, 3)]])               # ring
    assert heal_overlapping_faces(m) == []
    assert any(f.holes for f in m.faces)                            # ring intact


def test_heal_flips_a_reversed_face():
    # A face auto-faced with reversed winding (normal pointing the wrong way)
    # would push into the model. Heal flips it to match its coplanar neighbours.
    m = Mesh()
    m.add_face([V(0, 0), V(10, 0), V(10, 10), V(0, 10)])     # big, +Z
    # a small strip wound clockwise -> normal -Z (reversed)
    m.add_face([V(2, 2), V(2, 4), V(4, 4), V(4, 2)])
    normals_before = sorted(round(f.normal().z(), 1) for f in m.faces)
    assert normals_before == [-1.0, 1.0]
    heal_overlapping_faces(m)
    assert all(f.normal().z() > 0 for f in m.faces)          # both face +Z now


def _solid_overlap(m):
    from core.topology import _faces_coplanar, _point_in_face_solid
    import itertools
    n = 0
    for a, b in itertools.combinations(m.faces, 2):
        if not _faces_coplanar(a.normal(), b.normal()):
            continue
        if a.area() > b.area() and _point_in_face_solid(a, b.centroid()):
            n += 1
        if b.area() > a.area() and _point_in_face_solid(b, a.centroid()):
            n += 1
    return n


def test_partial_overlap_resolved_by_holing_on_flat_off_in_3d():
    # A sliver in a bigger face's solid (the door piece over the wall). On a flat
    # plan it's resolved by punching a hole in the bigger face — the sliver stays
    # as its own selectable face, no overlap. In 3D the pass is gated off.
    flat = Mesh()
    flat.add_face([V(0, 0), V(10, 0), V(10, 10), V(0, 10)])
    flat.add_face([V(2, 2), V(4, 2), V(4, 4), V(2, 4)])      # the door piece
    assert _solid_overlap(flat) == 1
    heal_overlapping_faces(flat)
    assert len(flat.faces) == 2                              # both faces kept
    assert _solid_overlap(flat) == 0                         # no longer overlapping
    assert any(f.holes for f in flat.faces)                 # big face gained a hole
    assert any(not f.holes and abs(f.area() - 4.0) < 0.1 for f in flat.faces)

    d3 = Mesh()
    d3.add_face([V(0, 0), V(10, 0), V(10, 10), V(0, 10)])
    d3.add_face([V(2, 2), V(4, 2), V(4, 4), V(2, 4)])
    d3.add_face([V(0, 0, 3), V(1, 0, 3), V(1, 1, 3), V(0, 1, 3)])  # 3D
    heal_overlapping_faces(d3)
    assert not any(f.holes for f in d3.faces)               # not flat -> untouched


def test_heal_skips_import_scale_meshes():
    # The overlap heal is O(F^2) in its mother-face pass: after exploding a
    # 9k-face import, ONE Delete took >120 s (piscina.igz user report).
    # Above the cap it must return immediately and touch nothing.
    import time
    from core import topology
    from core.mesh import Mesh
    from PySide6.QtGui import QVector3D as V
    m = Mesh()
    m.add_face([V(0, 0, 0), V(1, 0, 0), V(1, 1, 0), V(0, 1, 0)])
    real_faces = list(m.faces)
    m.faces.extend(real_faces * topology._HEAL_FACE_CAP)  # fake the count
    t0 = time.time()
    assert topology.heal_overlapping_faces(m) == []
    assert time.time() - t0 < 0.05
    m.faces[:] = real_faces


def test_spatial_heal_partners_match_the_numpy_blocks():
    import numpy as np
    from core import topology

    rng = np.random.default_rng(74)
    normals = rng.normal(size=(530, 3))
    normals /= np.linalg.norm(normals, axis=1)[:, None]
    lower = rng.uniform(-2.0, 2.0, size=(530, 3))
    size = rng.uniform(0.1, 1.0, size=(530, 3))
    upper = lower + size
    areas = size[:, 0] * size[:, 1]
    # A containing plane in the second block, with antiparallel, threshold
    # and just-outside-padding candidates earlier in the first block.
    lower[-1], upper[-1], areas[-1] = (-1, -1, 0), (1, 1, 0), 4
    normals[-1] = (0, 0, 1)
    lower[:4] = (0, 0, 0)
    upper[:4] = (0.75, 0.75, 0)
    upper[0, 0] = 1 + topology._BOX_PAD
    upper[1, 0] = np.nextafter(upper[0, 0], np.inf)
    normals[:2] = (0, 0, -1)
    normals[2] = (np.sqrt(1 - 0.999**2), 0, 0.999)
    normals[3] = (0, 0, 1)
    areas[:4] = 0.5

    expected = {}
    for start in range(0, len(areas), 512):
        rows = slice(start, start + 512)
        ii, jj = np.nonzero((np.abs(normals[rows] @ normals.T) > 0.999)
                            & (areas[None, :] < areas[rows, None]))
        for i, j in zip(ii + start, jj):
            if ((lower[j] >= lower[i] - topology._BOX_PAD).all()
                    and (upper[j] <= upper[i] + topology._BOX_PAD).all()):
                expected.setdefault(i, []).append(j)
    pairs = topology._heal_partners(normals, areas, lower, upper)
    actual = {i: row.tolist() for i, row in pairs.items()}
    assert actual == expected
    assert actual[529] == [0, 3]
