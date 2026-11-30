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


def _key(x: float, y: float) -> tuple[int, int]:
    return (round(x / _TOL), round(y / _TOL))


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

def _build_graph(segments_2d):
    """Split all segments at intersections and return ``(coords, adjacency)``:
    ``coords`` maps a vertex key to its (x, y); ``adjacency`` maps a key to the
    set of neighbour keys (undirected, deduplicated, no self-loops)."""
    split_pts = _native.require().arrangement_split_segments(
        segments_2d, _ON_SEG, _EPS)
    coords: dict = {}
    adj: dict = {}

    def vert(p):
        k = _key(p[0], p[1])
        if k not in coords:
            coords[k] = (p[0], p[1])
            adj[k] = set()
        return k

    for pts in split_pts:
        for k in range(len(pts) - 1):
            ka, kb = vert(pts[k]), vert(pts[k + 1])
            if ka != kb:
                adj[ka].add(kb)
                adj[kb].add(ka)
    return coords, adj


def _prune_dangling(adj):
    """Iteratively drop degree-1 vertices (and their edges): a dangling chain
    borders no face, so it must not appear in a traced loop."""
    changed = True
    while changed:
        changed = False
        for k in list(adj.keys()):
            if len(adj[k]) == 1:
                (other,) = tuple(adj[k])
                adj[other].discard(k)
                del adj[k]
                changed = True
            elif len(adj[k]) == 0:
                del adj[k]
                changed = True


def _trace_faces(coords, adj) -> list:
    """Trace every face as a vertex-key loop via the next-edge-clockwise rule.
    Bounded faces come out CCW; the unbounded face comes out CW."""
    # Sort each vertex's neighbours by angle (ascending).
    order: dict = {}
    for k, nbrs in adj.items():
        kx, ky = coords[k]
        order[k] = sorted(
            nbrs, key=lambda m: math.atan2(coords[m][1] - ky, coords[m][0] - kx)
        )

    def next_he(u, v):
        # Arriving at v from u: take the neighbour of v just clockwise from u.
        ring = order[v]
        idx = ring.index(u)
        return ring[idx - 1]  # previous in CCW-sorted == clockwise next

    visited: set = set()
    loops = []
    for u in adj:
        for v in adj[u]:
            if (u, v) in visited:
                continue
            loop = []
            cu, cv = u, v
            while (cu, cv) not in visited:
                visited.add((cu, cv))
                loop.append(cu)
                cu, cv = cv, next_he(cu, cv)
                if len(loop) > 100000:  # pathological guard
                    break
            if len(loop) >= 3:
                loops.append(loop)
    return loops


def _arrange(segments_3d, origin, normal):
    """Shared core: project, split, and trace. Returns
    ``(coords, full_adj, faces_xy, to3d)`` where ``full_adj`` is the split edge
    graph *before* dangling pruning and ``faces_xy`` is ``[(outer, [holes])]`` in
    plane coords. ``coords``/``faces_xy`` are empty when there's nothing to do."""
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
        return {}, {}, [], to3d

    coords, full_adj = _build_graph(segs)
    adj = {k: set(ns) for k, ns in full_adj.items()}  # copy; prune the copy
    _prune_dangling(adj)
    loops = _trace_faces(coords, adj)
    faces_xy = _classify(loops, coords)
    return coords, full_adj, faces_xy, to3d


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
    _coords, _adj, faces_xy, to3d = _arrange(segments_3d, origin, normal)
    return [
        ([to3d(p) for p in outer], [[to3d(p) for p in h] for h in holes])
        for outer, holes in faces_xy
    ]


def planar_rebuild(segments_3d, origin: QVector3D, normal: QVector3D):
    """Full planar rebuild: returns ``(edges_3d, faces_3d)`` where ``edges_3d`` is
    the complete split edge set (so nothing is lost, including spurs) and
    ``faces_3d`` is ``[(outer, [holes])]`` — exactly what the command re-adds."""
    coords, full_adj, faces_xy, to3d = _arrange(segments_3d, origin, normal)
    edges = []
    seen = set()
    for k, nbrs in full_adj.items():
        for m in nbrs:
            key = frozenset((k, m))
            if key in seen:
                continue
            seen.add(key)
            edges.append((to3d(coords[k]), to3d(coords[m])))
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
