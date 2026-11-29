# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Stitch on big triangulated imports: a long edge run past by a chain of
vertices (a stair stringer beside its treads) is split at all of them in one
go, and a coplanar region that cannot merge is not rebuilt per face."""
from __future__ import annotations

import time

from PySide6.QtGui import QVector3D

from core.history import run_stitch
from core.mesh import Mesh
from core.topology import _key, sweep_tjunctions


def _comb(n, drift=0.0):
    """One long face (the stringer) under n small faces (the treads) whose
    bottom corners lie on its top edge. ``drift`` bends that chain by a
    fraction of the weld tolerance per step: each split then brings the next
    vertex within reach, the case that used to cost one round per vertex."""
    m = Mesh()
    L = float(n)
    m.add_face([QVector3D(0, 0, -1), QVector3D(L, 0, -1),
                QVector3D(L, 0, 0), QVector3D(0, 0, 0)])
    bump = lambda i: drift * min(i, n - i)   # noqa: E731
    for i in range(n):
        a, b = float(i), float(i + 1)
        m.add_face([QVector3D(a, 0, bump(i)), QVector3D(b, 0, bump(i + 1)),
                    QVector3D(b, 0, 1), QVector3D(a, 0, 1)])
    return m


def _stringer(m):
    return max(m.faces, key=lambda f: len(f.loop))


def test_a_chain_of_t_junctions_splits_in_one_sweep():
    m = _comb(400)
    t = time.perf_counter()
    sweep_tjunctions(m)
    assert time.perf_counter() - t < 5.0
    assert len(_stringer(m).loop) == 4 + 399     # every tread corner sewn in


def test_a_slightly_bent_chain_is_sewn_too():
    from core.mesh import _STITCH_TOL
    m = _comb(200, drift=_STITCH_TOL * 0.004)
    sweep_tjunctions(m)
    assert len(_stringer(m).loop) == 4 + 199


def test_stitching_the_comb_merges_the_treads_with_the_stringer():
    m = _comb(100)
    seed = {_key(v.position) for v in m.vertices}
    t = time.perf_counter()
    run_stitch(m, seed, set(m.faces), coplanar_merge=True)
    assert time.perf_counter() - t < 10.0
    assert len(m.faces) == 1                     # one flat plate again


def test_rust_chain_matches_the_strict_projection_and_tie_order():
    import numpy as np
    from core._native import native
    from core.mesh import _STITCH_TOL as tol

    probe = np.array([[1e16, -1e16, 1], [1e16, 1, -1e16], [1, 1e16, -1e16]])
    order = int(np.argmax(np.einsum("ij,ij->i", probe, np.ones_like(probe))))
    rng = np.random.default_rng(31)
    for _ in range(40):
        a, b = rng.uniform(-4, 4, (2, 3))
        segment = b - a
        perp = np.cross(segment, (0, 0, 1))
        perp /= np.linalg.norm(perp)
        near = tol / np.linalg.norm(segment)
        params = [np.nextafter(near, 0), near, np.nextafter(near, 1), 0.25, 0.5, 0.5, 0.75, 1 - near]
        offsets = [0, np.nextafter(tol, 0), tol, np.nextafter(tol, 1), -tol]
        rows = [a + t * segment + off * perp for t in params for off in offsets]
        p = np.asarray([a, b, *rows])
        candidates = np.flatnonzero(((p >= np.minimum(a, b) - tol)
                                     & (p <= np.maximum(a, b) + tol)).all(axis=1))
        candidates = candidates[candidates >= 2]
        seg = np.repeat(segment[None, :], len(candidates), axis=0)
        rel = p[candidates] - a
        l2 = np.einsum("ij,ij->i", seg, seg)
        t = np.einsum("ij,ij->i", rel, seg) / l2
        t_min = tol / np.sqrt(l2)
        d = rel - seg * t[:, None]
        ok = ((t > t_min) & (t < 1 - t_min) & (np.einsum("ij,ij->i", d, d) < tol * tol))
        expected = candidates[ok][np.lexsort((candidates[ok], t[ok]))].tolist()
        result = native.JunctionIndex(p, tol, order).scan(np.array([[0, 1]], dtype=np.uintp))
        assert result == [(0, expected)]


def test_sweep_compacts_detached_edges_when_a_split_raises(monkeypatch):
    import pytest

    m = _comb(10)
    split = Mesh.split_edge_at
    original_edges = list(m.edges)
    record = {}

    def interrupt(mesh, edge, mid, **kwargs):
        record.update(split(mesh, edge, mid, **kwargs))
        raise RuntimeError("interrupted split")

    monkeypatch.setattr(Mesh, "split_edge_at", interrupt)
    with pytest.raises(RuntimeError, match="interrupted split"):
        sweep_tjunctions(m)
    expected = [e for e in original_edges if e is not record["edge"]]
    expected.extend(record[k] for k in ("e0", "e1") if record[k + "_new"])
    assert m.edges == expected
    assert set(m.edges) == {e for v in m.vertices for e in v.edges}
