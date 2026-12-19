# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Polygon triangulation, including polygons with holes.

The renderer and the face picker both need triangles, and a face that has
been divided by inner loops (a "donut", or a wall with a window *and* a door)
cannot be fan-triangulated. This module turns an outer loop plus zero or more
hole loops into a triangle list, working in the face's own plane.

The holed / concave path is a faithful port of the **earcut** ear-clipping
algorithm (Mapbox, ISC license), which is robust to the cases a hand-rolled
bridge is not: several holes, holes at the same height, axis-aligned edges,
and coincident points. Convex hole-free faces keep a trivial O(n) fan.

Projection uses QVector3D. The required engine clips 2D rings.
"""
from __future__ import annotations

from typing import Optional

from PySide6.QtGui import QVector3D

Point2 = tuple[float, float]
Tri3 = tuple[QVector3D, QVector3D, QVector3D]

_EPS = 1e-9


def plane_axes(normal: QVector3D) -> tuple[QVector3D, QVector3D]:
    """Two orthonormal in-plane axes derived from a plane normal.

    ``u`` is world +X projected onto the plane (or +Y when the normal is
    nearly +X, to avoid the degenerate projection); ``v = normal × u``.
    """
    n = normal.normalized()
    ref = QVector3D(1.0, 0.0, 0.0)
    u = ref - n * QVector3D.dotProduct(ref, n)
    if u.length() < 0.1:
        ref = QVector3D(0.0, 1.0, 0.0)
        u = ref - n * QVector3D.dotProduct(ref, n)
    u = u.normalized()
    v = QVector3D.crossProduct(n, u).normalized()
    return u, v


def _cross3(o: Point2, a: Point2, b: Point2) -> float:
    return (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])


def is_convex(poly: list[Point2]) -> bool:
    """Whether a simple 2D polygon is convex — every turn goes the same way.

    Collinear vertices (a split point left on a straight edge) are ignored, so
    a rectangle that gained a mid-edge vertex still counts as convex and keeps
    the cheap fan path. Triangles are trivially convex.
    """
    n = len(poly)
    if n < 4:
        return True
    sign = 0
    for i in range(n):
        cr = _cross3(poly[i], poly[(i + 1) % n], poly[(i + 2) % n])
        if cr > _EPS:
            if sign < 0:
                return False
            sign = 1
        elif cr < -_EPS:
            if sign > 0:
                return False
            sign = -1
    return True


def _newell(vertices: list[QVector3D]) -> QVector3D:
    n = QVector3D(0.0, 0.0, 0.0)
    count = len(vertices)
    for i in range(count):
        c = vertices[i]
        nx = vertices[(i + 1) % count]
        n = n + QVector3D(
            (c.y() - nx.y()) * (c.z() + nx.z()),
            (c.z() - nx.z()) * (c.x() + nx.x()),
            (c.x() - nx.x()) * (c.y() + nx.y()),
        )
    return _unit_newell(n)


def _unit_newell(n: QVector3D) -> QVector3D:
    """Normalize a triangulation area vector with Qt's short-vector rule."""
    if n.length() < 1e-9:
        return QVector3D(0.0, 0.0, 1.0)
    return n.normalized()


def earcut(points: list[Point2], hole_indices: Optional[list[int]] = None) -> list[tuple[int, int, int]]:
    """Triangulate the polygon described by ``points`` + ``hole_indices``.

    ``points`` is the outer ring followed by each hole's vertices; each entry
    of ``hole_indices`` is the start offset of a hole. Returns triangles as
    triples of indices into ``points``, in the core's clipping order.
    """
    from core._native import require
    return require().earcut_rows(points, list(hole_indices or []))


# ---- public entry point ----------------------------------------------------

def triangulate(
    outer: list[QVector3D],
    holes: Optional[list[list[QVector3D]]] = None,
    normal: Optional[QVector3D] = None,
) -> list[Tri3]:
    """Triangulate ``outer`` (a planar loop) minus ``holes``.

    Returns a list of 3D triangles. A convex hole-free loop fans in O(n);
    anything concave or holed goes through earcut.
    """
    if len(outer) < 3:
        return []
    holes = [h for h in (holes or []) if len(h) >= 3]
    if normal is None:
        normal = _newell(outer)

    u, v = plane_axes(normal)
    origin = outer[0]

    def proj(p: QVector3D) -> Point2:
        rel = p - origin
        return (QVector3D.dotProduct(rel, u), QVector3D.dotProduct(rel, v))

    if not holes and is_convex([proj(p) for p in outer]):
        return [(outer[0], outer[i], outer[i + 1]) for i in range(1, len(outer) - 1)]

    master3: list[QVector3D] = list(outer)
    pts2: list[Point2] = [proj(p) for p in outer]
    hole_indices: list[int] = []
    for h in holes:
        hole_indices.append(len(master3))
        master3.extend(h)
        pts2.extend(proj(p) for p in h)

    tris = earcut(pts2, hole_indices)
    return [(master3[a], master3[b], master3[c]) for a, b, c in tris]
