# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Planar arrangement: rebuild the minimal faces of a plane from its edges.

Given a tangle of segments lying in one plane (hand-drawn walls, slivers,
crossings, T-junctions, doubled lines), recompute the *minimal bounded faces* —
the robust, deterministic replacement for the heuristic heal pass.

Classic DCEL face extraction:

1. Project the segments to the plane's 2D coordinates.
2. Split every segment at its intersections / overlaps with the others, snapping
   endpoints to a quantised grid so coincident points become one vertex.
3. Prune dangling (degree-1) chains — they border no face.
4. At each vertex, sort the outgoing half-edges by angle; trace each face by
   always taking the *next edge clockwise* (interior kept on the left), which
   yields bounded faces wound CCW and the unbounded face wound CW.
5. Keep the CCW cycles as faces; nest each CW cycle (a hole) inside the smallest
   CCW face that contains it; drop the one CW cycle that contains everything
   (the unbounded outer face).

The result is returned in 3D as ``(outer_loop, [hole_loops])`` per face, ready to
hand to ``AddFaceCommand``. Self-overlapping pathologies aside, this is exact for
the room/notch/hole geometry a floor plan is made of.
"""
from __future__ import annotations

import math

from PySide6.QtGui import QVector3D

from core import _native

# Position quantisation (~0.1 mm at metre scale) — coincident points within this
# collapse to one vertex, matching the rest of the engine's welding tolerance.
_TOL = 1e-4
_EPS = 1e-7
# Perpendicular slack for "point lies on segment".
_ON_SEG = 1e-4


def _area_floor(xy) -> float:
    """The least area a traced loop needs to be a face rather than noise.

    A loop thinner than the weld tolerance -- an out-and-back walk, a
    rounding sliver -- has a mean width ``2·area/perimeter`` under ``_TOL``.
    The old floor was ``_TOL`` itself read as an AREA: 1 cm², so a 5 mm
    circle or a countersink's rim never became a face (tutorial hunt 2, B8).
    The cap stays at ``_TOL`` so a big loop is never asked for more than
    before."""
    n = len(xy)
    per = sum(math.hypot(xy[(i + 1) % n][0] - xy[i][0],
                         xy[(i + 1) % n][1] - xy[i][1]) for i in range(n))
    return min(_TOL, _TOL * per / 2.0)


def plane_basis(normal: QVector3D) -> tuple[QVector3D, QVector3D]:
    """Two orthonormal in-plane axes for ``normal`` (stable choice of reference)."""
    n = normal.normalized()
    ref = QVector3D(1.0, 0.0, 0.0)
    if abs(QVector3D.dotProduct(ref, n)) > 0.9:
        ref = QVector3D(0.0, 1.0, 0.0)
    u = (ref - n * QVector3D.dotProduct(ref, n)).normalized()
    v = QVector3D.crossProduct(n, u).normalized()
    return u, v


# ---- 2D geometry helpers ---------------------------------------------------

def _signed_area(loop: list) -> float:
    s = 0.0
    n = len(loop)
    for i in range(n):
        x0, y0 = loop[i]
        x1, y1 = loop[(i + 1) % n]
        s += x0 * y1 - x1 * y0
    return s * 0.5


def _point_in_polygon(p, poly: list) -> bool:
    """Ray-cast even-odd test; ``poly`` is a list of (x, y)."""
    x, y = p
    inside = False
    n = len(poly)
    j = n - 1
    for i in range(n):
        xi, yi = poly[i]
        xj, yj = poly[j]
        if ((yi > y) != (yj > y)) and (
            x < (xj - xi) * (y - yi) / (yj - yi + 1e-30) + xi
        ):
            inside = not inside
        j = i
    return inside


# ---- Arrangement -----------------------------------------------------------

def _split_graph(segments_2d):
    rows = _native.require().arrangement_graph_rows(
        segments_2d, _TOL, _ON_SEG, _EPS)
    keys = [(int(x), int(y)) for (x, y), _, _ in rows]
    points = [p for _, p, _ in rows]
    return keys, points, ({keys[i] for i in ns} for _, _, ns in rows)


def _build_graph(segments_2d):
    """Keyed view of the complete split graph, before leaf removal."""
    keys, points, rings = _split_graph(segments_2d)
    return dict(zip(keys, points)), dict(zip(keys, rings))


def _arrange(segments_3d, origin, normal, *, with_edges=False):
    """Project, split, trace. Keep split edges only for a full rebuild."""
    u, v = plane_basis(normal)

    def to2d(p):
        d = p - origin
        return (QVector3D.dotProduct(d, u), QVector3D.dotProduct(d, v))

    def to3d(xy):
        return origin + u * xy[0] + v * xy[1]

    segs = []
    for a, b in segments_3d:
        pa, pb = to2d(a), to2d(b)
        if (pa[0] - pb[0]) ** 2 + (pa[1] - pb[1]) ** 2 > _TOL * _TOL:
            segs.append((pa, pb))
    if not segs:
        return [], [], to3d

    keys, points, rings = _split_graph(segs)
    ids = {k: i for i, k in enumerate(keys)}
    edges = []
    rows = []
    for i, neighbours in enumerate(rings):
        x, y = points[i]
        if with_edges:
            # Visit each edge at its first endpoint, before pruning, in the
            # iteration order of the original (uncopied) neighbour set.
            for key in neighbours:
                j = ids[key]
                if i < j:
                    edges.append((points[i], points[j]))
        # Copying a set can change its order. Keep the copied seed order
        # and Python atan2 keys to break ties between rays as before.
        if len(neighbours) <= 2:
            # Two surviving rays always lead to each other.
            rows.append([(ids[k], 0.) for k in set(neighbours)])
        else:
            rows.append([(j, math.atan2(points[j][1] - y, points[j][0] - x))
                         for j in map(ids.__getitem__, set(neighbours))])
    loops = _native.require().arrangement_cycles(rows)
    return edges, _classify(loops, points), to3d


def _classify(loops, coords) -> list:

    # Split into CCW faces and CW cycles (holes / the unbounded outer).
    faces = []   # (loop_xy, area)
    holes = []   # (loop_xy, area)
    for loop in loops:
        xy = [coords[k] for k in loop]
        area = _signed_area(xy)
        floor = _area_floor(xy)
        if area > floor:
            faces.append((xy, area))
        elif area < -floor:
            holes.append((xy, -area))

    if not faces:
        return []

    # The unbounded outer face is the CW cycle that encloses everything — the
    # one with the largest magnitude. Drop it; the rest are real holes.
    if holes:
        holes.sort(key=lambda h: h[1], reverse=True)
        holes = holes[1:]  # discard the all-enclosing outer

    # Nest each hole inside the smallest face that *strictly* contains it. The
    # area guard skips the face the hole coincides with (the inner square that
    # fills the opening) so the hole lands on the surrounding ring instead.
    faces.sort(key=lambda f: f[1])  # smallest first
    if not holes:
        # No inner cycles to place. Keep the same stable face order and
        # a distinct hole list for every region, without building boxes.
        return [(xy, []) for xy, _ in faces]
    face_holes: list = [[] for _ in faces]
    # Each hole used to be tried against every face in turn, with its own
    # area floor worked out again for each: thousands of separate outlines
    # (the columns of a plan, text exploded to lines) made that the whole
    # cost — 85 s for 8000 squares. The faces a hole can sit in are the
    # larger ones whose box holds its inside point; only those are asked,
    # in the same smallest-first order.
    import numpy as np
    areas = np.array([a for _xy, a in faces], dtype=np.float64)
    ys = [[p[1] for p in fxy] for fxy, _a in faces]
    y_lo = np.array([min(v) for v in ys], dtype=np.float64)
    y_hi = np.array([max(v) for v in ys], dtype=np.float64)
    x_hi = np.array([max(p[0] for p in fxy) for fxy, _a in faces],
                    dtype=np.float64)
    # The ray test below can only say "inside" for a point within the
    # polygon's span in y (it compares the same numbers) and left of its
    # rightmost corner (give or take the rounding of one division).
    x_pad = 1e-9 * np.maximum(1.0, np.abs(x_hi))
    for hxy, harea in holes:
        hp = _interior_point(hxy)
        first = int(np.searchsorted(areas, harea + _area_floor(hxy),
                                    side="right"))
        if first >= len(faces):
            continue
        hx, hy = hp
        near = np.flatnonzero((y_lo[first:] <= hy) & (y_hi[first:] >= hy)
                              & (x_hi[first:] + x_pad[first:] >= hx))
        for fi in near:
            fi = first + int(fi)
            if _point_in_polygon(hp, faces[fi][0]):
                face_holes[fi].append(hxy)
                break

    return [(fxy, hls) for (fxy, _a), hls in zip(faces, face_holes)]


def planar_arrangement(segments_3d, origin: QVector3D, normal: QVector3D) -> list:
    """Rebuild minimal faces from coplanar ``segments_3d`` (list of
    ``(QVector3D, QVector3D)``). Returns ``[(outer_loop, [hole_loops]), …]`` with
    every loop a list of ``QVector3D`` on the plane."""
    _, faces_xy, to3d = _arrange(segments_3d, origin, normal)
    return [
        ([to3d(p) for p in outer], [[to3d(p) for p in h] for h in holes])
        for outer, holes in faces_xy
    ]


def planar_rebuild(segments_3d, origin: QVector3D, normal: QVector3D):
    """Full planar rebuild: returns ``(edges_3d, faces_3d)`` where ``edges_3d`` is
    the complete split edge set (so nothing is lost, including spurs) and
    ``faces_3d`` is ``[(outer, [holes])]`` — exactly what the command re-adds."""
    split, faces_xy, to3d = _arrange(segments_3d, origin, normal, with_edges=True)
    edges = [(to3d(a), to3d(b)) for a, b in split]
    faces = [
        ([to3d(p) for p in outer], [[to3d(p) for p in h] for h in holes])
        for outer, holes in faces_xy
    ]
    return edges, faces


def coplanar_plane(points, tol: float = 1e-4):
    """``(origin, normal)`` of the plane through ``points`` (a list of
    ``QVector3D``) if they're all coplanar, else ``None``. Collinear or
    degenerate input returns a horizontal plane (the arrangement then yields no
    face), so the caller can still run safely."""
    pts = list(points)
    if len(pts) < 3:
        return (pts[0] if pts else QVector3D(0, 0, 0), QVector3D(0, 0, 1))
    o = pts[0]
    d1 = None
    for p in pts[1:]:
        if (p - o).length() > 1e-6:
            d1 = (p - o).normalized()
            break
    if d1 is None:
        return (o, QVector3D(0, 0, 1))
    n = None
    for p in pts[1:]:
        c = QVector3D.crossProduct(d1, p - o)
        if c.length() > 1e-6:
            n = c.normalized()
            break
    if n is None:  # all collinear — pick any plane containing the line
        return (o, QVector3D(0, 0, 1))
    for p in pts:
        if abs(QVector3D.dotProduct(n, p - o)) > tol:
            return None  # not coplanar
    return (o, n)


def _interior_point(loop: list):
    """A point safely inside the polygon ``loop`` (average of a triangle fan
    vertex that tests inside), good enough for containment nesting."""
    n = len(loop)
    cx = sum(p[0] for p in loop) / n
    cy = sum(p[1] for p in loop) / n
    if _point_in_polygon((cx, cy), loop):
        return (cx, cy)
    # Centroid outside (non-convex) — nudge from the first edge's midpoint inward.
    ax, ay = loop[0]
    bx, by = loop[1]
    mx, my = (ax + bx) / 2, (ay + by) / 2
    p = (mx * 0.999 + cx * 0.001, my * 0.999 + cy * 0.001)
    if _point_in_polygon(p, loop):
        return p
    # That nudge goes toward the vertex average, which for a C or an L can
    # be across the void: the "interior" point landed in the notch (issue
    # found through Rafael's door, revision 4). Scan for a real one.
    q = scan_interior_point(loop)
    return q if q is not None else p


def scan_interior_point(outer: list, holes=()):
    """A point well inside ``outer`` and outside every hole, or None.

    A horizontal line halfway between two consecutive vertex heights crosses
    the region in spans; the middle of the widest span (measured against
    the band's height too) is as far from every boundary as such a simple
    probe gets, whatever the shape — a C, an L, a ring."""
    loops = [outer, *holes]
    ys = sorted({p[1] for lp in loops for p in lp})
    best = None
    for y0, y1 in zip(ys, ys[1:]):
        if y1 - y0 < 1e-9:
            continue
        y = (y0 + y1) / 2
        xs = []
        for lp in loops:
            n = len(lp)
            for i in range(n):
                (ax, ay), (bx, by) = lp[i], lp[(i + 1) % n]
                if (ay > y) != (by > y):
                    xs.append(ax + (y - ay) * (bx - ax) / (by - ay))
        xs.sort()
        for a, b in zip(xs[0::2], xs[1::2]):
            w = min(b - a, y1 - y0)
            if best is None or w > best[0]:
                best = (w, ((a + b) / 2, y))
    return best[1] if best else None
