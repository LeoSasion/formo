# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Intersect Faces (Edit ▸ Intersect Faces ▸ With Model / With
Selection / With Context): new edges wherever faces cross.

Nothing has to be a solid — this is the classic way to cut shapes
out of one another: intersect, then erase what is not wanted. The edges
land in the context being edited (outside the groups when the model is
the context, which is what makes them easy to separate), and they split
the faces of that context they run across.

The geometry: two planar faces cross along the line common to their two
planes; that line is clipped by each polygon (outer ring and holes, the
even-odd rule) and what both keep is the new edge. Coplanar faces do not
cross — nothing is drawn for them.
"""
from __future__ import annotations

from PySide6.QtGui import QVector3D

from core.triangulate import plane_axes

#: Below this a crossing is a point, not an edge.
_MIN_LEN = 1e-5


class _Poly:
    """A face in world space, ready for crossing tests."""

    __slots__ = ("n", "d", "lo", "hi", "u", "v", "rings2d")

    def __init__(self, rings: list, normal: QVector3D) -> None:
        self.n = normal.normalized()
        self.d = QVector3D.dotProduct(self.n, rings[0][0])
        xs = [p.x() for p in rings[0]]
        ys = [p.y() for p in rings[0]]
        zs = [p.z() for p in rings[0]]
        self.lo = (min(xs), min(ys), min(zs))
        self.hi = (max(xs), max(ys), max(zs))
        self.u, self.v = plane_axes(self.n)
        self.rings2d = [[(QVector3D.dotProduct(p, self.u),
                          QVector3D.dotProduct(p, self.v)) for p in ring]
                        for ring in rings]


def world_polys(face, xform=None) -> _Poly | None:
    """``face`` as a world-space polygon (through ``xform`` for a group)."""
    def w(p):
        return xform.map(p) if xform is not None else QVector3D(p)
    outer = [w(p) for p in face.vertices]
    if len(outer) < 3:
        return None
    holes = [[w(p) for p in h] for h in face.holes]
    n = _newell(outer)
    if n.length() < 1e-12:
        return None
    return _Poly([outer, *holes], n)


def _newell(pts) -> QVector3D:
    x = y = z = 0.0
    for i, a in enumerate(pts):
        b = pts[(i + 1) % len(pts)]
        x += (a.y() - b.y()) * (a.z() + b.z())
        y += (a.z() - b.z()) * (a.x() + b.x())
        z += (a.x() - b.x()) * (a.y() + b.y())
    return QVector3D(x, y, z)


def _qt_crossing_line(a: _Poly, b: _Poly):
    """World-space crossing line when the installed Qt supplies the arithmetic."""
    direction = QVector3D.crossProduct(a.n, b.n)
    if direction.length() < 1e-9:
        return None
    direction = direction.normalized()
    c = QVector3D.dotProduct(a.n, b.n)
    den = 1.0 - c * c
    if den < 1e-12:
        return None
    k1 = (a.d - b.d * c) / den
    k2 = (b.d - a.d * c) / den
    return a.n * k1 + b.n * k2, direction


def _project_line(face, origin, direction):
    dot = QVector3D.dotProduct
    return (dot(origin, face.u), dot(origin, face.v),
            dot(direction, face.u), dot(direction, face.v))


def _crossings(polys_a, polys_b, rows_a, rows_b) -> list:
    from core._native import native, qt_hypot

    if not len(rows_a):
        return []
    hypot = qt_hypot()
    if hypot is not None:
        def pack(polys):
            return [(id(p), p.n.toTuple(), p.d, p.u.toTuple(), p.v.toTuple(), p.rings2d)
                    for p in polys]

        right = None if polys_a is polys_b else pack(polys_b)
        crossings = native.face_crossings(pack(polys_a), right, rows_a, rows_b,
                                          hypot, _MIN_LEN)
        return [(QVector3D(*p), QVector3D(*q)) for p, q in crossings]

    # Qt supplies world and projected lines on builds with other vector
    # arithmetic. Both paths clip the rings with the same Rust kernel.
    starts = len(polys_a) if polys_a is not polys_b else 0
    rings = [p.rings2d for p in (polys_a + polys_b if starts else polys_a)]
    lines, jobs = [], []
    for i, j in zip(rows_a.tolist(), rows_b.tolist()):
        a, b = polys_a[i], polys_b[j]
        if a is b:
            continue
        line = _qt_crossing_line(a, b)
        if line is not None:
            lines.append(line)
            jobs.append((i, j + starts, _project_line(a, *line), _project_line(b, *line)))
    out = []
    clipped = native.clip_projected_crossings(rings, jobs)
    for (origin, direction), intervals in zip(lines, clipped, strict=True):
        for t0, t1 in intervals:
            p, q = origin + direction * t0, origin + direction * t1
            if (q - p).length() > _MIN_LEN:
                out.append((p, q))
    return out


def cross(a: _Poly, b: _Poly) -> list:
    """The crossing segments of two faces in world space."""
    import numpy as np

    row = np.zeros(1, dtype=np.int64)
    return _crossings([a], [b], row, row)


def _boxes(polys: list):
    import numpy as np
    lo = np.array([p.lo for p in polys], dtype=np.float64).reshape(-1, 3)
    hi = np.array([p.hi for p in polys], dtype=np.float64).reshape(-1, 3)
    return lo, hi


def _touching_rows(lo_a, hi_a, lo_b, hi_b, same: bool, eps: float = 1e-6):
    import numpy as np
    from core._native import native

    return native.touching_boxes(
        *(np.ascontiguousarray(x, dtype=np.float64)
          for x in (lo_a, hi_a, lo_b, hi_b)), bool(same), float(eps))


def intersect(polys_a: list, polys_b: list, same: bool = False,
              boxes_a=None, boxes_b=None) -> list:
    """Every crossing between a face of ``polys_a`` and one of ``polys_b``
    (``same``: the two lists are one, each pair once). The Rust box
    search passes overlapping rows to the crossing kernel in order.
    ``boxes_a``/``boxes_b``: the ``_boxes`` of each list, when the
    caller already has them."""
    if not polys_a or not polys_b:
        return []
    lo_a, hi_a = boxes_a if boxes_a is not None else _boxes(polys_a)
    if same:
        lo_b, hi_b = lo_a, hi_a
        ia = ib = None
    else:
        import numpy as np
        lo_b, hi_b = boxes_b if boxes_b is not None else _boxes(polys_b)
        # Only the faces that reach the OTHER side's whole box can cross
        # it: a big object (a pavement under a thousand others) is cut
        # down to the few faces near each neighbour before the pair test.
        eps = 1e-6
        ia = np.nonzero(np.all((lo_a <= hi_b.max(axis=0) + eps)
                               & (hi_a >= lo_b.min(axis=0) - eps), axis=1))[0]
        if not len(ia):
            return []
        lo_a, hi_a = lo_a[ia], hi_a[ia]
        ib = np.nonzero(np.all((lo_b <= hi_a.max(axis=0) + eps)
                               & (hi_b >= lo_a.min(axis=0) - eps), axis=1))[0]
        if not len(ib):
            return []
        lo_b, hi_b = lo_b[ib], hi_b[ib]
    rows_a, rows_b = _touching_rows(lo_a, hi_a, lo_b, hi_b, same)
    if len(rows_a) and ia is not None:
        # Only transfer the faces retained by the two side-wide boxes.
        polys_a = [polys_a[i] for i in ia.tolist()]
        polys_b = [polys_b[i] for i in ib.tolist()]
    return _dedupe(_crossings(polys_a, polys_b, rows_a, rows_b))


def _dedupe(segs: list, tol: float = 1e-6) -> list:
    seen = set()
    out = []
    for p, q in segs:
        k1 = tuple(round(c / tol) for c in p.toTuple())
        k2 = tuple(round(c / tol) for c in q.toTuple())
        key = (k1, k2) if k1 <= k2 else (k2, k1)
        if key in seen:
            continue
        seen.add(key)
        out.append((p, q))
    return out


# ---- What takes part ----------------------------------------------------------

def polys_of(entities) -> list:
    """World polygons for a mix of loose faces and groups/components."""
    from core.group import Group, iter_placements
    from core.mesh import Face
    out = []
    for e in entities:
        if isinstance(e, Face):
            p = world_polys(e)
            if p is not None:
                out.append(p)
        elif isinstance(e, Group):
            for g, xf in iter_placements(e):
                for f in g.mesh.faces:
                    p = world_polys(f, xf)
                    if p is not None:
                        out.append(p)
    return out


WITH_MODEL, WITH_SELECTION, WITH_CONTEXT = "model", "selection", "context"


def segments_for(scene, mode: str) -> list:
    """The crossing segments Intersect Faces would add, for ``mode``:

    * **model** — the selection against everything it touches (the whole
      context and every group in it),
    * **selection** — only the selected things against each other,
    * **context** — the selection against the rest of the context being
      edited (inside a group: its own geometry)."""
    from core.group import Group
    from core.mesh import Face
    sel = [e for e in scene.selection if isinstance(e, (Face, Group))]
    if not sel:
        return []
    mine = polys_of(sel)
    if mode == WITH_SELECTION:
        return intersect(mine, mine, same=True)
    selected = set(map(id, sel))
    rest = [f for f in scene.mesh.faces if id(f) not in selected]
    if mode == WITH_MODEL:
        owner = scene.edit_group
        kids = (getattr(owner, "children", None) or []) if owner is not None \
            else scene.groups
        rest += [g for g in kids if id(g) not in selected]
    others = polys_of(rest)
    if mode == WITH_MODEL:
        # The selection is part of the model: Select All + With Model is the
        # usual way to cut everything against everything, and taking the
        # selection out of «the rest» left nothing to cut against (#541).
        return _dedupe(intersect(mine, others)
                       + intersect(mine, mine, same=True))
    return intersect(mine, others)
