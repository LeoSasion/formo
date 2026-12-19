# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Fast coplanar fusion for imported triangle soups (formats.fuse)."""
from __future__ import annotations

import math

import numpy as np
import pytest
from PySide6.QtGui import QVector3D

from core import _native
from core.mesh import Mesh
from formats.fuse import (SMOOTH_KEY, fuse_coplanar_loops, soften_by_smoothing_group,
                          soften_obj_edges, soften_smooth_edges)


def V(x, y, z=0.0):
    return QVector3D(float(x), float(y), float(z))


def _grid_triangles(nx, ny, attrs=None):
    """A triangulated nx×ny quad grid on z=0 (2·nx·ny triangles)."""
    out = []
    for i in range(nx):
        for j in range(ny):
            a, b = V(i, j), V(i + 1, j)
            c, d = V(i + 1, j + 1), V(i, j + 1)
            out.append(([a, b, c], attrs))
            out.append(([a, c, d], attrs))
    return out


def test_grid_fuses_to_one_face():
    fused = fuse_coplanar_loops(_grid_triangles(4, 3))
    assert len(fused) == 1
    outer, holes, attrs, originals = fused[0]
    assert not holes
    assert len(originals) == 24
    # Rectangle boundary: every vertex on the perimeter of the 4×3 grid.
    assert all(p.x() in (0.0, 4.0) or p.y() in (0.0, 3.0) for p in outer)


def test_hole_is_traced():
    # Grid with the middle cell missing → one face with one hole.
    loops = [t for t in _grid_triangles(3, 3)
             if not all(1.0 <= p.x() <= 2.0 and 1.0 <= p.y() <= 2.0
                        for p in t[0])]
    fused = fuse_coplanar_loops(loops)
    assert len(fused) == 1
    outer, holes, _attrs, _orig = fused[0]
    assert len(holes) == 1
    assert len(holes[0]) == 4


def test_material_boundary_splits_regions():
    red = {"color": [1.0, 0.0, 0.0]}
    loops = _grid_triangles(2, 1, None) + [
        ([V(2, 0), V(3, 0), V(3, 1)], red),
        ([V(2, 0), V(3, 1), V(2, 1)], red),
    ]
    fused = fuse_coplanar_loops(loops)
    assert len(fused) == 2
    assert {f[2] and f[2].get("color") is not None for f in fused} == {False, True} or \
           sorted(len(f[3]) for f in fused) == [2, 4]


def test_crease_is_not_merged():
    # Two quads meeting at a 90° fold stay two faces.
    loops = [([V(0, 0, 0), V(1, 0, 0), V(1, 1, 0)], None),
             ([V(0, 0, 0), V(1, 1, 0), V(0, 1, 0)], None),
             ([V(0, 0, 0), V(1, 0, 0), V(1, 0, 1)], None),
             ([V(0, 0, 0), V(1, 0, 1), V(0, 0, 1)], None)]
    fused = fuse_coplanar_loops(loops)
    assert len(fused) == 2
    assert all(len(f[3]) == 2 for f in fused)


def test_soften_smooth_edges_marks_shallow_dihedrals():
    m = Mesh()
    # Nearly-flat pair (fold of ~5°) + a hard 90° corner.
    m.add_face([V(0, 0, 0), V(1, 0, 0), V(1, 1, 0.05), V(0, 1, 0.05)])
    m.add_face([V(0, 1, 0.05), V(1, 1, 0.05), V(1, 2, 0.0), V(0, 2, 0.0)])
    m.add_face([V(0, 0, 0), V(1, 0, 0), V(1, 0, 1), V(0, 0, 1)])
    soften_smooth_edges(m)
    soft = [e for e in m.edges if e.soft]
    assert len(soft) == 1
    ys = {round(soft[0].a.y(), 2), round(soft[0].b.y(), 2)}
    assert ys == {1.0}                      # the shallow fold, not the corner


@pytest.mark.parametrize("uncalibrated", [False, True])
def test_smoothing_preserves_angle_equality_and_material_seams(monkeypatch, uncalibrated):
    if uncalibrated:
        monkeypatch.setattr(_native, "_hypot", None)
    else:
        _native.qt_hypot()
    m = Mesh()
    a, b = V(0, 0), V(1, 0)
    f = m.add_face([a, b, V(0, 1)])
    g = m.add_face([b, a, V(0, -3, 4)])
    shared, = [e for e in m.edges if len(e.faces) == 2]
    for i, face in enumerate((f, g)):
        face.attrs.update({"color": [0.4, 0.3, 0.2], SMOOTH_KEY: 5,
                           "texture": {"path": "surface", "uvw": [i] * 8}})
    t = abs(QVector3D.dotProduct(f.normal(), g.normal()))
    assert 0.17 < t < 0.85
    soften_smooth_edges(m, t)
    assert not shared.soft
    soften_smooth_edges(m, math.nextafter(t, -math.inf))
    assert shared.soft
    shared.soft = False
    g.attrs["texture"]["path"] = "other"
    soften_smooth_edges(m, 0.)
    soften_by_smoothing_group(m)
    assert not shared.soft
    g.attrs["texture"]["path"] = "surface"
    g.attrs[SMOOTH_KEY] = 6
    soften_by_smoothing_group(m)
    assert not shared.soft
    g.attrs[SMOOTH_KEY] = 5
    soften_by_smoothing_group(m)
    assert shared.soft
    soften_smooth_edges(m, 1.)
    assert shared.soft
    assert all(not e.soft for e in m.edges if len(e.faces) == 1)


def test_smoothing_does_not_join_nonmanifold_or_repeated_faces():
    m = Mesh()
    a, b = V(0, 0), V(1, 0)
    for i in (1, 2, -1):
        m.add_face([a, b, V(0, i)]).attrs[SMOOTH_KEY] = "g"
    edge, = [e for e in m.edges if len(e.faces) == 3]
    for _ in range(2):
        soften_smooth_edges(m)
        soften_by_smoothing_group(m)
        assert not edge.soft
        edge.faces[:] = [edge.faces[0]] * 2


def test_smoothing_empty_and_invalid_boundaries():
    classify = _native.require().smooth_edge_indices
    p = np.zeros((3, 3), dtype="f4")
    corners = np.arange(3, dtype="i8")
    sizes = np.asarray([3, 0], dtype="i8")
    pairs = np.asarray([[0, 1]], dtype="i8")
    selected = classify(p, corners, sizes, pairs, 0.85, "msvc")
    assert selected.dtype == np.uintp
    assert selected.tolist() == [0]
    with pytest.raises(ValueError, match="vertex index"):
        classify(p, corners + 1, sizes, pairs, 0.85, "msvc")
    with pytest.raises(ValueError, match="face sizes"):
        classify(p, corners, sizes + 1, pairs, 0.85, "msvc")
    with pytest.raises(ValueError, match="face pairs"):
        classify(p, corners, sizes, pairs + 1, 0.85, "msvc")
    with pytest.raises(ValueError, match="face pairs"):
        classify(p, corners, sizes, pairs, 0.85, "msvc", groups=np.zeros(2, bool))
    with pytest.raises(ValueError, match="Qt vector"):
        classify(p, corners, sizes, pairs, 0.85, None)


def test_small_import_does_not_start_an_unneeded_qt_calibration(monkeypatch):
    monkeypatch.setattr(_native, "_hypot", _native._UNSET)
    m = Mesh()
    m.add_face([V(0, 0), V(1, 0), V(0, 1)])
    m.add_face([V(0, 0), V(1, 0), V(0, -1)])
    soften_smooth_edges(m)
    assert sum(e.soft for e in m.edges) == 1
    assert _native._hypot is _native._UNSET


def test_glb_uses_welded_corners_including_collapsed_edges():
    from formats.glb import build_mesh

    triangles = np.array([
        [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
        [[1., 0., 0.], [0., 0., 0.], [0., -1., 0.05]],
        [[0., 0., 0.], [0., 1., 0.], [-1., 0., 0.]],
        [[2., 0., 0.], [2.000001, 0., 0.], [3., 0., 0.]],
    ])
    a = (None, [0.5, 0.8, 0.6], None)
    b = (None, [0.8, 0.1, 0.6], None)
    m = build_mesh([(triangles[:2], None, a), (triangles[2:], None, b)])
    flags = [edge.soft for edge in m.edges]
    assert sum(flags) == 1
    for edge in m.edges:
        edge.soft = False
    soften_smooth_edges(m)
    assert [edge.soft for edge in m.edges] == flags


def test_glb_smoothing_keeps_uv_and_empty_material_distinctions():
    from formats.glb import build_mesh

    a, b = [0., 0., 0.], [1., 0., 0.]
    top, bottom = [0., 1., 0.], [0., -1., 0.]

    def batch(points, path=None, opacity=None, uv_scale=1.):
        uv = np.array([[[0., 0.], [1., 0.], [1., 1.]]]) * uv_scale
        return (np.array([points]), uv if path else None, (path, None, opacity))

    for first, second, expected in (
            (batch([a, b, top], "a.png"), batch([b, a, bottom], "a.png", .3, 2.), True),
            (batch([a, b, top], "a.png"), batch([b, a, bottom], "b.png"), False),
            (batch([a, b, top]), batch([b, a, bottom], opacity=.4), False),
            (batch([a, b, top], opacity=.2), batch([b, a, bottom], opacity=.6), True),
            # A collinear triangle cannot receive the texture. Its normal
            # defaults to +Z, so only the material boundary keeps it hard.
            (batch([a, b, top], "a.png"),
             batch([b, a, [0.5, 0., 0.]], "a.png"), False)):
        m = build_mesh([first, second])
        shared, = [e for e in m.edges if len(e.faces) == 2]
        assert shared.soft is expected
        shared.soft = False
        soften_smooth_edges(m)
        assert shared.soft is expected


@pytest.mark.parametrize(("rise", "first_group", "second_group", "different_image",
                          "expected"), [
    (0.2, 0, 0, False, True),       # shallow without a group
    (0.2, 1, 2, False, True),       # shallow across different groups
    (1., 1, 1, False, True),        # group keeps a steeper fold smooth
    (1., 1, 2, False, False),
    (1., 1, 1, True, False),        # material boundary
    (10., 1, 1, False, False),      # almost perpendicular
])
def test_obj_reference_union_of_group_and_angle_rules(
        rise, first_group, second_group, different_image, expected):
    m = Mesh()
    a, b = V(0, 0), V(1, 0)
    f = m.add_face([a, b, V(0, 1)])
    g = m.add_face([b, a, V(0, -1., rise)])
    for face, group in ((f, first_group), (g, second_group)):
        if group:
            face.attrs[SMOOTH_KEY] = group
        face.attrs["texture"] = {"path": "blue" if face is g and different_image else "red"}
    shared, = [edge for edge in m.edges if len(edge.faces) == 2]
    soften_obj_edges(m)
    assert shared.soft is expected
    shared.soft = False
    soften_by_smoothing_group(m)
    soften_smooth_edges(m)
    assert shared.soft is expected


@pytest.mark.parametrize(("x", "expected"), [
    (0.03125, 0.0312), (-0.09375, -0.0938),
    # Immediately either side of a tie in the original double before
    # storing the coordinate as a Qt float.
    (0.03125000186264514, 0.0312), (0.03125000186264515, 0.0312),
    (0.031250001862645156, 0.0313), (-1.e-7, -0.0),
])
def test_fusion_key_precision_and_unrounded_areas(x, expected):
    from formats.fuse import _key, _newell

    p = V(x, .03125, -.09375)
    key = _key(p)
    assert key == (expected, .0312, -.0938)
    assert math.copysign(1., key[0]) == math.copysign(1., expected)
    loop = [V(0, 0), V(.00004, 0), V(0, 1)]
    assert _key(loop[0]) == _key(loop[1])
    assert _newell(loop) == V(0., 0., .00004)
    raw, = _native.require().fusion_shapes([[v.toTuple() for v in loop]])
    assert QVector3D(*raw[0]) == _newell(loop)
    assert raw[1] == [_key(v) for v in loop]


def test_fusion_keeps_source_loop_and_winner_across_batch_boundary():
    points = [V(0, 0), V(1, 0), V(0, 1)]
    reversed_loop = points[::-1]
    attrs = {"texture": {"path": "color", "uvw": [0.0] * 8}}
    source = [(points, None)] * 4096 + [(reversed_loop, attrs)]
    outer, holes, material, originals = fuse_coplanar_loops(iter(source))[0]
    assert outer is reversed_loop and not holes and material is attrs
    assert len(originals) == 1 and originals[0] is reversed_loop


def test_adjacent_faces_use_first_edge_order_and_exact_use_count():
    def neighbours(rings):
        return _native.require().fusion_neighbours(
            [i for ring in rings for i in ring], list(map(len, rings)))

    assert neighbours([]) == []
    assert neighbours([[0, 1, 2], [2, 1, 3], [2, 0, 3]]) == [
        (0, 1), (0, 2), (1, 2)]
    # (0, 1) is a three-way junction. (2, 2) is a collapsed edge.
    assert neighbours([[0, 1, 2, 2], [1, 0, 3], [0, 1, 4],
                       [2, 2, 5, 6]]) == []
    assert neighbours([[0, 1, 0]]) == [(0, 0)]
    for rings in ([[0, 1]], [[0, 1, -1]]):
        with pytest.raises(ValueError, match="fusion ring"):
            neighbours(rings)
    with pytest.raises(ValueError, match="fusion ring"):
        _native.require().fusion_neighbours([0, 1, 2], [3, 2**63 - 1])


def test_fused_insertion_keeps_nested_holes_and_source_materials_separate():
    from formats.dae import _add_fused

    def box(x, y, size):
        return [V(x, y), V(x + size, y), V(x + size, y + size), V(x, y + size)]

    mesh = Mesh()
    outer = box(0, 0, 10)
    holes = [box(1, 1, 4), box(2, 2, 1), box(6, 1, 2)]
    material = {"color": [.2, .3, .4]}
    _add_fused(mesh, [(outer, holes, material, [outer])])
    face, = mesh.faces
    assert face.holes == [holes[0], holes[2]]
    assert face.attrs == material and face.attrs is not material
    assert len(mesh.edges) == 12 and len(mesh.vertices) == 12
    assert all(e.faces == [face] for e in mesh.edges)
    assert mesh.vertex_at(holes[1][0]) is None
    state = mesh.capture_state()
    # If a corrupt source position interrupts the attempted region, the
    # original polygons remain eligible and keep their source attributes.
    bad = [V(12, 0), V(float("nan"), 0), V(0, 1)]
    piece = box(11, 0, 2)
    _add_fused(mesh, [(bad, [], material, [piece])])
    assert mesh.vertex_at(bad[0]) is not None
    assert mesh.faces[-1].vertices == piece and mesh.faces[-1].attrs == material
    mesh.restore_state(state)
    assert mesh.faces == [face] and mesh.vertex_at(bad[0]) is None


def test_fused_progress_can_cancel_before_the_next_batch():
    from formats.dae import _add_fused

    mesh = Mesh()
    calls = []
    loop = [V(0, 0), V(1, 0), V(0, 1)]

    def progress(value, text):
        calls.append((value, len(mesh.faces)))
        if value > .6:
            raise RuntimeError("cancelled")

    with pytest.raises(RuntimeError, match="cancelled"):
        _add_fused(mesh, [(loop, [], None, [loop])] * 8193, progress)
    assert calls == [(.6, 0), (.6 + .3 * 8192 / 8193, 8192)]
    assert len(mesh.faces) == 8192
    assert all(e.faces == mesh.faces for e in mesh.edges)


def test_boundary_uses_the_first_real_edge_even_if_two_source_points_round_together():
    from formats.fuse import _key

    skipped, used = V(0, 0), V(.000024, 0)
    b, c, d = V(2, 0), V(2, 2), V(0, 2)
    assert _key(skipped) == _key(used) and skipped != used
    left, right = [skipped, used, b, c], [skipped, c, d]
    merged, = fuse_coplanar_loops([(left, None), (right, None)])
    outer, holes, _, originals = merged
    assert used in outer and skipped not in outer and not holes
    assert len(outer) == 4 and originals[0] is left and originals[1] is right


def test_equal_holes_keep_the_host_seed_order_and_winding():
    from formats.fuse import _key, _newell

    def inside(face, x):
        return all(x <= p.x() <= x + 1 and 1 <= p.y() <= 2 for p in face)

    loops = [t for t in _grid_triangles(5, 3) if not any(inside(t[0], x) for x in (1, 3))]
    (outer, holes, _, sources), = fuse_coplanar_loops(loops)
    assert len(sources) == 26 and len(outer) == 16 and len(holes) == 2
    assert _newell(outer).z() > 0 and all(_newell(h).z() < 0 for h in holes)
    # Order in the old boundary set, independently of the Rust walk.
    counts = {}
    for pts, _ in loops:
        keys = [_key(p) for p in pts]
        for a, b in zip(keys, keys[1:] + keys[:1], strict=True):
            edge = frozenset((a, b))
            counts[edge] = counts.get(edge, 0) + 1
    seeds = set([e for e, n in counts.items() if n == 1])
    rings = [[_key(p) for p in row] for row in (outer, *holes)]
    order = []
    for edge in seeds:
        a, b = edge
        slot, = [i for i, row in enumerate(rings) if a in row and b in row]
        if slot not in order:
            ring = rings[slot]
            assert ring[:2] == [a, b] or ring[-2:] == [b, a]
            order.append(slot)
    assert [i for i in order if i] == [1, 2]


def test_invalid_boundary_graph_returns_no_partial_cycles():
    trace = _native.require().fusion_contours

    def walk(rings):
        return trace(rings, [(i, 0, 0) for ring in rings for i in ring])

    assert not walk([[0, 1, 2], [0, 1, 3], [0, 1, 4]])
    assert not walk([[0, 1, 2], [2, 3, 4]])
    assert not walk([[0, 1, 2], [2, 1, 0]])
    with pytest.raises(ValueError, match="fusion key"):
        trace([[0, 1, 2]], [])
