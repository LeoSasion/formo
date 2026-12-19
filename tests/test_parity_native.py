# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""The Rust parity rays (core.orient.ray_parity_outside, behind orientation
and the push/pull rebuild) must count exactly what the NumPy code counts:
ray by ray over random triangle soups — rays through vertices and along
edges of human-valued coordinates, masks and a skipped face — and then
whole orientation passes on random solids."""
from __future__ import annotations

import os
import random

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

import numpy as np  # noqa: E402
import pytest  # noqa: E402
from PySide6.QtGui import QVector3D  # noqa: E402

import core._native as _native  # noqa: E402
from core import orient  # noqa: E402


def test_native_triangle_packing_keeps_order_and_empty_face_ids():
    pts = np.array([[[0, 0, 0], [2, 0, 0], [0, 2, 0]]], dtype=np.float32)
    xyz = [pts, pts[:0], pts + np.array([0, 0, 1], dtype=np.float32)]
    reference = orient._pack_lists([orient._FaceTriangles(face, None) for face in xyz])
    packed = _native.require().ParityTris.from_face_triangles(xyz)
    origin = (0.5, 0.5, -1.0)
    rays = np.array([[0, 0, 1], [0, 0, -1]], dtype=np.float64)

    assert packed.crossings(origin, rays) == [2, 0]
    for skip in range(len(xyz)):
        for mask in (None, np.array([False, True])):
            assert packed.crossings(origin, rays, mask, skip) == (
                reference.rust_index().crossings(origin, rays, mask, skip))


def _soup(rng, n, grid):
    """``n`` triangles; on ``grid`` their corners sit on a 0.5 lattice, so
    rays meet shared edges and vertices exactly."""
    a, b, c, idx = [], [], [], []
    for i in range(n):
        if grid:
            p = [QVector3D(*(rng.randrange(-8, 9) * 0.5 for _ in range(3)))
                 for _ in range(3)]
        else:
            o = [rng.uniform(-5, 5) for _ in range(3)]
            p = [QVector3D(*(o[k] + rng.uniform(-2, 2) for k in range(3)))
                 for _ in range(3)]
        a.append(p[0])
        b.append(p[1])
        c.append(p[2])
        idx.append(i // 2)
    lists = {}
    for i in range(n):
        lists.setdefault(idx[i], []).append((a[i], b[i], c[i]))
    return orient._pack_lists([lists[k] for k in sorted(lists)])


def _reference_crossings(origin, rays, packed, mask=None, skip=None):
    """Brute-force Möller–Trumbore with the geometry tolerances."""
    a, e1, e2 = packed.a, packed.e1, packed.e2
    use = np.ones(len(a), dtype=bool) if mask is None else mask.copy()
    if skip is not None:
        use &= packed.face_idx != skip
    tvec = np.asarray(origin) - a[use]
    e1, e2 = e1[use], e2[use]
    q = np.cross(tvec, e1)
    distance = (e2 * q).sum(axis=1)
    counts = []
    for ray in rays:
        p = np.cross(ray, e2)
        det = (p * e1).sum(axis=1)
        live = np.abs(det) >= 1e-7
        inv = np.divide(1.0, det, out=np.zeros_like(det), where=live)
        u = (tvec * p).sum(axis=1) * inv
        v = (q * ray).sum(axis=1) * inv
        live &= (u >= -1e-7) & (u <= 1 + 1e-7) & (v >= -1e-7)
        live &= (u + v <= 1 + 1e-7) & (distance * inv > 1e-6)
        counts.append(int(live.sum()))
    return counts


def _reference_outside(origin, direction, triangles, rng, packed=None, mask=None, skip=None):
    if packed is None:
        packed = orient._pack_lists(triangles)
    n = direction.normalized()
    u, v = orient._basis(n)
    rays = [n] + [(n + u * rng.uniform(-3e-4, 3e-4)
                   + v * rng.uniform(-3e-4, 3e-4)).normalized()
                  for _ in range(6)]
    return sum(c % 2 == 0 for c in _reference_crossings(
        origin.toTuple(), [r.toTuple() for r in rays], packed, mask, skip)) >= 4


@pytest.mark.parametrize("seed", range(10))
def test_same_verdicts_as_numpy(seed):
    rng = random.Random(seed)
    grid = seed % 2 == 0
    n = rng.choice([40, 300, 2600])
    packed = _soup(rng, n, grid)
    nf = int(packed.face_idx.max()) + 1
    for q in range(60):
        if grid:
            o = QVector3D(*(rng.randrange(-8, 9) * 0.5 for _ in range(3)))
            d = QVector3D(*(rng.choice([-1, 0, 0, 1]) for _ in range(3)))
            if d.length() == 0:
                d = QVector3D(0, 0, 1)
        else:
            o = QVector3D(*(rng.uniform(-6, 6) for _ in range(3)))
            d = QVector3D(*(rng.uniform(-1, 1) for _ in range(3)))
        mask = None if q % 3 else (np.array(
            [rng.random() < 0.7 for _ in range(len(packed.a))]))
        skip = rng.randrange(nf) if q % 2 else None
        before, after = random.Random(q), random.Random(q)
        want = _reference_outside(o, d, None, before, packed, mask, skip)
        got = orient.ray_parity_outside(o, d, None, after, packed, mask, skip)
        assert got == want, (q, want, got)
        assert before.getstate() == after.getstate()


def test_qt_ray_directions_still_use_native_parity(monkeypatch):
    packed = _soup(random.Random(71), 150, True)
    mask = np.ones(300, dtype=bool)[::2]
    mask[1::3] = False
    origin, direction = QVector3D(1.5, 0.5, -2), QVector3D(1, 2, 3)
    before, after = random.Random(22), random.Random(22)
    want = _reference_outside(origin, direction, None, before, packed, mask, 2)
    monkeypatch.setattr(_native, "qt_hypot", lambda: None)
    assert orient.ray_parity_outside(origin, direction, None, after, packed, mask, 2) == want
    assert before.getstate() == after.getstate()
    assert isinstance(packed.native, _native.native.ParityTris)


def test_raw_counts_match():
    """Below the vote: the crossing counts themselves, ray by ray."""
    rng = random.Random(7)
    packed = _soup(rng, 3000, True)
    nt = _native.available().ParityTris(packed.a, packed.e1, packed.e2,
                                        packed.face_idx)
    for _ in range(200):
        o = QVector3D(*(rng.randrange(-8, 9) * 0.5 for _ in range(3)))
        # Jittered around one axis-aligned or diagonal direction, as the
        # vote casts them (the NumPy index is built for that spread).
        n = QVector3D(*(rng.choice([-1, 0, 1]) for _ in range(3)))
        if n.length() == 0:
            continue
        n = n.normalized()
        u, v = orient._basis(n)
        rays = [n] + [(n + u * rng.uniform(-3e-4, 3e-4)
                       + v * rng.uniform(-3e-4, 3e-4)).normalized()
                      for _ in range(6)]
        dirs = np.array([r.toTuple() for r in rays])
        want = _reference_crossings(o.toTuple(), dirs, packed)
        got = nt.crossings(o.toTuple(), dirs)
        assert got == want


@pytest.mark.parametrize("use_qt_frame", (False, True))
def test_face_probes_match_qt_for_convex_concave_and_holed_faces(monkeypatch, use_qt_frame):
    from core.arrangement import _point_in_polygon, plane_basis
    from core.mesh import Mesh

    if use_qt_frame:
        monkeypatch.setattr(_native, "qt_hypot", lambda: None)
    rectangle = [(0, 0), (5, 0), (5, 5), (0, 5)]
    notch = [(0, 0), (5, 0), (5, 5), (4, 5), (4, 1), (1, 1), (1, 5), (0, 5)]
    hole = [(1, 1), (1, 4), (4, 4), (4, 1)]

    def points(loop):
        return [QVector3D(x / 3 + 1, y / 3 - 2, (2 * x + y) / 6) for x, y in loop]

    for outer, holes, center_on_face in ((rectangle, [], True), (notch, [], False),
                                          (rectangle, [hole], False)):
        face = Mesh().add_face(points(outer), [points(h) for h in holes])
        n, center = face.normal(), face.centroid()
        u, v = plane_basis(n.normalized())
        loop = []
        for p in face.vertices:
            x, y, z = (p - center).toTuple()
            loop.append((x * u.x() + y * u.y() + z * u.z(),
                         x * v.x() + y * v.y() + z * v.z()))
        assert (not holes and _point_in_polygon((0, 0), loop)) == center_on_face
        tris = face.triangulate()
        if not center_on_face:
            a, b, c = max(tris, key=lambda t: QVector3D.crossProduct(
                t[1] - t[0], t[2] - t[0]).lengthSquared())
            center = (a + b + c) / 3.0
        normal, probe = orient._face_probe(face, tris)
        assert normal.toTuple() == n.toTuple()
        assert probe.toTuple() == center.toTuple()


def _solid_mesh(rng):
    """A few boxes welded into one mesh, some touching, some turned over
    at random (the job orientation does)."""
    from core.mesh import Mesh
    m = Mesh()
    for _ in range(rng.randrange(1, 5)):
        x, y, z = (rng.randrange(-3, 3) for _ in range(3))
        w, d, h = (rng.randrange(1, 4) for _ in range(3))
        P = [QVector3D(x + i * w, y + j * d, z + k * h)
             for k in (0, 1) for j in (0, 1) for i in (0, 1)]
        for quad in ((0, 2, 3, 1), (4, 5, 7, 6), (0, 1, 5, 4),
                     (2, 6, 7, 3), (0, 4, 6, 2), (1, 3, 7, 5)):
            pts = [P[i] for i in quad]
            if rng.random() < 0.4:
                pts.reverse()
            try:
                m.add_face(pts)
            except ValueError:
                pass
    return m


@pytest.mark.parametrize("seed", range(12))
def test_orient_outward_same_result(monkeypatch, seed):
    results = []
    production = orient.ray_parity_outside
    production_batch = orient._face_side_states

    def reference_batch(faces, boundary, seed, packed, comp_idx, fidx, all_tris, _cache,
                        *, batches=None):
        active = np.isin(packed.face_idx, [fidx[f] for f in boundary])
        comps = comp_idx[packed.face_idx]
        states = []
        pos = 0
        for size in batches if batches is not None else [len(faces)]:
            rng = random.Random(seed)
            for face in faces[pos:pos + size]:
                normal, point = orient._face_probe(face, all_tris[face])
                if normal.length() < 1e-9:
                    states.append(None)
                    continue
                i = fidx[face]
                kw = dict(packed=packed, mask=active & (comps == comp_idx[i]), skip=i)
                if _reference_outside(point, normal, None, rng, **kw):
                    states.append("outward")
                elif _reference_outside(point, -normal, None, rng, **kw):
                    states.append("inward")
                else:
                    states.append("interior")
            pos += size
        assert pos == len(faces)
        return states

    for use in (False, True):
        m = _solid_mesh(random.Random(seed))
        monkeypatch.setattr(orient, "ray_parity_outside",
                            production if use else _reference_outside)
        monkeypatch.setattr(orient, "_face_side_states",
                            production_batch if use else reference_batch)
        flipped = orient.orient_outward(m)
        results.append((sorted(m.faces.index(f) for f in flipped),
                        [f.interior for f in m.faces],
                        [[v.toTuple() for v in f.vertices] for f in m.faces]))
    assert results[0] == results[1]


def test_ordered_batch_preserves_the_draws_for_front_back_and_skipped_probes():
    def slab(z):
        return [(QVector3D(-4, -4, z), QVector3D(4, -4, z), QVector3D(0, 4, z))]

    packed = orient._pack_lists([[], slab(1), slab(-1), []])
    index = _native.native.OrientationTris(packed.a, packed.e1, packed.e2,
                                         packed.face_idx, [0, 0, 0, 3])
    probes = [(0, (0, 0, 0), (0, 0, 0)), (3, (0, 0, 1), (0, 0, 0)),
              (0, (0, 0, 1), (0, 0, 0)), (0, (0, 0, 1), (0, 0, 2))]
    # One front and back for the interior probe, then a front outside.
    rng = random.Random(31)
    expected = [tuple(rng.random() for _ in range(12)) for _ in range(4)]
    seen = []

    def rays(normal, draws):
        seen.append(tuple(draws))
        return orient._qt_jittered_rays(normal, draws)

    actual = index.classify(probes, np.ones(4, dtype=bool),
                            random.Random(31).randbytes(192 * len(probes)),
                            orient._JITTER, None, rays)
    assert actual == [None, "outward", "interior", "outward"]
    # The empty component also consumes its front draws, without casting rays.
    assert seen == expected[1:]


def test_rays_starting_on_and_just_off_a_face():
    """The probes of orientation sit ON a face and those of the rebuild
    1 mm off one: rays that start at, just behind or just past a triangle
    (t around the test's 1e-6 floor)."""
    rng = random.Random(11)
    packed = _soup(rng, 600, False)
    nt = _native.available().ParityTris(packed.a, packed.e1, packed.e2,
                                        packed.face_idx)
    checked = 0
    for _ in range(400):
        r = rng.randrange(len(packed.a))
        a, e1, e2 = packed.a[r], packed.e1[r], packed.e2[r]
        s, t = rng.random() * 0.5, rng.random() * 0.5
        on = a + e1 * s + e2 * t
        n = np.cross(e1, e2)
        if np.linalg.norm(n) < 1e-9:
            continue
        n = n / np.linalg.norm(n)
        back = rng.choice([0.0, 5e-7, 2e-6, 1e-4, 1e-3, -5e-7, -2e-6])
        o = on - n * back
        want = _reference_crossings(tuple(o), [n], packed)
        got = nt.crossings(tuple(o), np.array([n]))
        assert got == want, (back, want, got)
        checked += 1
    assert checked > 300


def test_shell_batches_restart_the_stream_even_after_skipped_and_back_probes():
    def slab(z):
        return [(QVector3D(-4, -4, z), QVector3D(4, -4, z), QVector3D(0, 4, z))]

    packed = orient._pack_lists([[], slab(1), slab(-1), []])
    index = _native.native.OrientationTris(packed.a, packed.e1, packed.e2,
                                          packed.face_idx, [0, 0, 0, 3])
    probes = [(0, (0, 0, 0), (0, 0, 0)), (3, (0, 0, 1), (0, 0, 0)),
              (0, (0, 0, 1), (0, 0, 0)), (0, (0, 0, 1), (0, 0, 2))]
    active = np.ones(4, dtype=bool)
    words = random.Random(31).randbytes(192 * 4)
    calls = []

    def rays(normal, draws):
        calls.append(tuple(draws))
        return orient._qt_jittered_rays(normal, draws)

    one = index.classify(probes, active, words, orient._JITTER, None, rays)
    draws = list(calls)
    calls.clear()
    result = index.classify(probes + probes, active, words, orient._JITTER, None,
                            rays, batches=[4, 0, 4])
    assert result == one * 2 == [None, "outward", "interior", "outward"] * 2
    assert calls == draws * 2
    for sizes in ([3], [4, 1], [2, 2], [2**63, 2**63]):
        with pytest.raises((ValueError, OverflowError)):
            index.classify(probes, active, words, orient._JITTER, None, rays, batches=sizes)


def test_eighteen_shells_use_one_native_query(monkeypatch):
    from core.mesh import Mesh
    mesh = Mesh()
    turned = []
    for i in range(18):
        sites = [QVector3D(x + i * 3, y, z) for z in (0, 1)
                 for x, y in ((0, 0), (1, 0), (1, 1), (0, 1))]
        for indices in [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4),
                        (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)]:
            loop = [sites[k] for k in indices]
            face = mesh.add_face(loop[::-1] if i % 2 else loop)
            if i % 2:
                turned.append(face)
    seen = []
    batch = orient._face_side_states

    def capture(faces, *args, **kwargs):
        seen.append(kwargs.get("batches"))
        return batch(faces, *args, **kwargs)

    monkeypatch.setattr(orient, "_face_side_states", capture)
    assert orient.orient_outward(mesh) == turned
    assert seen == [[6] * 18]


def test_orientation_draws_preserve_every_bit_and_reject_short_or_long_blocks():
    packed = orient._pack_lists([[], [
        (QVector3D(-4, -4, 1), QVector3D(4, -4, 1), QVector3D(0, 4, 1)),
    ]])
    index = _native.native.OrientationTris(
        packed.a, packed.e1, packed.e2, packed.face_idx, [0, 0])
    probes = [(0, (0, 0, 1), (0, 0, 2))]
    active = np.ones(2, dtype=bool)
    calls = []

    def rays(normal, draws):
        calls.append(tuple(draws))
        return orient._qt_jittered_rays(normal, draws)

    for seed in (0, 1, 2**64 - 1, 2**153 + 3):
        rng = random.Random(seed)
        expected = [tuple(rng.random() for _ in range(12))]
        words = random.Random(seed).randbytes(192)
        calls.clear()
        assert index.classify(probes, active, words, orient._JITTER, None, rays) == ["outward"]
        assert calls == expected
    # A lone set bit belongs to one of the 27 retained or five discarded
    # bits of the first word, or the 26 retained or six discarded of the next.
    for bit in range(64):
        words = (1 << bit).to_bytes(8, "little") * 24
        if bit < 32:
            value = 0.0 if bit < 5 else 2.0 ** (bit - 32)
        else:
            value = 0.0 if bit < 38 else 2.0 ** (bit - 91)
        calls.clear()
        assert index.classify(probes, active, words, orient._JITTER, None, rays) == ["outward"]
        assert calls == [(value,) * 12]
    calls.clear()
    for size in (0, 95, 96, 191, 193, 384):
        with pytest.raises(ValueError, match="invalid orientation probes, mask or random stream"):
            index.classify(probes, active, bytes(size), orient._JITTER, None, rays)
    assert calls == []
