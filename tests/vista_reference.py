# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Original Python reference for vector face projection and occlusion tests."""
from __future__ import annotations

import numpy as np

from core import progress as _progress
from core.vista_caras import _area, _section, _K, _MIN_AREA_MM2


def _clip_ring_to_section(pts, plane):
    """Sutherland–Hodgman of a world ring against the kept side of the
    section (``plane.side(p) <= 0``)."""
    n = np.array([plane.normal.x(), plane.normal.y(), plane.normal.z()])
    c = float(n @ np.array([plane.point.x(), plane.point.y(),
                            plane.point.z()]))
    d = pts @ n - c
    if (d <= 1e-9).all():
        return pts
    if (d > 1e-9).all():
        return pts[:0]
    out = []
    for i in range(len(pts)):
        j = (i + 1) % len(pts)
        if d[i] <= 1e-9:
            out.append(pts[i])
        if (d[i] <= 1e-9) != (d[j] <= 1e-9):
            t = d[i] / (d[i] - d[j])
            out.append(pts[i] + (pts[j] - pts[i]) * t)
    return np.asarray(out).reshape(-1, 3)


# ── The walk ────────────────────────────────────────────────────────────────

def _face_geometry_py(items, camera, proj, sp):
    from PySide6.QtGui import QVector3D
    out = []
    for face, m, _paint, _layer in items:
        loops = [face.vertices] + list(face.holes or [])
        if m is not None:
            loops = [[m.map(QVector3D(p)) for p in ring] for ring in loops]
        world = [np.array([(p.x(), p.y(), p.z()) for p in ring],
                          dtype=np.float64) for ring in loops]
        if len(world[0]) < 3:
            out.append(None)
            continue
        normal = _newell(world[0])
        if normal is None:
            out.append(None)
            continue
        if m is not None and _mirrors(m):
            # A mirrored placement turns the loop round; its front is
            # still the side the mesh's own normal points to.
            normal = -normal
        if sp is not None:
            world = [_clip_ring_to_section(r, sp) for r in world]
            world = [r for r in world if len(r) >= 3]
            if not world or len(world[0]) < 3:
                out.append(None)
                continue
        centre = world[0].mean(axis=0)
        back = proj.facing_back(normal, centre)
        rings2, depths = [], []
        for r in world:
            xy, dz = proj.ring(r)
            if len(xy) >= 3:
                rings2.append(xy)
                depths.append(dz)
        near = (_nearness_plane(rings2, depths, camera.perspective)
                if rings2 else None)
        if near is None:
            rings2, depths = [], []
        out.append((world, rings2, depths, normal, back, near))
    return out


def _nearness_plane(rings, depths, perspective: bool):
    """How near the face is at each point of the drawing, as an affine
    ``(a, b, c)``: ``a·x + b·y + c`` grows toward the eye. A plane's depth
    is affine in the drawing in parallel; in perspective its reciprocal is
    (what perspective-correct interpolation rests on). Fitted through the
    projected corners; ``None`` for a face seen edge-on."""
    xy = np.concatenate(rings)
    dz = np.concatenate(depths)
    q = 1.0 / dz if perspective else -dz
    if abs(sum(_area(r) for r in rings[:1])) < 1e-12:
        return None
    A = np.column_stack([xy, np.ones(len(xy))])
    sol, *_ = np.linalg.lstsq(A, q, rcond=None)
    return tuple(float(v) for v in sol)


def _newell(ring):
    """The unit normal of a world ring (its loop order), or ``None``."""
    nxt = np.roll(ring, -1, axis=0)
    n = np.array([
        ((ring[:, 1] - nxt[:, 1]) * (ring[:, 2] + nxt[:, 2])).sum(),
        ((ring[:, 2] - nxt[:, 2]) * (ring[:, 0] + nxt[:, 0])).sum(),
        ((ring[:, 0] - nxt[:, 0]) * (ring[:, 1] + nxt[:, 1])).sum()])
    ln = float(np.linalg.norm(n))
    return n / ln if ln > 1e-12 else None


def _mirrors(m) -> bool:
    a = np.array(m.data(), dtype=np.float64).reshape(4, 4, order="F")
    return float(np.linalg.det(a[:3, :3])) < 0.0


#: How many covers are joined at a time before they are taken away.
_COVER_BATCH = 128


def _take_away(visible, covers):
    """``visible`` less the union of ``covers``, taken away a batch of
    them at a time, and no further once nothing is left.

    The ground of a plaza seen whole has thousands of faces in front of
    it: one union of 5 000 regions was nearly half a second, and 190 such
    faces were 83 s of the SVG export; batch by batch, taken from what is
    left, 2.4 s. Up to one batch it is the single union as before."""
    if not covers:
        return visible
    from manifold3d import CrossSection, OpType
    for at in range(0, len(covers), _COVER_BATCH):
        visible = visible - CrossSection.batch_boolean(
            covers[at:at + _COVER_BATCH], OpType.Add)
        if visible.is_empty():
            break
    return visible


#: How many of the biggest faces in front of a face are tried first, on
#: their own, to find it hidden.
_HIDE_TRY = 6


def _hidden_by_the_biggest(visible, in_front, box_area, region) -> bool:
    """Whether the few biggest faces wholly in front of a face already
    hide all of it (``visible``) — then all of them hide it too, and
    neither the rest nor their union is needed.

    A plaza seen whole is 90 000 faces, 61 000 of them out of sight under
    a roof, a slab, a wall: the union of everything in front of each was
    two minutes of the SVG export. A roof alone hides what it covers."""
    if not len(in_front):
        return False
    if len(in_front) > _HIDE_TRY:
        order = np.argsort(-box_area[in_front], kind="stable")
        in_front = in_front[order[:_HIDE_TRY]]
    tried = [region(j) for j in in_front.tolist()]
    if len(tried) == 1:
        cover = tried[0]
    else:
        from manifold3d import CrossSection, OpType
        cover = CrossSection.batch_boolean(tried, OpType.Add)
    return (visible - cover).is_empty()


class _OverlapGrid:
    """Which opaque faces' boxes overlap a face's box in the drawing —
    the same answer as testing it against every face, from a grid of
    cells instead.

    Testing every face against every other was 90 000 × 90 000 box tests
    for a plaza seen whole: five minutes of a frozen window exporting the
    view as SVG. A face is filed under each cell its box touches; one too
    big for the grid (the ground, a roof) is kept aside and tested against
    every face, as before. Two boxes that overlap share a point, so they
    share the cell of that point: no overlap is missed."""

    #: Cells a face may cover before it counts as big.
    BIG_CELLS = 64

    def __init__(self, lo, hi, opaque) -> None:
        self.lo, self.hi, self.opaque = lo, hi, opaque
        n = len(lo)
        ext = np.maximum(hi[:, :2] - lo[:, :2], 0.0)
        side = float(np.median(np.max(ext, axis=1))) if n else 0.0
        whole = float(max(np.max(hi[:, :2]) - np.min(lo[:, :2]), 1e-12))
        # About one face per cell: the median face's size, not finer than
        # a thousandth of the drawing.
        self.cell = max(side, whole * 1e-3, 1e-12)
        self.origin = np.min(lo[:, :2], axis=0)
        self.c_lo = np.floor((lo[:, :2] - self.origin) / self.cell).astype(
            np.int64)
        self.c_hi = np.floor((hi[:, :2] - self.origin) / self.cell).astype(
            np.int64)
        count = (self.c_hi - self.c_lo + 1).prod(axis=1)
        self.is_big = count > self.BIG_CELLS
        self.big = np.flatnonzero(opaque & self.is_big)
        cells: dict = {}
        for j in np.flatnonzero(opaque & ~self.is_big):
            _progress.tick()
            x0, y0 = self.c_lo[j]
            x1, y1 = self.c_hi[j]
            for cx in range(x0, x1 + 1):
                for cy in range(y0, y1 + 1):
                    cells.setdefault((cx, cy), []).append(j)
        self.cells = {k: np.array(v, dtype=np.int64)
                      for k, v in cells.items()}
        self.every = np.flatnonzero(opaque)

    def _test(self, i, cand):
        lo, hi = self.lo, self.hi
        a_lo, a_hi = lo[i], hi[i]
        keep = ((lo[cand, 0] < a_hi[0]) & (hi[cand, 0] > a_lo[0])
                & (lo[cand, 1] < a_hi[1]) & (hi[cand, 1] > a_lo[1])
                & (cand != i))
        return cand[keep]

    def overlapping(self, i):
        """The opaque faces, other than ``i``, whose boxes overlap face
        ``i``'s, in increasing order."""
        if self.is_big[i]:
            return self._test(i, self.every)
        x0, y0 = self.c_lo[i]
        x1, y1 = self.c_hi[i]
        cells = self.cells
        found = [self._test(i, self.big)]
        for cx in range(x0, x1 + 1):
            for cy in range(y0, y1 + 1):
                there = cells.get((cx, cy))
                if there is not None:
                    found.append(self._test(i, there))
        if len(found) == 2:
            return np.sort(np.concatenate(found))
        return np.unique(np.concatenate(found))


def _visible_parts_py(faces):
    """Each face cut down to what nothing in front of it covers.

    Exact for flat faces, in no particular order: where another opaque
    face B overlaps A in the drawing, the line along which B passes in
    front of A is where their nearness planes (:func:`_nearness_plane`)
    cross, so the part of B that hides A is B clipped to one side of that
    line. A sorting by depth gets thin slabs, a floor under what stands on
    it and faces that cross each other wrong; this does not. Coplanar faces
    that overlap: the earlier one wins. A see-through face hides nothing.

    Faces with nothing left are dropped. The opaque ones never overlap
    after this; the see-through ones come last, far to near, so drawn in
    order they land over what they let through."""
    items = []
    for f in faces:
        _progress.tick()
        mins = np.min([r.min(axis=0) for r in f.rings], axis=0)
        maxs = np.max([r.max(axis=0) for r in f.rings], axis=0)
        items.append((f, mins, maxs))
    if not items:
        return []
    lo = np.array([it[1] for it in items])
    hi = np.array([it[2] for it in items])
    opaque = np.array([it[0].opacity >= 0.999 for it in items])
    whole = [it[0].rings for it in items]     # before any is cut down
    span = float(max(np.max(hi - lo), 1e-9))
    min_area = _MIN_AREA_MM2 * 1e-6           # mm² → m²
    near_by = _OverlapGrid(lo, hi, opaque)
    nearness = np.array([it[0].extra["near"] for it in items],
                        dtype=np.float64)
    box_area = (hi[:, 0] - lo[:, 0]) * (hi[:, 1] - lo[:, 1])
    # A face whole, as a region: made once, not once per face it covers
    # (a plaza seen whole is millions of such pairs).
    regions: dict = {}

    def region(j):
        r = regions.get(j)
        if r is None:
            r = regions[j] = _section(whole[j])
        return r

    out = []
    n = len(items)
    for i, (fa, a_lo, a_hi) in enumerate(items):
        _progress.tick(i / n)
        overlap = near_by.overlapping(i)
        visible = region(i)
        qa = nearness[i]
        # Nearness differences below this are "the same plane": a
        # millionth of the drawing's size (metres in parallel, the
        # reciprocal of the distance in perspective).
        tol = 1e-6 * max(1.0, abs(qa[2]), abs(qa[0]) * span,
                         abs(qa[1]) * span)
        cx = np.array([a_lo[0], a_hi[0], a_hi[0], a_lo[0]])
        cy = np.array([a_lo[1], a_lo[1], a_hi[1], a_hi[1]])
        # Where each overlapping B stands against A at the four corners
        # of A's box, all of them at once (> 0: B nearer).
        dq = nearness[overlap] - qa
        at = (cx[None, :] * dq[:, 0:1] + cy[None, :] * dq[:, 1:2]
              + dq[:, 2:3])
        same = (np.abs(at) <= tol).all(axis=1)          # the same plane
        behind = ~same & (at <= tol).all(axis=1)        # B behind A here
        front = ~same & ~behind & (at > tol).all(axis=1)  # B in front
        kind = np.where(same, np.where(overlap > i, 0, 1),
                        np.where(behind, 0, np.where(front, 1, 2)))
        if _hidden_by_the_biggest(visible, overlap[kind == 1], box_area,
                                  region):
            continue
        covers = []
        for j, k, d in zip(overlap[kind > 0].tolist(), kind[kind > 0],
                           dq[kind > 0]):
            if k == 1:                       # B covers A whole here
                covers.append(region(j))
                continue
            # A neighbour sharing an edge clips to a sliver of no area
            # along it: nothing to take away.
            rings_b = whole[j]
            part = [c for c in (_clip_half(r, d) for r in rings_b)
                    if len(c) >= 3 and abs(_area(c)) >= min_area]
            if len(part) == len(rings_b) and all(
                    c is r for c, r in zip(part, rings_b)):
                covers.append(region(j))     # all of B: the region made
            elif part:
                covers.append(_section(part))
        visible = _take_away(visible, covers)
        rings = [np.asarray(p, dtype=np.float64) / _K
                 for p in visible.to_polygons()]
        rings = [r for r in rings if len(r) >= 3
                 and abs(_area(r)) >= min_area]
        if rings:
            fa.rings = rings
            out.append(fa)
    # Opaque first (they do not overlap: any order), then the see-through
    # ones far to near.
    out.sort(key=lambda f: (f.opacity < 0.999, -f.depth))
    return out


def _clip_half(ring, dq):
    """The part of the plane ring where ``dq[0]·x + dq[1]·y + dq[2] > 0``
    (Sutherland–Hodgman against one line)."""
    v = ring @ dq[:2] + dq[2]
    keep = v > 0.0
    if keep.all():
        return ring
    if not keep.any():
        return ring[:0]
    # Corner k, if kept, then where edge k → k+1 crosses the line, if it
    # does: all corners at once (millions of rings in a big model's SVG).
    nxt = np.concatenate((ring[1:], ring[:1]))
    v_n = np.concatenate((v[1:], v[:1]))
    cross = keep != np.concatenate((keep[1:], keep[:1]))
    t = v[cross] / (v[cross] - v_n[cross])
    here = ring[cross]
    cut = here + (nxt[cross] - here) * t[:, None]
    count = keep.astype(np.intp) + cross
    start = np.cumsum(count) - count
    out = np.empty((int(count.sum()), ring.shape[1]), dtype=np.float64)
    out[start[keep]] = ring[keep]
    out[start[cross] + keep[cross]] = cut
    return out

def compact_geometry(*args):
    """Use the reference projection in the same workbench face walk."""
    geometry = []
    projected = []
    for row in _face_geometry_py(*args):
        if row is None:
            geometry.append(None)
            continue
        world, rings, samples, normal, back, near = row
        depth = None
        if near is not None:
            projected.append(rings)
            depth = float(np.concatenate(samples).mean())
        geometry.append((world, normal, back, near, depth))
    return geometry, projected


def clip_by_reference(faces, projection):
    """The same reference clipper for both sets of input polygons."""
    if isinstance(projection, list):
        projected = projection
    else:
        pc, pro, pfo, _ = projection
        projected = [[pc[pro[k]:pro[k + 1]] for k in range(a, b)]
                     for a, b in zip(pfo, pfo[1:])]
    assert len(faces) == len(projected)
    for face, rings in zip(faces, projected):
        face.rings = rings
    return _visible_parts_py(faces)


def unpack(batch):
    """Rebuild projected records including the individual depth samples."""
    kept, back, normal, near, _depth, wc, wro, wfo, pc, pd, pro, pfo = batch
    out = []
    for i in range(len(kept)):
        if kept[i] == 0:
            out.append(None)
            continue
        world = [wc[wro[r]:wro[r + 1]] for r in range(wfo[i], wfo[i + 1])]
        if kept[i] == 1:
            out.append((world, [], [], normal[i], bool(back[i]), None))
            continue
        rings = [pc[pro[r]:pro[r + 1]] for r in range(pfo[i], pfo[i + 1])]
        samples = [pd[pro[r]:pro[r + 1]] for r in range(pfo[i], pfo[i + 1])]
        out.append((world, rings, samples, normal[i], bool(back[i]), tuple(near[i])))
    return out
