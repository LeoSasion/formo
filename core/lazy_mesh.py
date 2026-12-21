# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""A deferred mesh's shape as arrays: what building it WOULD make, without
making a single Python object (the experimental engine's lazy meshes).

:func:`plan` replays :meth:`Mesh.bulk_weld`, :meth:`Mesh.add_edges_welded`
and :meth:`Mesh.add_faces_welded` on an empty mesh in Rust: the vertex
positions in ``mesh.vertices`` order, the edges in ``mesh.edges`` order
with their flags, the faces' corners as vertex indices and each edge's
incident faces in ``edge.faces`` order. tests/test_lazy_mesh_plan.py holds
it to the built mesh, index for index."""
from __future__ import annotations

from dataclasses import dataclass, field
from functools import lru_cache

import numpy as np

from core import _native, mesh as _mesh


@dataclass
class Plan:
    pos: np.ndarray            # (V, 3) float64 holding float32 values
    edges: np.ndarray          # (E, 2) int64 vertex indices, v0 → v1
    soft: np.ndarray           # (E,) bool
    hidden: np.ndarray         # (E,) bool
    curve: list                # (E,) int or None
    layer: list                # (E,) str or None
    corners: np.ndarray        # every ring corner, vertex index
    ring_sizes: np.ndarray
    ring_counts: np.ndarray    # rings per face
    ef_start: np.ndarray       # (E + 1,) CSR into ef_face
    ef_face: np.ndarray        # incident face index, edge.faces order
    extra: dict = field(default_factory=dict)

    @property
    def nfaces(self) -> int:
        return len(self.ring_counts)

    def edge_paint(self, rows):
        return welded_paint_rows(rows, self.extra.get("paint_endpoints"))


def welded_paint_rows(rows, endpoints):
    """Project sparse rows onto this weld without editing saved metadata."""
    if not endpoints or not isinstance(rows, list):
        return rows
    result = list(rows)
    for index, a, b in endpoints:
        result[index] = {**rows[index], "a": a, "b": b}
    return result


def binary_paint_rows(positions, edges, inverse, painted):
    if edges.dtype not in (np.int32, np.int64):
        edges = np.ascontiguousarray(edges, dtype=np.int64)
    return _native.native.binary_paint_rows(
        positions, np.ascontiguousarray(edges), inverse, painted, _mesh._KEY_SCALE, (10.0 ** -_mesh._KEY_DECIMALS) ** 2)


def weld(pos: np.ndarray, sequential: bool = False):
    """``(vpos, point_ids)``: what :meth:`Mesh.bulk_weld` returns on an EMPTY
    mesh, as positions instead of vertices (same order: the vertex list).
    ``sequential``: in the order :meth:`Mesh.vertex` called point by point
    makes them instead — the same vertices, each where its point comes."""
    pos = np.ascontiguousarray(pos, dtype=np.float32)
    sequential = bool(sequential)
    if not len(pos):
        return np.zeros((0, 3)), np.empty(0, dtype=np.int64)
    vpos, ids, _ = _native.require().weld_points(
        pos, _mesh._KEY_SCALE, (10.0 ** -_mesh._KEY_DECIMALS) ** 2,
        sequential=sequential)
    return vpos.astype(np.float64), ids


def plan(pos, edges, flags, curves, layers, layer_names, rings, sizes,
         counts, sequential=False, *, painted=None, paint_rows=None) -> Plan:
    """The built mesh of a format-3 block (already cleared of non-finite
    points), as :class:`Plan`. ``sequential``: built by the per-entity
    walk (vertices in the order each one's point comes)."""
    vpos, inverse = weld(pos, sequential)
    if edges.dtype.kind not in "iu" or rings.dtype.kind not in "iu":
        raise ValueError("deferred mesh vertex indices must be integers")

    def i64(rows):
        return np.ascontiguousarray(rows, dtype=np.int64)

    packed = None
    if curves is None and layers is None:
        packed = _native.native.planned_i32_topology(
            inverse, edges, rings, sizes, counts, flags)
    if packed is not None:
        sizes, counts, topology = packed
    else:
        # Keep NumPy's conversion and aliasing rules for other layouts.
        sizes, counts = i64(sizes), i64(counts)
        topology = _native.native.planned_topology(
            inverse, i64(edges), i64(rings), sizes, counts,
            np.ascontiguousarray(flags, dtype=np.uint8) if flags is not None else None,
            i64(curves) if curves is not None else None,
            i64(layers) if layers is not None else None,
        )
    all_edges, soft, hidden, curve, layer_ids, corners, ef_start, ef_face = topology
    if curve is None:
        curve = [None] * len(all_edges)
    layer = ([None] * len(all_edges) if layer_ids is None else
             [layer_names[i] if i is not None else None for i in layer_ids])
    result = Plan(vpos, all_edges, soft, hidden, curve, layer, corners,
                  sizes, counts, ef_start, ef_face)
    if isinstance(painted, list) and painted:
        endpoints = (_native.native.welded_paint_rows(pos, inverse, vpos, i64(edges[paint_rows]))
                     if paint_rows is not None else
                     binary_paint_rows(vpos, edges, inverse, painted))
        if endpoints:
            result.extra["paint_endpoints"] = endpoints
    return result


def plan_of(mesh) -> Plan | None:
    """The :class:`Plan` of a still-deferred mesh (memoised on it), or
    ``None`` once it is built or when it was never deferred."""
    if type(mesh) is not _mesh.DeferredMesh:
        return None
    d = mesh.__dict__
    hit = d.get("_deferred_plan")
    if hit is None:
        s = d["_deferred_source"]
        hit = d["_deferred_plan"] = plan(
            s["pos"], s["edges"], s["flags"], s["curves"], s["layers"],
            s["meta"].get("edge_layers") or [], s["rings"], s["sizes"],
            s["counts"], s.get("sequential", False), painted=s["meta"].get("edge_materials"),
            paint_rows=s.get("paint_rows"))
    return hit


@lru_cache(maxsize=1)
def _weld_limit(scale):
    # Keep the NumPy scalar. Rounding to float32 during this comparison
    # affects doubles just below the last admissible cell.
    return np.nextafter(np.float32(2**63 / scale), np.float32(0))


def drawing_plan(mesh, *, simple_rings=False) -> Plan | None:
    """Return topology only within the editable builder's weld range.

    A cached plan from another reader is not proof that the source passed
    this check. NumPy and Rust can quantize out-of-range points differently.
    """
    if type(mesh) is not _mesh.DeferredMesh:
        return None
    source = mesh.__dict__.get("_deferred_source")
    if source is None:
        return None
    extent = _native.native.drawing_extent(source, simple_rings)
    if extent is None or extent >= _weld_limit(_mesh._KEY_SCALE):
        return None
    return plan_of(mesh)


def placement_snapshot(plan, hypot, min_area):
    """Reuse the exact positions and triangles behind the workbench reply."""
    # Keep geometry only. The binding compares every input array, including
    # the sign of zero, before it reuses the immutable snapshot.
    previous = plan.extra.get("workbench_drawing")
    drawing = _native.native.placement_snapshot(
        plan.pos, plan.edges, plan.corners, plan.ring_sizes, plan.ring_counts,
        hypot, min_area, previous)
    if previous is not drawing:
        plan.extra["workbench_drawing"] = drawing
    return drawing


def drawing_source(mesh):
    """A deferred mesh's exact drawable topology and face attribute rows."""
    topology = drawing_plan(mesh)
    if topology is None:
        return None
    source = mesh.__dict__["_deferred_source"]
    table = source["meta"].get("face_attrs") or []
    empty = {}
    return topology, [table[i] if i >= 0 else empty for i in source["face_attr"].tolist()]


def maximal_rings(plan):
    """Corners and ring sizes after the copy and save paths drop nested holes."""
    corners, sizes, counts = plan.corners, plan.ring_sizes, plan.ring_counts
    if not (counts > 2).any():
        return corners, sizes, counts

    keep = plan.extra.get("keep_ring")
    if keep is None:
        from PySide6.QtGui import QVector3D

        from core._native import require
        from core.topology import _maximal_holes

        possible = require().nested_hole_faces(plan.pos, corners, sizes, counts)
        keep = np.ones(len(sizes), dtype=bool)
        if possible:
            rs = np.concatenate(([0], np.cumsum(sizes)))
            fr = np.concatenate(([0], np.cumsum(counts)))
            for face in possible:
                rows = range(int(fr[face]) + 1, int(fr[face + 1]))
                holes = [[QVector3D(*p) for p in plan.pos[corners[rs[k]:rs[k + 1]]].tolist()]
                         for k in rows]
                kept = {id(hole) for hole in _maximal_holes(holes)}
                for row, hole in zip(rows, holes):
                    keep[row] = id(hole) in kept
        plan.extra["keep_ring"] = keep
    if not keep.all():
        corners = corners[np.repeat(keep, sizes)]
        ring_face = np.repeat(np.arange(len(counts)), counts)
        counts = np.bincount(ring_face[keep], minlength=len(counts))
        sizes = sizes[keep]
    return corners, sizes, counts


def entity_count(mesh) -> int:
    """``len(mesh.faces) + len(mesh.edges)``, a lazy mesh left unbuilt."""
    plan = plan_of(mesh)
    if plan is not None:
        return plan.nfaces + len(plan.edges)
    return len(mesh.faces) + len(mesh.edges)


class PlannedVertices:
    """``mesh.vertices`` of a lazy mesh for code that only reads their
    positions: ``pv[i].position`` is the i-th planned vertex's position (a
    fresh QVector3D), ``len(pv)`` their count — nothing built."""

    __slots__ = ("pos",)

    class _V:
        __slots__ = ("position",)

        def __init__(self, p):
            from PySide6.QtGui import QVector3D
            self.position = QVector3D(float(p[0]), float(p[1]), float(p[2]))

    def __init__(self, pos):
        self.pos = pos

    def __len__(self):
        return len(self.pos)

    def __getitem__(self, i):
        return PlannedVertices._V(self.pos[int(i)])
