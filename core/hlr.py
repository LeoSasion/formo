# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Hidden-line removal for the sheet composer (C4, docs/composer-plan.md).

Given the scene and a parallel camera, produce the VISIBLE portions of the
model's edges as true 2D vector segments — what a drafter would ink. The
math is EXACT, not sampled: along each projected edge, the region occluded
by one triangle is the intersection of four linear inequalities in the
edge parameter t (three half-planes of the triangle's convex projection
plus the depth comparison, all linear under a parallel projection), so
every (edge, triangle) pair contributes one exact interval; visibility is
[0,1] minus their union.

Self-occlusion needs no adjacency bookkeeping: an edge lies in the plane
of each face it bounds, so the depth difference e(t) is ~0 across the
whole edge and never beats the epsilon.

Curved surfaces: a soft edge is included only when its faces straddle the
view (one toward the camera, one away) — the same silhouette rule the
viewport draws with; soft edges with a single face are open boundaries
and always profile.

Geometry kernels work over NumPy arrays and the native Rust engine.
Qt types appear while reading the scene and camera.
"""
from __future__ import annotations

import math
from itertools import chain

import numpy as np

from core import progress as _progress
from core._native import require

#: Merge tolerance for the union of occluded intervals, in edge-parameter
#: units — gaps smaller than this are drafting dust, not visibility.
_T_EPS = 1e-6


# ── Camera basis ────────────────────────────────────────────────────────────

def camera_basis(camera):
    """Right/up/forward unit vectors + eye, as NumPy rows, from an
    OrbitCamera (same derivation as its lookAt)."""
    eye = camera.eye()
    e = np.array([eye.x(), eye.y(), eye.z()], dtype=np.float64)
    t = np.array([camera.target.x(), camera.target.y(),
                  camera.target.z()], dtype=np.float64)
    up_v = camera.up_vector() if hasattr(camera, "up_vector") else camera.up
    up = np.array([up_v.x(), up_v.y(), up_v.z()],
                  dtype=np.float64)
    f = t - e
    f /= max(np.linalg.norm(f), 1e-12)
    r = np.cross(f, up)
    r /= max(np.linalg.norm(r), 1e-12)
    u = np.cross(r, f)
    return e, r, u, f


def _to_cam(points: np.ndarray, eye, right, up, fwd) -> np.ndarray:
    """World (N,3) → camera space (N,3): x right, y up, z = depth AWAY
    from the camera (bigger = farther)."""
    d = points - eye
    return np.stack([d @ right, d @ up, d @ fwd], axis=1)


# ── Scene collection ────────────────────────────────────────────────────────

_tick = _progress.tick


def collect_geometry(scene, layers: bool = False, *, arrays: bool = False):
    """World-space triangles (T,3,3) and edge segments (E,2,3) of every
    visible, non-billboard entity; instance groups are baked through their
    transform. Soft edges come back separately with their two face normals
    (silhouette test happens per view).

    ``layers=True`` also returns, for every hard and soft edge, the layer
    its line is inked with on a sheet — its own, else the nearest
    container's that has one (the insides of an object follow the object)
    — and the same for every
    triangle, whose layer its section cut is inked and filled with:
    ``(tris, hard, soft, hard_layers, soft_layers, tri_layers)``.

    With ``arrays=True``, return the same arrays as ``Viewport.hlr_geometry``,
    keeping positions and soft normals separate.

    The hard and soft edges of a folded group still take the top-level
    object's layer: the fold welds them, so a shared edge no longer knows
    which placement it came from — only the triangles carry the nearest
    container's layer there (#1503)."""
    import sys

    from core._native import qt_hypot
    from core import mesh as _mesh
    from core.group import (DrawingPlanCache, Group, drawing_part, drawing_world_plan,
                            repeated_part, template_source, visible_placements, world_mesh)
    from core.layers import DEFAULT_LAYER, layer_of
    from core.profile_edges import edge_normal_sign

    point_parts, ring_starts, face_starts = [], [0], [0]
    hard_parts, soft_parts, adjacent_parts, sign_parts = [], [], [], []
    hard_l, soft_l, face_l = [], [], []
    hypot = qt_hypot()
    document_id = getattr(scene, "document_id", None)
    cache = getattr(scene, "_drawing_world_plans", None)
    if cache is None or cache.document_id != document_id:
        cache = DrawingPlanCache(document_id)
        getattr(scene, "__dict__", {})["_drawing_world_plans"] = cache
    qt_normals, qt_projection = [], []
    if hypot is None:
        from core.mesh import Face, Vertex
        from core.triangulate import plane_axes

    def project_face(normal, rings):
        qt_normals.append(normal.toTuple())
        u, v = plane_axes(normal)
        origin = rings[0][0] if len(rings[0]) else QVector3D()
        for ring in rings:
            for point in ring:
                p = point - origin
                qt_projection.append((QVector3D.dotProduct(p, u),
                                      QVector3D.dotProduct(p, v)))

    def eat_mesh(mesh, visible, owner=DEFAULT_LAYER, owners=None, *, loose=False):
        points, hard, soft, adjacent, signs = [], [], [], [], []
        # A listener can move a vertex as we walk. Preserve the original
        # first-read timing for those calls and other custom sources.
        indexed = (type(mesh) is _mesh.Mesh
                   and type(mesh.faces) is list and type(mesh.edges) is list
                   and len(mesh.faces) + len(mesh.edges) >= 128
                   and stable() and _mesh.plain_mesh_rows(mesh))
        tagged = indexed and loose and not scene._edit_stack
        if tagged:
            visible = scene._visible_mesh_layer()
        point_offset = ring_starts[-1]
        first_face = len(face_starts) - 1
        windings = {}
        pairs = []
        face_rows = {}
        vertex_positions = {}

        def position(vertex):
            xyz = vertex_positions.get(vertex)
            if xyz is None:
                xyz = vertex_positions[vertex] = vertex.position.toTuple()
            return xyz

        for i, face in enumerate(mesh.faces):
            if not indexed:
                _progress.tick()
            shown = visible(face)
            if not shown:
                continue
            face_rows[face] = len(face_starts) - 1
            if layers:
                own = shown if tagged else layer_of(face)
                face_l.append(own if own != DEFAULT_LAYER else (
                    owners[i] if owners is not None else owner))
            rings = ((face.loop, *(h for h in face.hole_loops if len(h) >= 3))
                     if face.hole_loops else (face.loop,))
            if hypot is None:
                project_face(face.normal(), [[vertex.position for vertex in r]
                                             for r in rings])
            for ring in rings:
                points.extend(ring if indexed else map(position, ring))
                ring_starts.append(point_offset + len(points))
            face_starts.append(len(ring_starts) - 1)
        for e in mesh.edges:
            hidden = e.hidden if indexed else getattr(e, "hidden", False)
            if hidden or not (shown := visible(e)):
                continue
            if layers:
                own = shown if tagged else layer_of(e)
                tag = own if own != DEFAULT_LAYER else owner
            is_soft = e.soft if indexed else getattr(e, "soft", False)
            if is_soft:
                if indexed and len(e.faces) == 2:
                    a = face_rows.get(e.faces[0], -1)
                    b = face_rows.get(e.faces[1], -1)
                    if a < 0:
                        if b < 0:
                            continue
                        a, b = b, -1
                else:
                    fs = [face_rows[f] for f in e.faces if f in face_rows]
                    if not fs:
                        continue
                    a, b = fs[0], fs[1] if len(fs) > 1 else -1
                row = (a, b)
                adjacent.append(row)
                if indexed:
                    soft.extend((e.v0, e.v1))
                    if b < 0 or len(e.faces) != 2:
                        pairs.append((a - first_face, -1))
                    else:
                        pairs.append((a - first_face, b - first_face) if first_face else row)
                else:
                    soft.append((position(e.v0), position(e.v1)))
                    signs.append(edge_normal_sign(e, windings) if b >= 0 else 1)
                if layers:
                    soft_l.append(tag)
            else:
                if indexed:
                    hard.extend((e.v0, e.v1))
                else:
                    hard.append((position(e.v0), position(e.v1)))
                if layers:
                    hard_l.append(tag)

        if indexed:
            # Number by first appearance, including detached face vertices
            # and loose wires. Keep face corners single and edges double.
            start = len(points)
            end = start + len(hard)
            points.extend(hard)
            points.extend(soft)
            winding = None
            if pairs:
                first_ring = face_starts[first_face]
                if first_face:
                    winding = ([i - point_offset for i in ring_starts[first_ring:]],
                               [i - first_ring for i in face_starts[first_face:]], pairs, hypot)
                else:
                    winding = (ring_starts, face_starts, pairs, hypot)
            corners, lines, curves, signs = require().drawing_mesh_rows(
                points, start, end, winding)
            point_parts.append(corners)
            hard_parts.append(lines)
            soft_parts.append(curves)
        else:
            point_parts.append(np.fromiter(chain.from_iterable(points), np.float32,
                                           count=3 * len(points)).reshape(-1, 3))
            for target, edges in ((hard_parts, hard), (soft_parts, soft)):
                scalars = chain.from_iterable(chain.from_iterable(edges))
                target.append(np.fromiter(scalars, np.float64,
                                          count=6 * len(edges)).reshape(-1, 2, 3))
        adjacent_parts.append(np.asarray(adjacent, dtype=np.int64).reshape(-1, 2))
        sign_parts.append(np.asarray(signs, dtype=np.int8))

    # A contiguous run of array placements can share one point and edge
    # buffer. Drain before another geometry source to keep exact face,
    # layer and normal order, even with mixed editable and deferred groups.
    batch = None

    def flush_plans():
        nonlocal batch
        if batch is None:
            return
        points, rings, faces, hard, soft, adjacent, signs = batch.take()
        point_parts.append(points)
        ring_starts.extend(rings)
        face_starts.extend(faces)
        hard_parts.append(hard)
        soft_parts.append(soft)
        adjacent_parts.append(adjacent)
        sign_parts.append(signs)
        batch = None

    def drawing_batch():
        nonlocal batch
        if batch is None:
            batch = require().HlrPlanBatch(
                ring_starts[-1], len(ring_starts) - 1, len(face_starts) - 1)
        return batch

    def eat_plan(plan, attributes, owners, owner):
        if (len(attributes) >= 128 and _progress._report is None
                and _progress.tick is _tick):
            mask = bytes([not attrs.get("hidden") for attrs in attributes])
        else:
            # A callback may cancel the export or change the next row.
            flags = []
            for attrs in attributes:
                _progress.tick()
                flags.append(not attrs.get("hidden"))
            mask = bytes(flags)
        edge_key = (hypot, mask)
        saved = plan.extra.get("drawing_edges")
        missing = saved is None or saved[0] != edge_key
        if missing and not require().drawing_marked(plan.soft, plan.hidden):
            # No soft normals or hidden rows. None denotes every edge in
            # its existing order, including free wires with no faces.
            saved = plan.extra["drawing_edges"] = (edge_key, None)
            missing = False
        if missing or hypot is None:
            visible = np.frombuffer(mask, dtype=bool)
            face_offsets = np.concatenate(([0], np.cumsum(plan.ring_counts)))
            ring_offsets = np.concatenate(([0], np.cumsum(plan.ring_sizes)))
            points = plan.pos.astype(np.float32)
        qt_reverse = None
        if hypot is None:
            def ring_vectors(row):
                corners = plan.corners[ring_offsets[row]:ring_offsets[row + 1]]
                return [QVector3D(*p) for p in points[corners].tolist()]

            def ring_normal(vectors):
                return Face([Vertex(p) for p in vectors]).normal()

            qt_reverse = np.zeros(len(plan.ring_sizes), dtype=bool)
            for lo, hi in zip(face_offsets[:-1], face_offsets[1:]):
                if hi - lo > 1:
                    n = ring_normal(ring_vectors(lo))
                    for row in range(lo + 1, hi):
                        hn = ring_normal(ring_vectors(row))
                        qt_reverse[row] = QVector3D.dotProduct(hn, n) > 0
            for face in np.flatnonzero(visible):
                lo, hi = face_offsets[face:face + 2]
                outer = ring_vectors(lo)
                rings = [outer] + [ring_vectors(row) for row in range(lo + 1, hi)
                                   if plan.ring_sizes[row] >= 3]
                project_face(ring_normal(outer), rings)

        if missing:
            edges = require().drawing_edge_rows(
                points, (plan.corners, ring_offsets, face_offsets),
                (plan.edges, plan.ef_start, plan.ef_face, plan.soft, plan.hidden),
                visible, hypot, qt_reverse)
            saved = plan.extra["drawing_edges"] = (edge_key, edges)
        drawing_batch().append(
            plan.pos, (plan.corners, plan.ring_sizes, plan.ring_counts),
            plan.edges, mask, saved[1])
        if layers:
            for i, draw in enumerate(mask):
                if draw:
                    own = attributes[i].get("layer") or DEFAULT_LAYER
                    inherited = owner if owners is None else owners[i]
                    face_l.append(own if own != DEFAULT_LAYER else inherited)
            if saved[1] is None:
                if owners is None:
                    hard_l.extend(tag if tag and tag != DEFAULT_LAYER else owner
                                  for tag in plan.layer)
                else:
                    hard_l.extend([owner] * len(plan.edges))
                return
            hard_rows, soft_rows = saved[1][:2]
            if owners is None:
                for rows, tags in ((hard_rows, hard_l), (soft_rows, soft_l)):
                    edge_layers = (plan.layer[i] or DEFAULT_LAYER for i in rows.tolist())
                    tags.extend(own if own != DEFAULT_LAYER else owner for own in edge_layers)
            else:
                hard_l.extend([owner] * len(hard_rows))
                soft_l.extend([owner] * len(soft_rows))

    from PySide6.QtGui import QMatrix4x4, QVector3D
    from core.scene import default_visibility

    def stable():
        return (hypot is not None and _progress._report is None
                and _progress.tick is _tick and default_visibility(scene))

    eat_mesh(scene.loose_mesh, visible=scene.entity_visible, loose=True)
    templates = {} if type(scene.groups) is list and not scene._edit_stack and stable() else None
    root_layers = None
    for group in scene.groups:
        # A callback on another placement can also move this prototype.
        # Discard previous rows before touching any such provider.
        ordinary = (templates is not None and type(group) is Group
                    and type(group.mesh) is _mesh.Mesh and type(group.xform) is QMatrix4x4
                    and not group.xform.__dict__ and type(group.children) is list
                    and not group.children and type(group.hidden) is bool
                    and type(group.billboard) is bool
                    and (group.layer is None or type(group.layer) is str))
        if ordinary and not templates and (scene._edit_stack or not stable()):
            templates = None
            ordinary = False
        if not ordinary:
            root_layers = None
            if templates:
                templates.clear()
            if not scene.entity_visible(group) or getattr(group, "billboard", False):
                continue
            owner = layer_of(group) if layers else DEFAULT_LAYER
        else:
            if group.hidden or group.billboard:
                continue
            if root_layers is None:
                root_layers = scene._visible_mesh_layer()
                untagged = False
            if group.layer:
                owner = root_layers(group)
            else:
                if untagged is False:
                    untagged = root_layers(group)
                owner = untagged
            if owner is None:
                continue
            template = templates.get(group.mesh)
            if template is None:
                if group.mesh not in templates and not template_source(group.mesh):
                    templates.clear()
                    root_layers = None
                else:
                    template = repeated_part(group.mesh, templates)
            if template:
                n_edges = template.append(drawing_batch(), group.xform.data(),
                                          _mesh._KEY_SCALE, (10.0 ** -_mesh._KEY_DECIMALS) ** 2)
                if n_edges is not None:
                    if layers:
                        for face in group.mesh.faces:
                            own = layer_of(face)
                            face_l.append(own if own != DEFAULT_LAYER else owner)
                        hard_l.extend([owner] * n_edges)
                    continue
        placements = (list(visible_placements(scene, group, with_layer=True))
                      if group.children else None)
        planned = drawing_world_plan(group, placements, owner, cache)
        if planned is not None:
            eat_plan(*planned, owner)
            continue
        flush_plans()
        if hypot is not None and (part := drawing_part(group)) is not None:
            points, hard, sizes = part
            # One outer ring per face. There are no soft edges or hidden
            # faces in this plan. Still notify once per source face.
            for face, size in zip(group.mesh.faces, sizes, strict=True):
                _progress.tick()
                ring_starts.append(ring_starts[-1] + size)
                face_starts.append(len(ring_starts) - 1)
                if layers:
                    own = layer_of(face)
                    face_l.append(own if own != DEFAULT_LAYER else owner)
            point_parts.append(points)
            hard_parts.append(hard)
            if layers:
                hard_l.extend([owner] * len(hard))
        else:
            mesh = world_mesh(group) if group.xform is not None else group.mesh
            eat_mesh(mesh, visible=lambda e: not scene.entity_hidden(e), owner=owner)
    flush_plans()
    coords = np.concatenate(point_parts)
    projection = (np.asarray(qt_projection, dtype=np.float64).reshape(-1, 2)
                  if hypot is None else None)
    adjacent = np.concatenate(adjacent_parts)
    # Drawing needs no orientation probes. Only the two faces bordering
    # a soft edge will contribute normals to the silhouette pass.
    normals = (np.empty((len(face_starts) - 1, 3), dtype=np.float32)
               if hypot is not None and len(adjacent) else None)
    indices, counts, _ = require().triangulate_faces(
        coords, ring_starts, face_starts, sys.version_info >= (3, 12),
        hypot, projection, probes=False, normals=normals)
    tri = coords[indices].astype(np.float64)
    if len(adjacent):
        norm = np.empty((len(face_starts), 3), dtype=np.float64)
        norm[:-1] = qt_normals if hypot is None else normals
        norm[-1] = np.nan  # Index -1 denotes a missing second face.
        soft_norm = norm[adjacent]
        soft_norm[:, 1] *= np.concatenate(sign_parts)[:, None]
    else:
        soft_norm = np.empty((0, 2, 3), dtype=np.float64)
    hard = np.concatenate(hard_parts)
    soft = np.concatenate(soft_parts)
    tri_l = (np.repeat(np.asarray(face_l, dtype=object), counts.astype(np.intp))
             if layers else None)
    if arrays:
        geometry = (tri, hard, soft, soft_norm)
        if layers:
            geometry += (tri_l, np.asarray(hard_l, dtype=object),
                         np.asarray(soft_l, dtype=object))
        return geometry
    tris = [tuple(map(tuple, t)) for t in tri.tolist()]
    hard = [tuple(map(tuple, edge)) for edge in hard.tolist()]
    soft = [(tuple(a), tuple(b), tuple(na), None if math.isnan(nb[0]) else tuple(nb))
            for (a, b), (na, nb) in zip(soft.tolist(), soft_norm.tolist())]
    if layers:
        return tris, hard, soft, hard_l, soft_l, tri_l.tolist()
    return tris, hard, soft

def collect_circles(scene) -> list:
    """Every circle and arc the model carries, as ``(centre, radius,
    normal)`` in world space — the curves :func:`core.snap.curve_centers_of_face`
    reads off each visible face's boundary (a drawn circle, a rounded
    corner, a hole; an imported polyline by its shape), placements taken
    through their transform. It is what a sheet's radius / diameter tool
    recognises when the drafter clicks ON the arc, the way AutoCAD's
    DIMRADIUS asks for the arc and never for a centre nobody can see
    (Marco, 2026-09-20: «como que no reconoce el centro de un círculo»).
    The same curve on two faces (a hole and the pipe through it) is
    reported once."""
    from core.group import visible_placements
    from core.snap import curve_centers_of_face

    out: list = []
    seen: set = set()

    def eat(mesh, xform=None, visible=lambda _f: True):
        for face in mesh.faces:
            if not visible(face):
                continue
            n = face.normal()
            if xform is not None:
                n = xform.mapVector(n)
                if n.length() < 1e-9:
                    continue
                n.normalize()
            for c, r, _key in curve_centers_of_face(face, xform):
                key = (round(c.x(), 4), round(c.y(), 4), round(c.z(), 4),
                       round(r, 4), round(abs(n.x()), 3),
                       round(abs(n.y()), 3), round(abs(n.z()), 3))
                if key in seen:
                    continue
                seen.add(key)
                out.append((c, r, n))

    eat(scene.loose_mesh, visible=scene.entity_visible)
    for g in scene.groups:
        if not scene.entity_visible(g) or getattr(g, "billboard", False):
            continue
        for placed, m in visible_placements(scene, g):
            eat(placed.mesh, m)
    return out


def _section_equation(plane):
    nx, ny, nz = plane.normal.x(), plane.normal.y(), plane.normal.z()
    p = plane.point
    return nx, ny, nz, nx * p.x() + ny * p.y() + nz * p.z()


def _geometry_arrays(tris, hard, soft, soft_n):
    """Pack collected geometry once and keep it in arrays across cuts."""
    if soft_n is None:
        soft_n = [(na, nb if nb is not None else (np.nan,) * 3)
                  for _p0, _p1, na, nb in soft]
        soft = [(p0, p1) for p0, p1, _na, _nb in soft]
    return tuple(np.ascontiguousarray(rows, dtype=np.float64).reshape(-1, width, 3)
                 for rows, width in ((tris, 3), (hard, 2), (soft, 2), (soft_n, 2)))


def clip_to_section(tris, hard, soft, plane, split_cuts: bool = False):
    """Clip collected geometry to the section's kept side, as tuple lists.

    Chords join the hard edges unless split_cuts asks for a fourth list.
    """
    tris, hard, edges, _ = _geometry_arrays(tris, hard, soft, None)
    native = require()
    equation = _section_equation(plane)
    (tris, _), (chords, _) = native.clip_section_triangles(tris, equation, False)
    hard, _ = native.clip_section_edges(hard, equation)
    edges, rows = native.clip_section_edges(edges, equation)
    tris = [tuple(map(tuple, tri)) for tri in tris.tolist()]
    hard = [tuple(map(tuple, edge)) for edge in hard.tolist()]
    chords = [tuple(map(tuple, edge)) for edge in chords.tolist()]
    soft = [(tuple(a), tuple(b), *soft[row][2:])
            for (a, b), row in zip(edges.tolist(), rows)]
    if split_cuts:
        return tris, hard, soft, chords
    hard.extend(chords)
    return tris, hard, soft


def solid_depth(ring, tris, normal) -> float | None:
    """How far the solid around section ring ``ring`` ((M, 3) world) runs
    through the plane, square to it: from a point inside the ring, the
    nearest of ``tris`` ((T, 3, 3), the solid's triangles) along
    ``normal`` and the nearest against it, added. ``None`` when a ray finds
    nothing (no point inside, an open solid)."""
    ring = np.asarray(ring, dtype=np.float64)
    T = np.asarray(tris, dtype=np.float64).reshape(-1, 3, 3)
    if len(ring) < 3 or not len(T):
        return None
    n = np.asarray(normal, dtype=np.float64)
    n = n / (np.linalg.norm(n) or 1.0)
    # A point inside: the middle of the ring's longest chord through its
    # centre would do for a convex ring; the centre itself for the usual
    # rectangle of a beam or a stud.
    origin = ring.mean(axis=0)
    v0 = T[:, 0]
    e1 = T[:, 1] - v0
    e2 = T[:, 2] - v0
    reach = []
    for d in (n, -n):
        # Moller-Trumbore, every triangle at once.
        pv = np.cross(d, e2)
        det = np.einsum("ij,ij->i", e1, pv)
        ok = np.abs(det) > 1e-12
        inv = np.where(ok, 1.0 / np.where(ok, det, 1.0), 0.0)
        tv = origin - v0
        u = np.einsum("ij,ij->i", tv, pv) * inv
        qv = np.cross(tv, e1)
        v = (qv @ d) * inv
        t = np.einsum("ij,ij->i", e2, qv) * inv
        hit = ok & (u >= -1e-9) & (v >= -1e-9) & (u + v <= 1 + 1e-9) \
            & (t > 1e-9)
        if not hit.any():
            return None
        reach.append(float(t[hit].min()))
    return reach[0] + reach[1]


def scene_cut_planes(scene) -> list:
    """Every plane cutting *scene* for a drawing: the active section plane
    and the faces of an active section box (``core.section.cut_planes``),
    or ``[]``. A scene stand-in without sections cuts nothing."""
    if not hasattr(scene, "active_section"):
        return []
    from core.section import cut_planes
    return cut_planes(scene)


def _sort_section_data(tags, *columns):
    """Group geometry by layer in first-seen order."""
    if tags is None:
        return tags, columns
    tags = np.asarray(tags, dtype=object)
    order, _ = require().stable_layer_rows(tags)
    if order is None:
        return tags, columns
    return tags[order], tuple(column[order] for column in columns)


def _layer_groups(tags, order, offsets):
    if order is None:
        order = np.arange(len(tags))
    for lo, hi in zip(offsets, offsets[1:]):
        yield tags[order[lo]], order[lo:hi]


def _clip_to_planes(geometry, planes, tags=None, *, whole_chords=None):
    """Clip geometry and earlier chords through each plane in order."""
    tris, hard, soft, soft_n = geometry
    ttags, htags, stags = tags if tags is not None else (None, None, None)
    # Clipping preserves order, so group the fixed input just once.
    ttags, (tris,) = _sort_section_data(ttags, tris)
    htags, (hard,) = _sort_section_data(htags, hard)
    stags, (soft, soft_n) = _sort_section_data(stags, soft, soft_n)
    cuts = np.empty((0, 2, 3))
    cut_tags = np.empty(0, dtype=object) if tags is not None else None
    if not planes:
        return (tris, hard, soft, soft_n), (htags, stags), cuts, cut_tags
    native = require()
    equations = [_section_equation(plane) for plane in planes]
    (tris, _), chord_batches = native.clip_section_triangle_planes(tris, equations)
    hard, hard_rows = native.clip_section_edge_planes(hard, equations)
    soft, soft_rows = native.clip_section_edge_planes(soft, equations)
    soft_n = soft_n[soft_rows]
    if htags is not None:
        htags, stags = htags[hard_rows], stags[soft_rows]
    for equation, (chords, chord_rows) in zip(equations, chord_batches):
        cut_tags, (cuts,) = _sort_section_data(cut_tags, cuts)
        cuts, cut_rows = native.clip_section_edges(cuts, equation)
        cuts = np.concatenate((cuts, chords))
        if htags is not None:
            cut_tags = np.concatenate((cut_tags[cut_rows], ttags[chord_rows]))
    # Only the first plane sees the whole model in its original order.
    # Later batches cut triangles already clipped by previous planes.
    if tags is None and whole_chords is not None:
        whole_chords[0] = chord_batches[0][0]
    if len(planes) > 1:
        corners = corner_lines(geometry[0], planes, whole_chords=whole_chords)
        cuts = np.concatenate((cuts, corners))
        if cut_tags is not None:
            cut_tags = np.concatenate((cut_tags, [None] * len(corners)))
    return (tris, hard, soft, soft_n), (htags, stags), cuts, cut_tags


def _whole_chords(triangles, equation, i, cache):
    """Untagged cuts through the original array, shared within one clip only."""
    if cache is not None and i in cache:
        return cache[i]
    _, (chords, _) = require().clip_section_triangles(triangles, equation, True)
    if cache is not None:
        cache[i] = chords
    return chords


def corner_lines(tris, planes, *, whole_chords=None):
    """Lines where two cutting planes meet inside material."""
    from core.section import plane_pair_line
    out = []
    native = require()
    equations = [_section_equation(p) for p in planes]
    for i, a in enumerate(planes[:-1]):
        chords = _whole_chords(tris, equations[i], i, whole_chords)
        for j in range(i + 1, len(planes)):
            lines = plane_pair_line(a, planes[j], chords)
            if lines is None:
                continue
            for k, equation in enumerate(equations):
                if k not in (i, j):
                    lines, _ = native.clip_section_edges(lines, equation)
            out.append(lines)
    return np.concatenate(out) if out else np.empty((0, 2, 3))


def _clip_rings(rings, planes):
    """Clip one plane's rings by the other cuts, keeping their layer order."""
    if not rings or not planes:
        return rings
    points = np.concatenate([ring for ring, _tag in rings])
    offsets = np.concatenate(([0], np.cumsum([len(ring) for ring, _tag in rings],
                                             dtype=np.int64)))
    tags = [tag for _ring, tag in rings]
    native = require()
    for plane in planes:
        n = np.array([plane.normal.x(), plane.normal.y(), plane.normal.z()])
        c = float(n @ [plane.point.x(), plane.point.y(), plane.point.z()])
        # A signed unit axis has just one contributing term. With a
        # nonzero offset even the sign of an exact zero is independent
        # of the dot product's reduction order. Sloped cuts still use
        # each ring's original matrix shape for NumPy/BLAS rounding.
        if (c != 0. and math.isfinite(c) and points.dtype == np.float64
                and np.count_nonzero(n) == 1 and abs(n).max() == 1.
                and np.isfinite(points).all()):
            axis = np.argmax(abs(n))
            distances = points[:, axis] * n[axis] - c
        else:
            starts = offsets.tolist()
            distances = np.concatenate([points[lo:hi] @ n - c
                                        for lo, hi in zip(starts, starts[1:])])
        points, offsets, kept = native.clip_section_rings(points, offsets, distances)
        tags = [tags[i] for i in kept.tolist()]
        if not tags:
            return []
    starts = offsets.tolist()
    return [(points[lo:hi].copy(), tag)
            for lo, hi, tag in zip(starts, starts[1:], tags)]


def section_rings(tris, planes, tags=None, *, whole_chords=None) -> list:
    """``[(plane, [(ring, layer), ...])]``: each cutting plane's closed
    section rings (:func:`section_loops` of its chords through the WHOLE
    model), each ring clipped by the other planes. The cut of one plane is
    a closed shape in its plane; the other cuts take a convex bite out of
    it, and clipping every ring by the same convex region keeps the
    even-odd rule — a hollow wall's hole stays a hole.

    With ``tags`` (the layer of each triangle) the rings are chained one
    layer at a time (:func:`closing_tags`), each with its layer; without,
    the layer is ``None``."""
    out = []
    native = require()
    tags, (tris,) = _sort_section_data(tags, tris)
    tris = np.ascontiguousarray(tris)
    for i, plane in enumerate(planes):
        if tags is None:
            chords = _whole_chords(tris, _section_equation(plane), i, whole_chords)
            rings = [(ring, None) for ring in section_loops(chords)]
        else:
            # Tags sort triangles into a different row order.
            _, (chords, rows) = native.clip_section_triangles(
                tris, _section_equation(plane), True)
            ring_tags = np.fromiter(closing_tags(chords, tags[rows]), dtype=object,
                                    count=len(chords))
            order, offsets = native.stable_layer_rows(ring_tags)
            rings = [(ring, tag) for tag, indices in _layer_groups(ring_tags, order, offsets)
                     for ring in section_loops(chords[indices])]
        rings = _clip_rings(rings, [other for j, other in enumerate(planes) if j != i])
        if rings:
            out.append((plane, rings))
    return out


def section_loops(cut_edges, tol: float | None = None,
                  members: list | None = None) -> list:
    """Chain the plane∩triangle chords of a section cut into CLOSED loops —
    the outlines of the solids the plane slices through, i.e. the areas a
    drafter fills with poché. Returns a list of (M, 3) arrays in world
    space, each a closed ring (first point not repeated).

    A watertight solid triangulated conformingly yields chords whose
    endpoints meet two by two, so walking the adjacency closes every ring;
    a chain that dead-ends (an open surface: a lone wall face, a roof
    without walls) is dropped rather than filled — a section fill would
    leak on those, we prefer to leave them white. Nested rings (a
    hollow wall, a pipe) are the caller's even-odd fill rule.

    ``members``, a list handed in, receives for each ring returned the
    rows of ``cut_edges`` it was chained from."""
    if not len(cut_edges):
        return []
    edges = np.ascontiguousarray(cut_edges, dtype=np.float64).reshape(-1, 2, 3)
    if tol is None:
        span = float((edges.max(axis=(0, 1)) - edges.min(axis=(0, 1))).max())
        tol = max(span * 1e-7, 1e-9)
    indices, offsets, chord_rows = require().section_loop_rows(
        edges, tol, 1.0 / tol, members is not None)
    cuts = offsets.tolist()
    # The gather owns a copy. The individual rings are disjoint and
    # share neither endpoints nor storage with the supplied chords.
    points = edges.reshape(-1, 3)[indices]
    loops = []
    for lo, hi in zip(cuts, cuts[1:]):
        loops.append(points[lo:hi])
        if members is not None:
            members.append(chord_rows[lo:hi].tolist())
    return loops


def closing_tags(cut_edges, cut_tags) -> list:
    """``cut_tags`` with each chord given the layer of the ring it closes.

    Rings are chained one layer at a time, so that a wall's cut takes the
    wall's fill and the door's beside it its own. But a solid is not always
    of one layer — a wall with one face moved to another — and then neither
    layer's chords close by themselves: the wall lost its fill altogether.
    The chords that close no ring within their own layer are chained
    together, whatever their layers, and each ring found that way goes to
    the layer most of its outline belongs to."""
    tags = list(cut_tags)
    tag_rows = np.fromiter(tags, dtype=object, count=len(tags))
    order, offsets = require().stable_layer_rows(tag_rows)
    if len(offsets) <= 2:
        return tags
    E = np.asarray(cut_edges, dtype=np.float64).reshape(-1, 2, 3)
    loose: list = []
    for _, idx in _layer_groups(tag_rows, order, offsets):
        closed: list = []
        section_loops(E[idx], members=closed)
        remaining = np.ones(len(idx), dtype=bool)
        for ring in closed:
            remaining[ring] = False
        loose.extend(idx[remaining].tolist())
    if not loose or len({tags[k] for k in loose}) < 2:
        return tags
    mixed: list = []
    section_loops(E[loose], members=mixed)
    for ring in mixed:
        length: dict = {}
        for j in ring:
            k = loose[j]
            length[tags[k]] = length.get(tags[k], 0.0) + float(
                np.linalg.norm(E[k, 1] - E[k, 0]))
        # The most outline; names break a tie so the answer is one.
        winner = max(sorted(length, key=str), key=lambda t: length[t])
        for j in ring:
            tags[loose[j]] = winner
    return tags


# ── The exact visibility kernel ─────────────────────────────────────────────

def _interval_from_linear(c0: float, c1: float):
    """Solve c0 + c1·t ≥ 0 over [0,1] → (lo, hi) or None."""
    if abs(c1) < 1e-15:
        return (0.0, 1.0) if c0 >= 0.0 else None
    t = -c0 / c1
    return (t, 1.0) if c1 > 0.0 else (0.0, t)


def visible_spans(a2, b2, az, bz, tv2, tvz, eps: float):
    """Visible t-intervals of ONE edge against candidate triangles.

    ``a2``/``b2``: edge endpoints in 2D cam coords; ``az``/``bz`` depths;
    ``tv2`` (K,3,2) candidate triangle 2D verts; ``tvz`` (K,3) depths."""
    d2 = b2 - a2
    occluded: list = []
    for k in range(len(tv2)):
        v = tv2[k]
        area2 = ((v[1, 0] - v[0, 0]) * (v[2, 1] - v[0, 1])
                 - (v[1, 1] - v[0, 1]) * (v[2, 0] - v[0, 0]))
        if abs(area2) < 1e-14:
            continue                    # edge-on: its own edges draw it
        z = tvz[k]
        if area2 < 0.0:                 # enforce CCW
            v = v[::-1]
            z = z[::-1]
        lo, hi = 0.0, 1.0
        dead = False
        # three half-planes of the projected triangle
        for i in range(3):
            ex, ey = v[(i + 1) % 3] - v[i]
            # inside: cross(edge_i, p - v_i) >= 0
            c0 = ex * (a2[1] - v[i, 1]) - ey * (a2[0] - v[i, 0])
            c1 = ex * d2[1] - ey * d2[0]
            iv = _interval_from_linear(c0, c1)
            if iv is None:
                dead = True
                break
            lo, hi = max(lo, iv[0]), min(hi, iv[1])
            if lo >= hi:
                dead = True
                break
        if dead:
            continue
        # depth: triangle plane z(x, y) = alpha·x + beta·y + gamma
        m = np.array([[v[0, 0], v[0, 1], 1.0],
                      [v[1, 0], v[1, 1], 1.0],
                      [v[2, 0], v[2, 1], 1.0]])
        try:
            abg = np.linalg.solve(m, z)
        except np.linalg.LinAlgError:
            continue
        # occluded where edge depth > tri depth + eps (farther than the tri)
        # e(t) = (az + t(bz-az)) - (alpha·x(t) + beta·y(t) + gamma) - eps > 0
        c0 = (az - (abg[0] * a2[0] + abg[1] * a2[1] + abg[2]) - eps)
        c1 = ((bz - az) - (abg[0] * d2[0] + abg[1] * d2[1]))
        iv = _interval_from_linear(c0, c1)
        if iv is None:
            continue
        lo, hi = max(lo, iv[0]), min(hi, iv[1])
        if lo < hi:
            occluded.append((lo, hi))

    if not occluded:
        return [(0.0, 1.0)]
    occluded.sort()
    merged = [list(occluded[0])]
    for lo, hi in occluded[1:]:
        if lo <= merged[-1][1] + _T_EPS:
            merged[-1][1] = max(merged[-1][1], hi)
        else:
            merged.append([lo, hi])
    visible: list = []
    cursor = 0.0
    for lo, hi in merged:
        if lo > cursor + _T_EPS:
            visible.append((cursor, min(lo, 1.0)))
        cursor = max(cursor, hi)
        if cursor >= 1.0:
            break
    if cursor < 1.0 - _T_EPS:
        visible.append((cursor, 1.0))
    return visible


# ── The section cap: the poché covers ───────────────────────────────────────
#
# A section cut leaves the solid OPEN: the clipper throws the hidden half
# away and nothing closes the hole, so the hidden-line pass still sees
# straight through the wall it just sliced and inks whatever sits behind —
# the far end of the board, the next divider — right across the poché.
# «Tapa pero no tapa», said Rafael, and the fill mode made no difference:
# the fill is painted UNDER the lines.
#
# So the rings the composer fills are also an OCCLUDER, exactly the same
# region under exactly the same even-odd rule: whatever lies strictly
# behind the cut plane and inside the poché is inside solid material, and
# solid material is not see-through. The cut chords themselves sit ON the
# plane, so they are never their own victims and the outline always survives.


def cap_depth_affine(plane, eye, right, up, fwd):
    """``(alpha, beta, gamma)`` with the cut plane's camera depth given by
    ``alpha·x + beta·y + gamma`` over the camera plane — a parallel camera
    maps a plane to a plane. ``None`` when the cut is seen edge-on: its cap
    projects to a line and covers nothing."""
    from core.triangulate import plane_axes
    u, v = plane_axes(plane.normal)
    p = plane.point
    pts = np.array([[p.x(), p.y(), p.z()],
                    [p.x() + u.x(), p.y() + u.y(), p.z() + u.z()],
                    [p.x() + v.x(), p.y() + v.y(), p.z() + v.z()]],
                   dtype=np.float64)
    c = _to_cam(pts, eye, right, up, fwd)
    area2 = ((c[1, 0] - c[0, 0]) * (c[2, 1] - c[0, 1])
             - (c[1, 1] - c[0, 1]) * (c[2, 0] - c[0, 0]))
    if abs(area2) < 1e-9:
        return None
    m = np.array([[c[0, 0], c[0, 1], 1.0],
                  [c[1, 0], c[1, 1], 1.0],
                  [c[2, 0], c[2, 1], 1.0]])
    try:
        return np.linalg.solve(m, c[:, 2])
    except np.linalg.LinAlgError:
        return None


def cap_ring_edges(loops):
    """Every ring of the cap as one pair of (K, 2) endpoint arrays ``P→Q``.
    Stacking all the rings together IS the even-odd rule: a hollow wall's
    inner ring flips the parity back, so its hole stays see-through."""
    if not loops:
        return None, None
    P = np.concatenate([np.asarray(r, dtype=np.float64)[:, :2] for r in loops])
    Q = np.concatenate([np.roll(np.asarray(r, dtype=np.float64)[:, :2], -1,
                                axis=0) for r in loops])
    return P, Q


def _scalar_normal_dots(normals, forward):
    """Keep the scalar dot's sign where cancellation can change it."""
    dots = normals @ forward
    scale = np.abs(normals) @ np.abs(forward)
    near_zero = (scale > 0.) & (np.abs(dots) <= 8 * np.finfo(float).eps * scale)
    for row in np.flatnonzero(near_zero):
        dots[row] = np.dot(normals[row], forward)
    return dots


#: Line classes of a drawing, per segment (``HlrDrawing.kinds``).
KIND_EDGE = 0        #: a plain edge between two visible faces
KIND_PROFILE = 1     #: silhouette / outline against the background (Profiles)
KIND_CUT = 2         #: the section plane slicing through a solid
KIND_HIDDEN = 3      #: the part of an edge something stands in front of (dashed)


class HlrDrawing:
    """What :func:`hlr_drawing` returns: the visible segments in the camera
    plane (``segs`` (N,4)), their world endpoints (``world`` (N,2,3)),
    a class per segment (``kinds`` (N,) int8 — KIND_EDGE / KIND_PROFILE /
    KIND_CUT) and the closed section-cut rings to fill (``loops``, a list
    of (M,2) arrays in the camera plane). ``layers`` — only when asked
    for — is the layer each segment is inked with ((N,) object array of
    names; a section-cut chord carries the layer of the face it cuts), and
    ``loop_layers`` the layer of each ring, in the order of ``loops``.
    ``loop_depths`` — only for the layers asked for — how far the solid of
    each ring runs through the section plane, square to it, from inside
    the ring (model units; ``None`` where it was not measured): a stud cut
    in a plan runs its whole height, a board cut along its length only its
    thickness."""

    __slots__ = ("segs", "world", "kinds", "loops", "layers", "styles",
                 "loop_layers", "loop_depths")

    def __init__(self, segs, world, kinds, loops, layers=None,
                 loop_layers=None, loop_depths=None):
        self.segs = segs
        self.world = world
        self.kinds = kinds
        self.loops = loops
        self.layers = layers
        self.loop_layers = loop_layers
        self.loop_depths = loop_depths
        #: ``{layer: (rgb, linetype, weight, cut weight)}`` a sheet fills
        #: in for the exporters (core.layers.line_styles); ``None`` until
        #: it does.
        self.styles = None

    def __len__(self) -> int:
        return len(self.segs)


def _surface_at(p, depth, tv2, tvz, tol) -> bool:
    """Does any of the triangles (K,3,2)/(K,3) cover the camera-plane point
    ``p`` with a surface no farther than ``depth + tol``? The adjacency test
    behind Profiles: a visible edge with a covered point on each
    side runs between two surfaces; an uncovered side is the background (or
    a surface well behind) — the edge outlines the shape."""
    if not len(tv2):
        return False
    a = tv2[:, 0]
    v0 = tv2[:, 1] - a
    v1 = tv2[:, 2] - a
    v2 = p - a
    den = v0[:, 0] * v1[:, 1] - v1[:, 0] * v0[:, 1]
    ok = np.abs(den) > 1e-18
    den = np.where(ok, den, 1.0)
    l1 = (v2[:, 0] * v1[:, 1] - v1[:, 0] * v2[:, 1]) / den
    l2 = (v0[:, 0] * v2[:, 1] - v2[:, 0] * v0[:, 1]) / den
    l0 = 1.0 - l1 - l2
    inside = ok & (l0 >= -1e-9) & (l1 >= -1e-9) & (l2 >= -1e-9)
    if not inside.any():
        return False
    z = l0 * tvz[:, 0] + l1 * tvz[:, 1] + l2 * tvz[:, 2]
    return bool(np.any(inside & (z <= depth + tol)))


def _drop_hidden_under_visible(segs, world, kinds, tol: float, tags=None):
    """Keep hidden portions not covered by visible or earlier hidden lines."""
    tagged = (tags,) if tags is not None else ()
    hidden = kinds == KIND_HIDDEN
    if not hidden.any() or hidden.all():
        return (segs, world, kinds) + tagged

    runs = require().hidden_line_runs(np.ascontiguousarray(segs, dtype=np.float64), hidden, tol)
    if runs is None:
        return (segs, world, kinds) + tagged
    source, spans = runs
    clipped = ~np.isnan(spans[:, 0])
    at = spans[clipped, :, None]

    def cut(rows):
        out = rows[source]
        rows = out[clipped]
        out[clipped] = rows[:, :1] + at * (rows[:, 1:] - rows[:, :1])
        return out

    out = (cut(segs.reshape(-1, 2, 2)).reshape(-1, 4),
           cut(world), kinds[source])
    return out + ((np.asarray(tags, dtype=object)[source],) if tags is not None else ())


def _merge_collinear(segs, world, kinds, tol: float, tags=None):
    """Join runs of segments of one class that meet end to end and run
    collinear in 3D — the chords of a section through a triangulated face
    meet at the triangle's diagonal, an edge comes back from the
    visibility pass in pieces — into single segments. Cleaner ink (no
    round-cap seams), fewer DXF lines, honest anchor points."""
    n = len(segs)
    if n < 2:
        return (segs, world, kinds) + ((tags,) if tags is not None else ())
    if tags is not None:
        tags = np.asarray(tags, dtype=object)
    segs = np.ascontiguousarray(segs, dtype=np.float64)
    world = np.ascontiguousarray(world, dtype=np.float64)
    kinds = np.ascontiguousarray(kinds, dtype=np.int8)
    runs = require().merge_collinear(segs, world, kinds, tol, tags, _progress._report)
    seeds, ends = runs[:, 0], runs[:, 1:]
    out = (segs.reshape(-1, 2)[ends].reshape(-1, 4),
           world.reshape(-1, 3)[ends], kinds[seeds])
    return out + ((tags[seeds],) if tags is not None else ())


def hlr_drawing(scene, camera, geometry=None, profiles: bool = True,
                fills: bool = True, caps: bool = True,
                hidden: bool = False, layers: bool = False,
                depth_layers=None, *, rings_only=False) -> HlrDrawing:
    """The full line drawing of *scene* under *camera* (parallel): visible
    segments classified as edge / profile / cut, plus the section-cut
    rings to fill. :func:`hlr_view` is the segments-only view of this.

    A fill-only pass (rings_only=True) stops after projecting the
    rings. It has no line segments to occlude or merge.

    Profiles: soft edges where the surface turns away from the
    eye (and open boundaries), and hard edges with the background on one
    side — tested in 2D a hair off the visible segment's midpoint, so a
    lone face's outline, a box's contour and the eave of a roof all come out
    thick while the edges between two lit faces stay thin. ``profiles=False``
    skips the test (every non-cut line is KIND_EDGE).

    Fills: the chords of the active section chained into closed rings
    (:func:`section_loops`), projected to the camera plane.

    Caps: those same rings also OCCLUDE — whatever lies strictly behind the
    cut plane and inside the filled region is inside solid material, and a
    poché that lets the far side of the board show through «tapa pero no
    tapa» (Rafael, 2026-09-16). The cut chords lie ON the plane, so the
    outline of the cut always survives. ``caps=False`` draws the open
    silhouette instead.

    Hidden lines (``hidden=True``, issue #81, @pacaeiro: «I expected that
    Hidden line will show hidden lines of the model as dashed lines —
    that's the standard»): the parts of the hard edges that something
    stands in front of come back too, as KIND_HIDDEN, for the sheet to ink
    dashed. What lies inside the material behind a section cut stays out,
    as on a drawn section; silhouettes and cut chords have no hidden part.

    ``geometry`` — optional pre-collected arrays ``(tris, hard, soft,
    soft_n)`` as ``Viewport.hlr_geometry()`` returns them (world space:
    tris (T,3,3), hard (E,2,3), soft (S,2,3), soft_n (S,2,3) with NaN for
    an open boundary's missing second normal). Skips the scene walk of
    :func:`collect_geometry`.

    `layers=True` tags every segment with the layer it is inked with
    (`HlrDrawing.layers`) — what a sheet needs to draw each layer with its
    own colour, line type and weight. Its section cut is tagged too, by
    the layer of the face each chord cuts, and its rings are chained layer
    by layer (`HlrDrawing.loop_layers`): a wall's cut gets the wall's pen
    and fill, the door's beside it its own. With a tagged ``geometry`` —
    the seven arrays ``Viewport.hlr_geometry(tags=True)`` returns, the
    layers of the triangles, hard edges and soft edges after the four —
    nothing is walked; without one, it walks the model itself.
    ``depth_layers`` — layer names — measures, for each ring of those
    layers, how far its solid runs through the plane
    (``HlrDrawing.loop_depths``, :func:`solid_depth`): where timber is cut
    across its grain or along it."""
    htags = stags = ttags = None
    cut_tags = ()
    walked = geometry is None or (layers and len(geometry) != 7)
    if walked:
        geometry = collect_geometry(scene, layers=layers, arrays=True)
    tris, hard, soft, soft_n = geometry[:4]
    scalar_dots = walked or soft_n is None
    if soft_n is None:
        tris, hard, soft, soft_n = _geometry_arrays(tris, hard, soft, soft_n)
    if layers:
        ttags, htags, stags = geometry[4:]
    # The section cut: the composer's sheets honour it — the whole
    # reason sections exist here (plans and cross-cuts on paper). The
    # active plane and the section box's faces, each cutting.
    planes = scene_cut_planes(scene)
    cut_edges = ()
    if planes:
        geometry = _geometry_arrays(tris, hard, soft, soft_n)
        whole_tris = geometry[0]
        tags = (ttags, htags, stags) if htags is not None else None
        whole_tags = np.asarray(ttags, dtype=object) if tags is not None else None
        whole_chords = {} if tags is None and (fills or caps) else None
        (tris, hard, soft, soft_n), (htags, stags), cut_edges, cut_tags = (
            _clip_to_planes(geometry, planes, tags, whole_chords=whole_chords))
    _e, _r, _u, fwd = camera_basis(camera)

    def empty_drawing():
        return HlrDrawing(np.empty((0, 4)), np.empty((0, 2, 3)),
                          np.empty((0,), dtype=np.int8), [])

    n_hard = len(hard)
    # Profiles are where the neighboring faces see opposite sides of the
    # camera, or where the second face of an open surface is missing.
    if len(soft):
        soft_n = np.asarray(soft_n)
        if planes or scalar_dots:
            fa = _scalar_normal_dots(soft_n[:, 0], fwd)
            fb = _scalar_normal_dots(soft_n[:, 1], fwd)
        else:
            fa = soft_n[:, 0] @ fwd
            fb = soft_n[:, 1] @ fwd
        mask = np.isnan(fb) | ((fa < 0.0) != (fb < 0.0))
        hard = np.concatenate((np.asarray(hard, dtype=np.float64).reshape(-1, 2, 3),
                               np.asarray(soft, dtype=np.float64)[mask]))
        if htags is not None:
            htags = np.concatenate((htags, np.asarray(stags, dtype=object)[mask]))
    if not len(hard) and not len(cut_edges):
        return empty_drawing()
    # Row layout of E: [hard edges | soft silhouettes | cut chords] — the
    # class of a row follows from its index.
    n_sil = len(hard) - n_hard
    parts = [np.asarray(hard, dtype=np.float64).reshape(-1, 2, 3)]
    if len(cut_edges):
        parts.append(np.asarray(cut_edges, dtype=np.float64).reshape(-1, 2, 3))
    eye, right, up, fwd = camera_basis(camera)
    E = np.concatenate(parts) if len(parts) > 1 else parts[0]   # (E,2,3)
    A = _to_cam(E[:, 0, :], eye, right, up, fwd)
    B = _to_cam(E[:, 1, :], eye, right, up, fwd)
    if len(tris):
        T = np.asarray(tris, dtype=np.float64)          # (T,3,3)
        TC = _to_cam(T.reshape(-1, 3), eye, right, up, fwd).reshape(-1, 3, 3)
        tv2 = TC[:, :, :2]
        tvz = TC[:, :, 2]
        # depth-based epsilon: relative to the scene's depth span
        span = float(tvz.max() - tvz.min()) or 1.0
        eps = max(span * 1e-4, 1e-9)
        # the sideways probe of the profile test: a hair, in drawing units
        ext = float((tv2.reshape(-1, 2).max(axis=0)
                     - tv2.reshape(-1, 2).min(axis=0)).max()) or 1.0
        delta = max(ext * 1e-4, 1e-9)
        # a surface counts as adjacent up to slope 10 (≈ 84°) — steeper
        # faces are silhouettes to the eye anyway
        ptol = eps + delta * 10.0
    else:
        TC = None
        eps = 0.0
        delta = ptol = 0.0

    ab = np.concatenate([A[:, :2], B[:, :2]])
    ext_e = float((ab.max(axis=0) - ab.min(axis=0)).max()) or 1.0
    zero_len = ext_e * 1e-9             # a vertical seen end-on: a point
    # The section cap: the rings the composer fills also COVER (see above)
    # — each plane's own, behind its own plane.
    loops: list = []
    loop_tags: list | None = [] if htags is not None else None
    loop_depths: list = []
    cap_list: list = []                 # (P, Q, abg, lower, upper)
    cap_eps = 0.0
    rings = (section_rings(whole_tris, planes,
                           whole_tags if htags is not None else None,
                           whole_chords=whole_chords)
             if planes and len(cut_edges) and (fills or caps) else [])
    if rings:
        zs = np.concatenate([A[:, 2], B[:, 2]])
        cap_eps = max(float(zs.max() - zs.min()) * 1e-4, eps, 1e-9)
    wanted = set(depth_layers or ()) if loop_tags is not None else set()
    by_layer_tris: dict = {}
    for plane, plane_rings in rings:
        if hasattr(plane, "box") and float(np.dot(
                [plane.normal.x(), plane.normal.y(), plane.normal.z()],
                fwd)) > -1e-9:
            # A face of the section box seen from behind (or edge-on): its
            # cut faces away, behind the material — no poché on paper, which
            # is painted over everything, nor a cap.
            continue
        flat = []
        for ring, tag in plane_rings:
            flat.append(_to_cam(ring, eye, right, up, fwd)[:, :2])
            if loop_tags is not None:
                loop_tags.append(tag)
            if wanted:
                if tag in wanted:
                    if tag not in by_layer_tris:
                        by_layer_tris[tag] = whole_tris[whole_tags == tag]
                    n = plane.normal
                    loop_depths.append(solid_depth(
                        ring, by_layer_tris[tag], (n.x(), n.y(), n.z())))
                else:
                    loop_depths.append(None)
        loops.extend(flat)
        abg = cap_depth_affine(plane, eye, right, up, fwd) if caps else None
        if abg is not None and flat:
            cap_P, cap_Q = cap_ring_edges(flat)
            cap_list.append((np.ascontiguousarray(cap_P),
                             np.ascontiguousarray(cap_Q), abg.tolist(),
                             cap_P.min(axis=0).tolist(),
                             cap_P.max(axis=0).tolist()))

    if rings_only:
        drawing = empty_drawing()
        drawing.loops = loops
        drawing.loop_layers = loop_tags
        drawing.loop_depths = loop_depths if depth_layers else None
        return drawing

    native = require()
    occ = native.HlrOccluders(np.ascontiguousarray(TC)) if TC is not None else None
    if occ is None:
        offsets = np.arange(len(A) + 1, dtype=np.int64)
        spans = np.tile([0., 1.], (len(A), 1))
    else:
        offsets, spans = occ.visible_spans(A, B, eps)
    rows, intervals, kinds = native.drawing_spans(
        A, B, offsets, spans, n_hard, n_hard + n_sil, hidden, cap_list, cap_eps)

    (segs, world, rows, kinds), probes = native.segment_geometry(
        A, B, np.ascontiguousarray(E), rows, intervals, kinds, zero_len,
        delta if profiles and occ is not None else None)
    if probes is not None:
        indices, mid, nrm, zm = probes
        kinds[indices[occ.profile_flags(mid, nrm, zm, delta, ptol)]] = KIND_PROFILE
    tags = np.concatenate((htags, cut_tags), dtype=object)[rows] if htags is not None else None
    if len(segs) > 1:
        merged = _merge_collinear(segs, world, kinds, ext_e * 1e-9, tags)
        segs, world, kinds = merged[:3]
        tags = merged[3] if tags is not None else None
    if hidden and len(segs):
        kept = _drop_hidden_under_visible(
            segs, world, kinds, max(ext_e * 1e-6, 1e-9), tags)
        segs, world, kinds = kept[:3]
        tags = kept[3] if tags is not None else None
    return HlrDrawing(segs, world, kinds, loops if fills else [], tags,
                      (loop_tags if fills else []) if loop_tags is not None
                      else None,
                      (loop_depths if fills and depth_layers else None))


def hlr_view(scene, camera, return_world: bool = False, geometry=None):
    """Visible edge segments of *scene* under *camera* (parallel), as an
    (N, 4) array of (x0, y0, x1, y1) in CAMERA-PLANE coordinates (model
    units, origin at the camera axis). This is the drawing a drafter would
    ink; the composer maps it to paper millimetres, the DXF export writes
    it in model units.

    With ``return_world`` also return the same segments' endpoints in
    WORLD coordinates, (N, 2, 3) — the anchor data for dimensions that
    follow the model. Both arrays share row order.

    ``geometry`` — see :func:`hlr_drawing`, which this wraps (no line
    classes, no fills: the cheap call for snapping and the DXF bridge)."""
    d = hlr_drawing(scene, camera, geometry=geometry, profiles=False,
                    fills=False)
    if not return_world:
        return d.segs
    return d.segs, d.world


# ── Perspective ─────────────────────────────────────────────────────────────
# The hidden-line pass above is parallel. A perspective turns into a parallel
# view by the projective map (x, y, z) → (x/w, y/w, 1/w): lines stay lines
# and planes stay planes, and 1/w orders the depth. Clipped to the view
# pyramid first — a point beside or behind the eye has no picture.

#: The view pyramid in clip space, as rows ``a`` with the kept side a·p ≥ 0:
#: left, right, bottom, top, near.
_PYRAMID = np.array([[1, 0, 0, 1], [-1, 0, 0, 1], [0, 1, 0, 1],
                     [0, -1, 0, 1], [0, 0, 1, 1]], dtype=np.float64)


def _clip_polygon(poly):
    """Sutherland–Hodgman against the view pyramid, in clip space."""
    for a in _PYRAMID:
        out = []
        n = len(poly)
        for i in range(n):
            p, q = poly[i], poly[(i + 1) % n]
            dp, dq = float(a @ p), float(a @ q)
            if dp >= 0.0:
                out.append(p)
            if (dp >= 0.0) != (dq >= 0.0):
                out.append(p + (q - p) * (dp / (dp - dq)))
        poly = out
        if len(poly) < 3:
            return []
    return poly


def _clip_triangles(C):
    """(T,3,4) clip-space triangles → the parts inside the pyramid."""
    if not len(C):
        return C
    D = C @ _PYRAMID.T                                  # (T,3,5)
    inside = (D >= 0.0).all(axis=(1, 2))
    outside = (D < 0.0).all(axis=1).any(axis=1)
    parts = [C[inside]]
    for tri in C[~inside & ~outside]:
        poly = _clip_polygon(list(tri))
        for i in range(1, len(poly) - 1):
            parts.append(np.stack([poly[0], poly[i], poly[i + 1]])[None])
    return np.concatenate(parts)


def _clip_segments(A, B):
    """Clip-space segments (E,4) → the parts inside the pyramid."""
    if not len(A):
        return A, B
    t0 = np.zeros(len(A))
    t1 = np.ones(len(A))
    keep = np.ones(len(A), dtype=bool)
    for a in _PYRAMID:
        da, db = A @ a, B @ a
        keep &= ~((da < 0.0) & (db < 0.0))
        with np.errstate(divide="ignore", invalid="ignore"):
            t = da / (da - db)
        t0 = np.where(da < 0.0, np.maximum(t0, t), t0)
        t1 = np.where(db < 0.0, np.minimum(t1, t), t1)
    keep &= t0 < t1
    A, B, t0, t1 = A[keep], B[keep], t0[keep, None], t1[keep, None]
    d = B - A
    return A + d * t0, A + d * t1


def hlr_perspective(scene, camera, geometry=None) -> np.ndarray:
    """Visible edge segments of *scene* in *camera*'s PERSPECTIVE (the
    two-point one included), (N, 4) as (x0, y0, x1, y1) in metres on the
    picture plane through the target — what sits at the target's depth
    comes out true size — with the origin at the centre of the view. Only
    what the view shows: the drawing is cut at the window's edges.

    ``geometry`` as for :func:`hlr_drawing`. The section in force cuts the
    model; its poché does not hide what lies behind it here."""
    from core.camera import OrbitCamera

    if geometry is None:
        geometry = collect_geometry(scene, arrays=True)
    else:
        geometry = _geometry_arrays(*geometry)
    planes = scene_cut_planes(scene)
    cut = np.empty((0, 2, 3))
    if planes:
        geometry, _, cut, _ = _clip_to_planes(geometry, planes)
    tris, hard, soft, soft_n = geometry
    lines = [hard, cut]
    if len(soft):
        # A soft edge is a profile where its two faces turn opposite ways
        # to the EYE — in perspective the sight line differs per edge.
        eye = camera.eye()
        e = np.array([eye.x(), eye.y(), eye.z()], dtype=np.float64)
        v = soft.mean(axis=1) - e
        fa = np.einsum("ij,ij->i", soft_n[:, 0], v)
        fb = np.einsum("ij,ij->i", soft_n[:, 1], v)
        lines.append(soft[np.isnan(fb) | ((fa < 0.0) != (fb < 0.0))])
    E = np.concatenate(lines)

    m = camera.projection_matrix() * camera.view_matrix()
    M = np.array(m.data(), dtype=np.float64).reshape(4, 4, order="F")

    def to_clip(p):
        return p @ M[:, :3].T + M[:, 3]

    t = camera.target
    w_t = float(to_clip(np.array([t.x(), t.y(), t.z()]))[3])
    if w_t <= 1e-9:
        return np.empty((0, 4))
    half_h = w_t * math.tan(math.radians(camera.fov_deg) / 2.0)
    scale = np.array([half_h * camera.aspect, half_h, w_t])

    def to_parallel(c):
        # (x/w, y/w) scaled to metres at the target's depth; w_t/w for the
        # depth, which grows toward the eye.
        w = c[..., 3:4]
        return np.concatenate([c[..., :2] / w, 1.0 / w], axis=-1) * scale

    T = _clip_triangles(to_clip(tris.reshape(-1, 3)).reshape(-1, 3, 4))
    A, B = _clip_segments(to_clip(E[:, 0]), to_clip(E[:, 1]))
    if not len(A):
        return np.empty((0, 4))
    T = to_parallel(T)
    L = np.stack([to_parallel(A), to_parallel(B)], axis=1)
    # A parallel camera looking down −Z onto that space: x right, y up, and
    # the depth growing away from it.
    top = OrbitCamera()
    top.perspective = False
    top.target = type(camera.target)(0.0, 0.0, 0.0)
    top.yaw, top.pitch = -math.pi / 2.0, math.pi / 2.0
    top.distance = float(max(T[..., 2].max() if len(T) else 0.0,
                             L[..., 2].max())) + 1.0

    class _NoSection:
        pass

    d = hlr_drawing(_NoSection(), top,
                    geometry=(T, L, np.empty((0, 2, 3)), np.empty((0, 2, 3))),
                    profiles=False, fills=False, caps=False)
    return d.segs
