# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Compare the native occluder with a brute-force Python reference on
overlapping tilted boxes, with and without a section cut."""
from __future__ import annotations

import os
import random

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

import numpy as np  # noqa: E402
import pytest  # noqa: E402
from PySide6.QtGui import QMatrix4x4, QVector3D  # noqa: E402
from PySide6.QtWidgets import QApplication  # noqa: E402

import core._native as _native  # noqa: E402
from core import hlr  # noqa: E402
from core.camera import OrbitCamera  # noqa: E402
from core.scene import Scene  # noqa: E402
from core.section import SectionPlane  # noqa: E402

_app = QApplication.instance() or QApplication([])

def _box(scene, rng):
    w, d, h = rng.uniform(0.3, 2), rng.uniform(0.3, 2), rng.uniform(0.2, 3)
    m = QMatrix4x4()
    m.translate(rng.uniform(-4, 4), rng.uniform(-4, 4), rng.uniform(0, 2))
    m.rotate(rng.uniform(0, 360), 0, 0, 1)
    if rng.random() < 0.3:
        m.rotate(rng.uniform(-30, 30), 1, 0, 0)
    p = [m.map(QVector3D(x, y, z)) for z in (0, h) for y in (0, d)
         for x in (0, w)]
    for loop in ((0, 2, 3, 1), (4, 5, 7, 6), (0, 1, 5, 4), (1, 3, 7, 5),
                 (3, 2, 6, 7), (2, 0, 4, 6)):
        scene.mesh.add_face([p[i] for i in loop])


class _ReferenceOccluders:
    def __init__(self, triangles):
        self.xy, self.z = triangles[:, :, :2], triangles[:, :, 2]
        self.lo = self.xy.min(axis=1)
        self.hi = self.xy.max(axis=1)
        self.near = self.z.min(axis=1)

    def _intersects(self, lo, hi):
        return ((self.hi >= lo) & (self.lo <= hi)).all(axis=1)

    def visible_spans(self, a, b, eps):
        offsets, spans = [0], []
        for start, end in zip(a, b):
            az, bz = start[2], end[2]
            lo = np.minimum(start[:2], end[:2]) - 1e-9
            hi = np.maximum(start[:2], end[:2]) + 1e-9
            near = self._intersects(lo, hi) & (self.near < max(az, bz))
            spans.extend(hlr.visible_spans(
                start[:2], end[:2], az, bz, self.xy[near], self.z[near], eps))
            offsets.append(len(spans))
        return np.asarray(offsets, dtype=np.int64), np.asarray(spans).reshape(-1, 2)

    def profile_flags(self, mid, normal, depth, delta, ptol):
        flags = []
        for point, offset, z in zip(mid, normal, depth):
            pad = delta * 1.001
            near = self._intersects(point - pad, point + pad) & (self.near <= z + ptol)
            xy, depths = self.xy[near], self.z[near]
            flags.append(not hlr._surface_at(point + offset, z, xy, depths, ptol)
                         or not hlr._surface_at(point - offset, z, xy, depths, ptol))
        return np.asarray(flags, dtype=bool)


@pytest.mark.parametrize("seed", range(12))
def test_native_draws_what_python_draws(seed, monkeypatch):
    rng = random.Random(seed)
    scene = Scene()
    for _ in range(rng.randint(3, 9)):
        _box(scene, rng)
    if seed % 3 == 0:
        scene.section_planes = [SectionPlane(
            QVector3D(0, 0, rng.uniform(0.5, 1.5)), QVector3D(0, 0, -1),
            active=True)]
    for view in ("top", "front", "right", "iso"):
        cam = OrbitCamera()
        cam.set_view(view)
        lo, hi = scene.bounds()
        cam.fit_to(lo, hi)
        for hidden in (False, True):
            with monkeypatch.context() as reference:
                reference.setattr(_native.require(), "HlrOccluders", _ReferenceOccluders)
                a = hlr.hlr_drawing(scene, cam, hidden=hidden)
            b = hlr.hlr_drawing(scene, cam, hidden=hidden)
            assert a.segs.shape == b.segs.shape, (view, hidden)
            assert (a.kinds == b.kinds).all(), (view, hidden)
            if len(a.segs):
                assert np.abs(a.segs - b.segs).max() < 1e-7, (view, hidden)


@pytest.mark.parametrize("gap", [0.5e-6, 2e-6])
def test_nearly_covered_edge_keeps_only_gaps_above_tolerance(gap):
    triangles = np.array([[[gap, 0., 0.], [1. - gap, 0., 0.], [gap, 1., 0.]]])
    start = np.array([[0., 0., 1.], [0., -1., 1.]])
    end = start + [1., 0., 0.]
    occluders = _native.require().HlrOccluders(triangles)

    offsets, spans = occluders.visible_spans(start, end, 1e-8)

    if gap < 1e-6:
        assert offsets.tolist() == [0, 0, 1]
        np.testing.assert_array_equal(spans, [[0., 1.]])
    else:
        assert offsets.tolist() == [0, 2, 3]
        np.testing.assert_allclose(
            spans, [[0., gap], [1. - gap, 1.], [0., 1.]], rtol=0, atol=1e-14)


def test_batched_section_preserves_chord_order_and_source_rows():
    native = _native.require()
    planes = [(1., 0., 0., 0.), (0., 1., 0., 0.)]
    # Rows survive, split across two cuts, or disappear, including across blocks.
    triangle = np.array([[-2., -2., 0.], [2., -2., 0.], [-2., 2., 0.]])
    triangles = np.tile(triangle, (4200, 1, 1))
    triangles[::3, :, 0] -= 3.
    triangles[1::3, :, 0] += 3.
    triangles[:, :, 2] = np.arange(len(triangles))[:, None]
    edges = triangles[:, :2].copy()
    expected_tris, expected_edges = triangles, edges
    tri_rows = edge_rows = np.arange(len(triangles))

    (cut_tris, sources), chord_batches = native.clip_section_triangle_planes(triangles, planes)
    cut_edges, edge_sources = native.clip_section_edge_planes(edges, planes)
    assert len(chord_batches) == len(planes)
    for plane, (chords, chord_sources) in zip(planes, chord_batches):
        (expected_tris, rows), (expected_chords, indices) = native.clip_section_triangles(
            expected_tris, plane, False)
        np.testing.assert_array_equal(chords, expected_chords)
        np.testing.assert_array_equal(chord_sources, tri_rows[indices])
        tri_rows = tri_rows[rows]
        expected_edges, rows = native.clip_section_edges(expected_edges, plane)
        edge_rows = edge_rows[rows]

    np.testing.assert_array_equal(cut_tris, expected_tris)
    np.testing.assert_array_equal(sources, tri_rows)
    np.testing.assert_array_equal(cut_edges, expected_edges)
    np.testing.assert_array_equal(edge_sources, edge_rows)


def test_section_cap_keeps_hole_and_drawing_order():
    a = np.array([[0., 0., 2.], [0., 0., -1.], [0., 0., -1.]])
    b = a + [1., 0., 0.]
    offsets = np.array([0, 2, 3, 4], dtype=np.int64)
    visible = np.array([[0., .3], [.7, 1.], [0., 1.], [0., 1.]])
    outer = np.array([[.2, -1.], [.8, -1.], [.8, 1.], [.2, 1.]])
    hole = np.array([[.4, -.5], [.6, -.5], [.6, .5], [.4, .5]])
    p, q = hlr.cap_ring_edges([outer, hole])
    cap = (p, q, [0., 0., 0.], [.2, -1.], [.8, 1.])

    rows, spans, kinds = _native.require().drawing_spans(
        a, b, offsets, visible, 1, 2, True, [cap, cap], 1e-9)

    assert rows.tolist() == [0, 0, 0, 1, 2]
    assert kinds.tolist() == [hlr.KIND_HIDDEN, hlr.KIND_EDGE, hlr.KIND_EDGE,
                              hlr.KIND_PROFILE, hlr.KIND_CUT]
    np.testing.assert_array_equal(spans, [[.4, .6], [0., .2], [.8, 1.],
                                          [0., 1.], [0., 1.]])


def test_section_cap_keeps_vertex_parity_across_row_chunks():
    outer = np.array([[.125, -1.], [.875, -1.], [.875, 1.], [.125, 1.]])
    hole = np.array([[.375, -.5], [.625, -.5], [.625, .5], [.375, .5]])
    fraction = np.arange(128)[None, :, None] / 128
    rings = [(ring[:, None] + fraction * (np.roll(ring, -1, axis=0) - ring)[:, None])
             .reshape(-1, 2) for ring in (outer, hole)]
    p, q = hlr.cap_ring_edges(rings)
    cap = (p, q, [0., 0., 0.], [.125, -1.], [.875, 1.])
    size = 8193
    first = np.tile([0., -.5, 1.], (size, 1))
    first[1::2, 1] = .5
    kinds = np.full(size, hlr.KIND_EDGE, dtype=np.int8)
    kinds[-2:] = [hlr.KIND_PROFILE, hlr.KIND_CUT]

    rows, spans, styles = _native.require().drawing_spans(
        first, first + [1., 0., 0.], np.arange(size + 1, dtype=np.int64),
        np.tile([0., 1.], (size, 1)), size - 2, size - 1, True, [cap], 0.)

    counts = np.full(size, 3)
    counts[1::2] = 2
    expected = [[0., .125], [.375, .625], [.875, 1.], [0., .125], [.875, 1.]]
    np.testing.assert_array_equal(rows, np.repeat(np.arange(size), counts))
    np.testing.assert_array_equal(spans, np.tile(expected, (size // 2 + 1, 1))[:sum(counts)])
    np.testing.assert_array_equal(styles, np.repeat(kinds, counts))


def test_segment_geometry_keeps_source_order_and_indexes_probes_after_filtering():
    a = np.array([[0., 0., 0.], [0., 0., 2.], [0., 0., 10.]])
    b = a + [[2., 0., 4.], [2., 0., 4.], [0., 0., 4.]]
    world_edges = np.stack((a + 10., b + 10.), axis=1)
    rows = np.array([1, 2, 0, 0, 1], dtype=np.uintp)
    spans = np.array([[.25, .75], [0., 1.], [.125, .5], [.5, 1.], [.5, .75]])
    kinds = np.array([hlr.KIND_HIDDEN, hlr.KIND_CUT, hlr.KIND_EDGE,
                      hlr.KIND_PROFILE, hlr.KIND_EDGE], dtype=np.int8)

    (lines, world, sources, styles), probes = _native.require().segment_geometry(
        a, b, world_edges, rows, spans, kinds, .75, .125)

    np.testing.assert_array_equal(lines, [[.5, 0., 1.5, 0.],
                                          [.25, 0., 1., 0.], [1., 0., 2., 0.]])
    np.testing.assert_array_equal(world, [[[10.5, 10., 13.], [11.5, 10., 15.]],
                                          [[10.25, 10., 10.5], [11., 10., 12.]],
                                          [[11., 10., 12.], [12., 10., 14.]]])
    np.testing.assert_array_equal(sources, [1, 0, 0])
    np.testing.assert_array_equal(styles, kinds[[0, 2, 3]])
    indices, midpoints, normals, depths = probes
    np.testing.assert_array_equal(indices, [1])
    np.testing.assert_array_equal(midpoints, [[.625, 0.]])
    np.testing.assert_array_equal(normals, [[0., .125]])
    np.testing.assert_array_equal(depths, [1.25])


def test_merging_uses_the_first_matching_endpoint_in_the_cell():
    segs = np.array([[0., 0., 1., 0.], [1., 0., 3., 0.],
                     [1., 0., 2., 0.], [1., 0., 2.5, 0.]])
    world = np.zeros((4, 2, 3))
    world[:, :, :2] = segs.reshape(4, 2, 2)
    kinds = np.full(4, hlr.KIND_EDGE, dtype=np.int8)
    layers = ["walls", "trim", "".join(("wa", "lls")), "walls"]

    lines, endpoints, classes, tags = hlr._merge_collinear(
        segs, world, kinds, 1e-9, layers)

    expected = np.array([[0., 0., 2., 0.], [1., 0., 3., 0.], [1., 0., 2.5, 0.]])
    np.testing.assert_array_equal(lines, expected)
    np.testing.assert_array_equal(endpoints[:, :, :2], expected.reshape(3, 2, 2))
    np.testing.assert_array_equal(classes, kinds[:3])
    assert tags.tolist() == ["walls", "trim", "walls"]


def test_merging_lines_can_be_cancelled(monkeypatch):
    from core import progress

    segs = np.array([[0., 0., 1., 0.], [1., 0., 2., 0.]])
    world = np.zeros((2, 2, 3))
    world[:, :, :2] = segs.reshape(2, 2, 2)
    kinds = np.zeros(2, dtype=np.int8)
    monkeypatch.setattr(progress, "REPORT_EVERY", 0.0)

    def cancel(_done):
        raise InterruptedError("stopped")

    with progress.reporting(cancel), pytest.raises(InterruptedError, match="stopped"):
        hlr._merge_collinear(segs, world, kinds, 1e-9)
