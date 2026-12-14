# SPDX-License-Identifier: GPL-3.0-or-later
"""Workbench clipping sends just the changes plus the original row labels."""
import numpy as np
import pytest

from core._native import native


@pytest.mark.parametrize("size", [0, 4, 4097])
def test_patches_reconstruct_every_kept_triangle_and_every_chord(size):
    xyz = np.random.default_rng(227).normal(size=(size, 3, 3))
    planes = [[1., 0., 0., 0.], [0., -1., 0., .5]]
    (full, src), chords = native.clip_section_triangle_planes(xyz, planes)
    indices, (new, positions), cuts = native.display_section_triangles(xyz, planes)
    assert indices == src.tolist()
    restored = xyz[src]
    assert positions.tolist() == list(np.flatnonzero(np.any(restored != full, axis=(1, 2))))
    restored[positions] = new
    assert np.array_equal(restored, full)
    for old, got in zip(chords, cuts, strict=True):
        for a, b in zip(old, got, strict=True):
            assert np.array_equal(a, b)


def test_edge_caps_follow_the_original_endpoints():
    edges = np.array([[[1, 0, 0], [-1, 0, 0]], [[-1, 0, 0], [1, 0, 0]],
                      [[0, -2, 0], [0, 2, 0]], [[-1, 0, 0], [-2, 0, 0]],
                      [[2, 0, 0], [3, 0, 0]]], dtype=np.float64)
    planes = [[1., 0., 0., 0.], [0., 1., 0., 1.], [0., -1., 0., 1.]]
    points, rows = native.clip_section_edge_planes(edges, planes)
    (cut, indices), flags = native.display_section_edges(edges, planes)
    assert np.array_equal(cut, points)
    assert indices.tolist() == rows.tolist() == [0, 1, 2, 3]
    assert list(flags) == [2, 1, 0, 3]


def test_section_points_keep_original_precision_and_empty_shape():
    points = np.array([[[0., -0., np.inf], [.1, .7, -.2], [np.nan, 1.e-30, 1.e50]]])
    result = native.section_triangle_points(points.tolist())
    assert result.shape == points.shape
    assert result.tobytes() == points.tobytes()
    assert native.section_triangle_points([]).shape == (0, 3, 3)


def test_shared_texture_solve_keeps_singular_rows_local():
    from scripts.workbench_annotations import _uv_solutions
    source = np.asarray([[[0., 0., 1.], [1., 0., 1.], [0., 1., 1.]],
                         [[0., 0., 1.], [1., 0., 1.], [1., 0., 1.]],
                         [[0., 0., 1.], [-1., 0., 1.], [0., 1., 1.]]])
    clipped = source.copy()
    clipped[:, 0] = [.5, .25, 1.]
    m, rhs = native.section_uv_systems(source, clipped, [(0, 0), (1, 1), (2, 2)])
    result = list(_uv_solutions(m, rhs))
    assert result[1] is None
    assert result[0][0].tolist() == [.5, .25]
    assert result[2][0].tolist() == [-.5, .25]
    for invalid in ([(0, 3)], [(3, 0)]):
        with pytest.raises(ValueError, match="texture row"):
            native.section_uv_systems(source, clipped, invalid)

def test_segments_close_each_ring_without_connecting_layers():
    from scripts.workbench_annotations import _ring_segments
    points = np.arange(36, dtype=np.float64).reshape(-1, 3)
    rings = [(points[:3], None), (points[3:7], "B"), (points[7:], "A")]
    segments = _ring_segments(rings)
    np.testing.assert_array_equal(segments[:, 0], points)
    np.testing.assert_array_equal(segments[:, 1], points[[1, 2, 0, 4, 5, 6, 3, 8, 9, 10, 11, 7]])

def test_box_uses_whole_chords_only_in_the_original_triangle_order(monkeypatch):
    from core import hlr
    from core.section import SectionPlane
    from PySide6.QtGui import QVector3D as V

    tris = np.array([[[0., 0., 0.], [1., 0., 0.], [1., 1., 0.]],
                     [[0., 0., 0.], [1., 1., 0.], [0., 1., 0.]]])
    planes = [SectionPlane(V(.5, .5, 0), n) for n in (V(1, 0, 0), V(0, 1, 0))]
    cache = {0: native.clip_section_triangles(tris, hlr._section_equation(planes[0]), True)[1][0]}
    calls = []
    clip = native.clip_section_triangles

    def record(*args):
        calls.append(args[0].copy())
        return clip(*args)

    monkeypatch.setattr(native, "clip_section_triangles", record)
    hlr.section_rings(tris, planes, whole_chords=cache)
    hlr.corner_lines(tris, planes, whole_chords=cache)
    assert len(calls) == 1 and set(cache) == {0, 1}
    hlr.section_rings(tris, planes, np.array(["z", "a"], dtype=object), whole_chords=cache)
    assert len(calls) == 3
