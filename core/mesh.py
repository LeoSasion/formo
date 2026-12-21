# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Shared-vertex, non-manifold connectivity mesh.

Level B+C of the topology-engine migration (see
``docs/halfedge-migration-plan.md``). Unlike the legacy ``core.geometry`` model
— where every ``Edge``/``Face`` stores its own *copies* of points and
connectivity is rediscovered by matching rounded positions — here a
:class:`Vertex` is a first-class **shared** object:

- an :class:`Edge` references two vertices and knows its incident faces (a
  *radial* list that may hold more than two — non-manifold is fine: three faces
  meet where two walls and a floor join);
- a :class:`Face` is bounded by loops of shared vertices, with optional holes;
- the :class:`Mesh` welds coincident positions to a single vertex on insert
  ("sticky" geometry) and maintains the incidence as geometry is added/removed.

This is the classic surface-modeller model. Moving a vertex moves every edge and face that
references it for free — no position-matching, no float tolerance.

This is the editable mesh owned by the scene and its command history.
FORMO's native core plans batch operations on its coordinates and indices.
"""
from __future__ import annotations

from itertools import accumulate, repeat
from types import MethodDescriptorType
from typing import Iterable, Optional

from PySide6.QtGui import QVector3D

from core import _native


# Weld tolerance — two positions within this many decimals (~0.1 mm at metric
# scale) are the same vertex. Same value as legacy ``core.topology``.
_KEY_DECIMALS = 4

# Monotonic id for drawn curves (circle/arc). Segments of one curve share it so
# selection groups them as one curve. Session-scoped; ``.igz`` load bumps it
# past any stored ids so new curves stay unique.
_CURVE_COUNTER = 1

# Distance tolerance for the stitch pass (a point this close to an edge counts
# as on it). Matches the weld key resolution.
_STITCH_TOL = 1e-4


_KEY_SCALE = 10.0 ** _KEY_DECIMALS
_WELD_STEP = 10.0 ** -_KEY_DECIMALS
_WELD_DISTANCE2 = _WELD_STEP * _WELD_STEP


def _key(p: QVector3D) -> tuple[int, int, int]:
    # Integer grid cells (same partition as rounding to _KEY_DECIMALS):
    # neighbouring cells are ±1, so the boundary probes in _lookup and
    # weld_coincident need no float rounding — the rounding calls dominated
    # large imports.
    x, y, z = p.toTuple()
    return (round(x * _KEY_SCALE),
            round(y * _KEY_SCALE),
            round(z * _KEY_SCALE))


def _cells_beside_held(keys, reg, offsets) -> list:
    """Indices (sorted) of the ``keys`` with a cell held in ``reg`` among
    their ``offsets`` — the only vertices the cross-cell weld may move."""
    import numpy as np
    held = list(reg.keys())
    if not held:
        return []
    k = np.asarray(keys, dtype=np.int64).reshape(-1, 3)
    h = np.asarray(held, dtype=np.int64).reshape(-1, 3)
    lo = np.minimum(k.min(axis=0), h.min(axis=0)) - 1
    span = np.maximum(k.max(axis=0), h.max(axis=0)) - lo + 2
    if float(span[0]) * float(span[1]) * float(span[2]) >= 2.0 ** 62:
        # Too far apart to code a cell in one integer: every vertex.
        return list(range(len(keys)))
    s1, s2 = int(span[1]) * int(span[2]), int(span[2])

    def code(a):
        a = a - lo
        return a[:, 0] * s1 + a[:, 1] * s2 + a[:, 2]

    held_codes = np.unique(code(h))
    mine = code(k)
    near = np.zeros(len(keys), dtype=bool)
    for dx, dy, dz in offsets:
        q = mine + (dx * s1 + dy * s2 + dz)
        j = np.searchsorted(held_codes, q)
        j[j >= len(held_codes)] = len(held_codes) - 1
        near |= held_codes[j] == q
    return np.flatnonzero(near).tolist()


def _weld_candidates(keys):
    """Which distinct cells touch another input cell (26 neighbours)."""
    import numpy as np
    from core._native import require
    cells = np.require(keys, dtype=np.int64, requirements=("C", "A"))
    return require().weld_cells(cells)[2]


def edge_material_key(a, b) -> tuple:
    """Stable, direction-independent key for sparse serialized edge paint."""
    def point(value):
        coords = value.toTuple() if hasattr(value, "toTuple") else value
        return tuple(round(float(c) * _KEY_SCALE) for c in coords)
    return tuple(sorted((point(a), point(b))))


class Vertex:
    """A shared point in the mesh.

    Coincident positions weld to one ``Vertex`` (the :class:`Mesh` registry
    guarantees this), so moving it moves every edge and face that references it.
    ``edges`` holds the incident edges, maintained by the mesh.
    """

    __slots__ = ("position", "edges")

    def __init__(self, position: QVector3D | list[float]) -> None:
        # Bulk import already has the three numbers. Construct exactly one
        # owned vector, while still copying mutable vectors from callers.
        self.position = (QVector3D(*position) if isinstance(position, list)
                         else QVector3D(position))
        self.edges: set[Edge] = set()

    def faces(self) -> set[Face]:
        """Faces touching this vertex (via its incident edges)."""
        out: set[Face] = set()
        for e in self.edges:
            out.update(e.faces)
        return out

    def __repr__(self) -> str:  # pragma: no cover - debug aid
        p = self.position
        return f"Vertex({p.x():.3f}, {p.y():.3f}, {p.z():.3f})"


class Edge:
    """A segment between two shared vertices.

    ``faces`` is the *radial* list of incident faces — 0, 1, 2, or more. More
    than two is non-manifold and fully supported (it is the common case in
    architecture). Maintained by the mesh.
    """

    __slots__ = ("v0", "v1", "faces", "soft", "curve", "layer",
                 "hidden", "material")

    def __init__(self, v0: Vertex, v1: Vertex) -> None:
        self.v0 = v0
        self.v1 = v1
        self.faces: list[Face] = []
        # A "soft" edge is a curve segment (circle/arc): kept in the topology but
        # hidden from the edge render, so the curve reads smooth.
        self.soft: bool = False
        # A "hidden" edge is fully invisible: unlike soft it draws neither
        # as a line nor as a profile/silhouette (imported foliage cards —
        # the leaf's outline is its texture mask, not its quad).
        self.hidden: bool = False
        # Independent edge paint. Unpainted edges keep None and inherit a
        # container's material only in the By material display mode.
        self.material: dict | None = None
        # Layer / tag name (None = default layer).
        self.layer = None
        # Segments of one drawn curve (circle/arc) share a ``curve`` id, so
        # selecting one segment selects the whole curve (a curve entity).
        # ``None`` for a plain edge. A split just leaves each side's segments with
        # the same id → the pieces select as separate arcs.
        self.curve: int | None = None

    # Position accessors keep parity with the legacy ``Edge.a`` / ``Edge.b`` so
    # read-only consumers (render, bounds) port with minimal churn.
    @property
    def a(self) -> QVector3D:
        return self.v0.position

    @property
    def b(self) -> QVector3D:
        return self.v1.position

    def other(self, v: Vertex) -> Vertex:
        """The endpoint that is not ``v``."""
        return self.v1 if v is self.v0 else self.v0

    def has(self, v: Vertex) -> bool:
        return v is self.v0 or v is self.v1

    def length(self) -> float:
        return (self.v1.position - self.v0.position).length()

    def __repr__(self) -> str:  # pragma: no cover - debug aid
        return f"Edge({self.v0!r} -> {self.v1!r})"


#: The ``Face.attrs`` keys that make up a face's PAINT — how it looks (colour
#: or texture, and its opacity) plus the material identity that survives the
#: churn. ``layer`` and ``ifc`` are deliberately NOT here: they travel by their
#: own rules (new geometry belongs to the active tag, and a BIM tag extends its
#: object). Anything that hands paint from one face to another — a face carved
#: out of another, an extrusion's walls — keys on these.
PAINT_KEYS = ("color", "mat", "texture", "opacity")

#: Everything an edge carries besides its two ends, in the order
#: :meth:`Mesh.add_edges_welded` reads them.
#:
#: Any code that rebuilds a mesh from bare coordinates has to carry these
#: across, and forgetting one is invisible until a user hits it. Grouping a
#: cylinder once showed every facet seam because ``soft`` was dropped; then
#: Marco hid an edge, grouped the drawing, and the edge came back (2026-09-10)
#: because ``hidden`` was added to ``Edge`` later and only some of the copies
#: learned about it. Adding a flag here now teaches every one of them at once.
EDGE_FLAG_NAMES = ("soft", "curve", "layer", "hidden", "material")
EDGE_FLAG_DEFAULTS = (False, None, None, False, None)


def edge_flags(edge) -> tuple:
    """The edge's flags as a tuple, ready to travel with its coordinates."""
    import copy
    return tuple(copy.deepcopy(value) if name == "material" and value else value
                 for name, value in ((name, getattr(edge, name, default))
                                     for name, default in
                                     zip(EDGE_FLAG_NAMES, EDGE_FLAG_DEFAULTS)))


def edge_is_plain(edge) -> bool:
    """True when there is nothing to carry: a bare, visible, untagged edge."""
    return edge_flags(edge) == EDGE_FLAG_DEFAULTS


def stamp_edge_flags(edge, flags) -> None:
    """Put back what :func:`edge_flags` took."""
    for name, value in zip(EDGE_FLAG_NAMES, flags):
        if name == "material" and value:
            import copy
            value = copy.deepcopy(value)
        setattr(edge, name, value)


def _newell_normal(loop: list[Vertex]) -> QVector3D:
    """Accumulate Newell's area-weighted normal in double precision."""
    if not loop:
        return QVector3D()

    first_x, first_y, first_z = loop[0].position.toTuple()
    x0, y0, z0 = first_x, first_y, first_z
    nx = ny = nz = 0.0
    for i in range(1, len(loop)):
        x1, y1, z1 = loop[i].position.toTuple()
        nx += (y0 - y1) * (z0 + z1)
        ny += (z0 - z1) * (x0 + x1)
        nz += (x0 - x1) * (y0 + y1)
        x0, y0, z0 = x1, y1, z1

    # Close the loop with the coordinates already read for its first vertex.
    return QVector3D(nx + (y0 - first_y) * (z0 + first_z),
                     ny + (z0 - first_z) * (x0 + first_x),
                     nz + (x0 - first_x) * (y0 + first_y))


class Face:
    """A planar polygon: an outer ``loop`` of shared vertices, plus optional
    inner ``hole_loops``. Geometry is derived from the vertices' positions, so
    it follows automatically when a shared vertex moves.

    Connectivity is kept as vertex loops (``loop`` / ``hole_loops``). The
    ``vertices`` and ``holes`` properties return the same loops as plain
    positions, matching the legacy ``core.geometry.Face`` read interface — so
    rendering, bounds and ``.igz`` save consume a ``mesh.Face`` unchanged (M1).
    """

    __slots__ = ("loop", "hole_loops", "interior", "attrs")

    def __init__(
        self, loop: list[Vertex], hole_loops: Optional[list[list[Vertex]]] = None
    ) -> None:
        self.loop = list(loop)
        self.hole_loops = [list(h) for h in hole_loops] if hole_loops else []
        # Interior partition: a face *inside* a solid (the slab a Ctrl-push
        # keeps, a wall two rooms share) rather than on its boundary. Marked by
        # ``core.orient.orient_outward`` (and the plane rebuild) so volumetric
        # queries — parity ray-casting, signed volume — skip it: an interior
        # face is not part of the boundary, and counting a ray crossing
        # through it would corrupt every inside/outside answer.
        self.interior = False
        # User-facing attributes that must survive the engine's face churn
        # (materials, future BIM tags). The rebuild/dissolve/dedupe/fold paths
        # replace face objects, so each inheritance point carries this dict to
        # the surviving/covering face — see tests/test_face_attrs.py.
        self.attrs: dict = {}

    # ---- Legacy-compatible read interface (positions) -----------------------
    @property
    def vertices(self) -> list[QVector3D]:
        return [v.position for v in self.loop]

    @property
    def holes(self) -> list[list[QVector3D]]:
        return [[v.position for v in h] for h in self.hole_loops]

    # ---- Geometry (ported from legacy Face, over shared positions) ----------
    def _newell(self) -> QVector3D:
        """Newell's area-weighted normal, accumulated in DOUBLE precision.

        Summing in ``QVector3D`` (float32) left a horizontal face — every
        vertex at the same z — with a normal like ``(2.9e-6, 0, 1)``, and
        small faces far from the origin up to ``(6e-4, 0, 1)``. Harmless for
        shading, fatal for texture projection: the .skp basis is ``Z × n``,
        which snaps to the world axes only for a vertical normal, so that
        noise turned the projection 90° against the plane the .skp writer
        computes in float64 from the same vertices (Marco's pool: every
        horizontal countertop, floor and slab of the .skp). Doubles make
        a constant-z face exactly vertical, like the writer's own plane."""
        return _newell_normal(self.loop)

    def normal(self) -> QVector3D:
        if len(self.loop) < 3:
            return QVector3D(0.0, 0.0, 1.0)
        n = self._newell()
        length = n.length()
        if length < 1e-9:
            return QVector3D(0.0, 0.0, 1.0)
        # Divided by hand, NOT QVector3D.normalized(): Qt returns a NULL
        # vector for anything shorter than 1e-5 (its float qFuzzyIsNull) —
        # four orders of magnitude above the guard right above this line. So
        # a sliver whose Newell normal fell in [1e-9, 1e-5] got (0, 0, 0)
        # instead of the (0, 0, 1) this function promises, and a zero normal
        # is a WILDCARD: ``dot(anything, zero) == 0`` passes every plane
        # test. One 3 mm² sliver imported from a .skp file made every line
        # drawn anywhere in its group rebuild "its" plane, wiping all 447
        # faces (Plaza Yanque, 2026-09-10). Dividing keeps the real
        # direction, which is also strictly more informative.
        return n / length

    def area(self) -> float:
        if len(self.loop) < 3:
            return 0.0
        return 0.5 * self._newell().length()

    def net_area(self) -> float:
        """``area()`` with the hole loops subtracted: the surface a
        person measuring the face means — a wall's window opening is
        not wall. ``area()`` itself stays gross on purpose (the engine
        reads it: heal thresholds, the dominant normal), so the
        user-facing numbers — Entity Info, quantities, labels — read
        this one instead (#742)."""
        if len(self.loop) < 3:
            return 0.0
        area = self.area()
        for hole in self.hole_loops:
            if len(hole) >= 3:
                area -= 0.5 * _newell_normal(hole).length()
        return max(area, 0.0)

    def centroid(self) -> QVector3D:
        count = len(self.loop)
        if count == 0:
            return QVector3D(0.0, 0.0, 0.0)
        cx = sum(v.position.x() for v in self.loop) / count
        cy = sum(v.position.y() for v in self.loop) / count
        cz = sum(v.position.z() for v in self.loop) / count
        return QVector3D(cx, cy, cz)

    def triangulate(self, normal: QVector3D | None = None
                    ) -> list[tuple[QVector3D, QVector3D, QVector3D]]:
        n = len(self.loop)
        if n < 3:
            return []
        if n == 3 and not self.hole_loops:
            a, b, c = self.loop
            return [(a.position, b.position, c.position)]
        from core.triangulate import triangulate

        return triangulate(self.vertices, self.holes,
                           normal if normal is not None else self.normal())

    def __repr__(self) -> str:  # pragma: no cover - debug aid
        return f"Face({len(self.loop)} verts, {len(self.holes)} holes)"


# A plugin may temporarily replace even a slot or the conversion method
# on the class. In that case a read can change what a later corner sees.
_VECTOR_TUPLE = QVector3D.toTuple
_VECTOR_READ = QVector3D.__getattribute__
# Keep the live mapping proxies. Comparing a descriptor through the
# class can execute plugin code before any instance has been visited.
_VERTEX_FIELDS = vars(Vertex)
_FACE_FIELDS = vars(Face)
_POSITION = Vertex.position
_FACE_LOOP = Face.loop
_FACE_HOLES = Face.hole_loops
_EDGE_READS = {k: vars(Edge)[k] for k in ("a", "b", "v0", "v1", "faces", "soft", "hidden", "curve")}


def standard_point_reads():
    """May a coordinate stream share the first read of each vertex?"""
    return (type(_VECTOR_TUPLE) is MethodDescriptorType
            and QVector3D.toTuple is _VECTOR_TUPLE
            and QVector3D.__getattribute__ is _VECTOR_READ
            and Vertex.__getattribute__ is object.__getattribute__
            and _VERTEX_FIELDS.get("position") is _POSITION
            and Face.__getattribute__ is object.__getattribute__
            and _FACE_FIELDS.get("loop") is _FACE_LOOP
            and _FACE_FIELDS.get("hole_loops") is _FACE_HOLES
            and Face.__hash__ is object.__hash__ and Face.__eq__ is object.__eq__)


def standard_edge_reads():
    """Batch only plain slots with the original endpoint properties."""
    fields = vars(Edge)
    dynamic = {"__getattr__", "__getattribute__", "__eq__", "__hash__"}
    return (_VERTEX_FIELDS.get("position") is _POSITION
            and not any(dynamic.intersection(d) for d in (fields, _VERTEX_FIELDS, _FACE_FIELDS))
            and all(fields.get(k) is ref for k, ref in _EDGE_READS.items()))


_SOLID_READS = (Face.normal, Face._newell, Face.triangulate, Face.vertices, Face.holes,
                QVector3D.x, QVector3D.y, QVector3D.z)


def standard_solid_reads():
    """Can a solid check inspect one room without calling custom face readers?"""
    get = _FACE_FIELDS.get
    reads = (get("normal"), get("_newell"), get("triangulate"), get("vertices"), get("holes"),
             QVector3D.x, QVector3D.y, QVector3D.z)
    return standard_point_reads() and all(a is b for a, b in zip(reads, _SOLID_READS))


def _junction_breaks(edges, large):
    """Keep the live order of the two curve neighbours at each attachment."""
    from core._native import native, qt_hypot

    own = set(edges)
    seen = set()
    tests, ids = [], []
    for edge in edges:
        for v in (edge.v0, edge.v1):
            if len(v.edges) <= 2 or v in seen:
                continue
            seen.add(v)
            mine, others = [], []
            for e in v.edges:
                (mine if e in own else others).append(e)
            if len(mine) != 2:
                continue
            a = mine[0].other(v).position.toTuple()
            b = mine[1].other(v).position.toTuple()
            p = v.position.toTuple()
            for e in others:
                # Keep coordinates in a single buffer, without a tree of
                # live tuples for every four-point junction test.
                tests.extend(p)
                tests.extend(a)
                tests.extend(b)
                tests.extend(e.other(v).position.toTuple())
                ids.append(id(v))
    if not tests:
        return []
    hypot = qt_hypot(calibrate=large or len(ids) >= 512)
    cuts = native.curve_junction_cuts(tests, hypot, qt_vector=QVector3D)
    return [ids[i] for i in cuts]


_NEWELL_PLANE = _newell_normal
_PLANE_READERS = tuple(
    (vars(cls), name, vars(cls).get(name))
    for cls, fields in ((Face, ("normal", "_newell", "vertices", "holes")),
                        (QVector3D, ("dotProduct", "normalized", "length", "x", "y", "z", "__truediv__")))
    for name in fields
)


def standard_plane_reads():
    """Projection may only reuse coordinates under the built-in plane operations."""
    return (_newell_normal is _NEWELL_PLANE
            and all(fields.get(name) is original for fields, name, original in _PLANE_READERS))


def packed_vertex_rows(corners):
    """Return distinct positions and corner indices for an ordinary mesh."""
    from inspect import getattr_static
    from types import BuiltinFunctionType, GetSetDescriptorType
    from core._native import native

    # No face methods are needed here. In particular the class-level
    # form of a plugin's toTuple descriptor may have side effects.
    if ("__getattribute__" in _VERTEX_FIELDS or "__getattr__" in _VERTEX_FIELDS
            or _VERTEX_FIELDS.get("position") is not _POSITION
            or type(_VECTOR_TUPLE) is not MethodDescriptorType
            or getattr_static(QVector3D, "toTuple", None) is not _VECTOR_TUPLE
            or getattr_static(QVector3D, "__getattribute__", None) is not _VECTOR_READ
            or type(getattr_static(QVector3D, "__dict__", None)) is not GetSetDescriptorType
            or type(native.first_use_objects) is not BuiltinFunctionType):
        return None
    return native.unique_vertex_rows(corners, (Vertex, QVector3D))


def packed_outer_rows(faces):
    """Return float32 corners and offsets for ordinary nonempty face rings.

    Keep the actual references, including unregistered vertices. Repeated
    points share a single read. A custom vertex or vector can change on its
    next read and must be visited in order by the caller.
    """
    from core._native import native

    if type(faces) is not list or not standard_point_reads():
        return None
    refs, offsets = [], [0]
    for face in faces:
        if type(face) is not Face or type(face.loop) is not list or not face.loop:
            return None
        for v in face.loop:
            if type(v) is not Vertex or type(v.position) is not QVector3D or v.position.__dict__:
                return None
        refs.extend(face.loop)
        offsets.append(len(refs))
    return native.drawing_mesh_rows(refs, len(refs), len(refs))[0], offsets


class Mesh:
    """Owns the shared vertices, edges and faces and keeps their incidence in
    sync. The single place geometry is mutated; all welding happens here.
    """

    def __init__(self) -> None:
        self._registry: dict[tuple, Vertex] = {}
        # Moved vertices waiting for a key another vertex still holds (see
        # _rekey).
        self._displaced: dict[tuple, list[Vertex]] = {}
        #: Set by every mutation primitive; the viewport's cached group chunk
        #: clears it after (re)validating — an O(1) dirty signal so render
        #: caches never content-hash a 131k-vertex mesh per scene change.
        self._chunk_dirty = True
        # Bumped by every mutation primitive: a cheap 'has this mesh
        # changed since I looked' for caches that must never build a
        # chunk to find out (the container box's point arrays).
        self._mut_serial = 0
        self.vertices: list[Vertex] = []
        self.edges: list[Edge] = []
        self.faces: list[Face] = []

    # ---- Vertices -----------------------------------------------------------
    def _lookup(self, position: QVector3D) -> Optional[Vertex]:
        """The registered vertex within weld tolerance of ``position``, or
        ``None``. Rounding alone has a boundary hole: two points 2e-6 apart
        can straddle a 0.5e-4 rounding edge and land in different cells (a
        slanted plane's corner computed via two float paths) — so a miss in
        the exact cell probes the neighbouring cells and checks real
        distance."""
        k = _key(position)
        v = self._registry.get(k)
        if v is not None:
            return v
        return self._probe_neighbours(k, position)

    def _probe_neighbours(self, k, position: QVector3D) -> Optional[Vertex]:
        """The boundary-hole rescue of :meth:`_lookup`: probe the 26 cells
        around ``k`` and accept a vertex within real weld distance."""
        kx, ky, kz = k
        return _native.native.probe_neighbour(
            self._registry, kx, ky, kz, position, _WELD_DISTANCE2)

    def vertex(self, position: QVector3D) -> Vertex:
        """Get-or-create the shared vertex at ``position`` (welds coincident
        points to one object)."""
        k = _key(position)
        v = self._registry.get(k)
        if v is None:
            v = self._probe_neighbours(k, position)
        if v is None:
            v = Vertex(position)
            self._registry[k] = v
            self.vertices.append(v)
        return v

    def vertex_at(self, position: QVector3D) -> Optional[Vertex]:
        """The existing vertex at ``position``, or ``None``."""
        return self._lookup(position)

    def registers(self, v: Vertex) -> bool:
        """Whether this mesh files ``v`` itself — by identity, not by what
        stands at its position. A moved vertex that lands on another one
        for a moment (a Move preview passing over a corner) waits in
        ``_displaced`` while the other keeps the key: it is still this
        mesh's vertex, and a dimension holding it must not let go (#563).
        A vertex welded away or erased is filed nowhere."""
        k = _key(v.position)
        holder = self._registry.get(k)
        if holder is v:
            return True
        waiting = self._displaced.get(k)
        if waiting and any(w is v for w in waiting):
            return True
        if holder is None:
            return self._probe_neighbours(k, v.position) is v
        return False

    # ---- Edges --------------------------------------------------------------
    def find_edge(self, v0: Vertex, v1: Vertex) -> Optional[Edge]:
        """The edge between two vertices (either orientation), or ``None``.
        O(degree) via the smaller vertex's incidence — no list scan."""
        small = v0 if len(v0.edges) <= len(v1.edges) else v1
        target = v1 if small is v0 else v0
        for e in small.edges:
            if e.other(small) is target:
                return e
        return None

    @staticmethod
    def next_curve_id() -> int:
        """A fresh curve id — for tools that re-create curve edges (paste,
        offset) and must give the copy its own contour identity."""
        global _CURVE_COUNTER
        cid = _CURVE_COUNTER
        _CURVE_COUNTER += 1
        return cid

    def tag_curve(self, loop_points, closed: bool = True) -> int | None:
        """Mark every edge lying along the drawn ``loop_points`` path as one
        curve (a fresh id), so selecting any segment selects the whole circle/arc.
        Robust to splits: an edge is tagged when both its endpoints fall on one
        of the loop's segments, so a segment split by crossing geometry still has
        all its pieces tagged. Returns the id, or ``None`` if nothing matched."""
        return self.tag_curves([loop_points], closed=closed)[0]

    def tag_curves(self, paths, *, closed: bool) -> list[int | None]:
        """Apply paths in order. The first path to claim an edge keeps it.
        An empty or entirely pre-tagged path consumes no curve number.
        """
        from core._native import native, qt_hypot
        from core.topology import _point_on_seg_incl

        points = [list(path) for path in paths]
        if not points:
            return []
        self._chunk_dirty = True
        self._mut_serial += len(points)
        ids = [None] * len(points)
        size = sum(len(path) for path in points if len(path) >= 2)
        if not size:
            return ids
        edges = [e for e in self.edges if e.curve is None]
        if not edges:
            return ids

        def qt_on(i, k, j):
            path = points[k]
            a, b = path[j], path[(j + 1) % len(path)]
            e = edges[i]
            return _point_on_seg_incl(e.a, a, b) and _point_on_seg_incl(e.b, a, b)

        groups = native.tag_curve_paths(
            [[p.toTuple() for p in path] for path in points],
            [(e.a.toTuple(), e.b.toTuple()) for e in edges], bool(closed),
            qt_hypot(calibrate=len(edges) * size >= 16384), qt_on=qt_on)
        for k, hits in enumerate(groups):
            if hits:
                ids[k] = cid = Mesh.next_curve_id()
                for i in hits:
                    edges[i].curve = cid
        return ids

    def curve_edges(self, edge) -> list:
        """All edges sharing ``edge``'s curve id (``[edge]`` if it has none)."""
        cid = getattr(edge, "curve", None)
        if cid is None:
            return [edge]
        return [e for e in self.edges if e.curve == cid]

    def resplit_curves(self) -> None:
        """Re-partition curve ids into contiguous contours.

        A curve breaks where its own connectivity isn't a simple chain
        (curve-degree ≠ 2), or where other geometry attaches IN ITS PLANE (a
        line crossing or touching the circle). Each resulting chain
        keeps/gets its own id — so a circle crossed by a square's edges
        selects as two separate arcs ('two contours'). A pristine circle
        stays one curve, and so does the rim of a cylinder: its side seams
        leave the circle's plane, and counting them broke the rim into one
        curve per segment on every copy, explode or solid operation."""
        self._chunk_dirty = True
        self._mut_serial += 1
        global _CURVE_COUNTER
        by_id: dict[int, list[Edge]] = {}
        for e in self.edges:
            if e.curve is not None:
                by_id.setdefault(e.curve, []).append(e)
        from core._native import native

        large = sum(map(len, by_id.values())) >= 1024
        for cid, edges in by_id.items():
            if len(edges) <= 1:
                continue
            rows = []
            for e in edges:
                rows.extend((id(e), id(e.v0), id(e.v1)))
            ranks = native.curve_partitions(rows, _junction_breaks(edges, large))
            if ranks is None:
                continue
            first = _CURVE_COUNTER
            _CURVE_COUNTER += max(ranks)
            for e, rank in zip(edges, ranks):
                e.curve = cid if rank == 0 else first + rank - 1

    def _link_edge(self, v0: Vertex, v1: Vertex) -> Edge:
        self._chunk_dirty = True
        self._mut_serial += 1
        e = self.find_edge(v0, v1)
        if e is not None:
            return e
        e = Edge(v0, v1)
        v0.edges.add(e)
        v1.edges.add(e)
        self.edges.append(e)
        return e

    def add_edge(self, a: QVector3D, b: QVector3D) -> Edge:
        """Add a free edge between two positions (welding endpoints, deduping
        the edge). Returns the existing edge if it is already there."""
        v0 = self.vertex(a)
        v1 = self.vertex(b)
        if v0 is v1:
            raise ValueError("degenerate edge: endpoints weld to one vertex")
        return self._link_edge(v0, v1)

    def _detach_edge(self, e: Edge) -> None:
        self._chunk_dirty = True
        self._mut_serial += 1
        e.v0.edges.discard(e)
        e.v1.edges.discard(e)

    def remove_edge(self, e: Edge, *, _detached: set[Edge] | None = None) -> None:
        """Detach and drop an edge. Callers remove any incident faces first when
        needed. A batch can update incidence now and compact the list once."""
        self._detach_edge(e)
        if _detached is not None:
            _detached.add(e)
        elif e in self.edges:
            self.edges.remove(e)

    def compact_detached_edges(self, detached: set[Edge]) -> None:
        """Publish the surviving edges in their original order, in place."""
        if detached:
            self.edges[:] = [e for e in self.edges if e not in detached]

    def prune_orphan_vertices(self) -> int:
        """Drop vertices nothing references any more. Returns how many went.

        ``remove_edge`` detaches an edge from its endpoints and leaves the
        endpoints in the mesh, so every erase used to leave its vertices
        behind. They do not draw and ``bounds()`` ignores them, which is why
        it went unseen for so long — Marco only hit it when a stray line 16 km
        out was deleted and the leftovers were all the document had, so
        zoom-to-extents had nothing to find and could not bring him back.

        The full sweep — this one plus the registry entries that point at
        vertices the mesh no longer owns — is :meth:`purge_debris`.
        """
        return self.purge_debris()[0]

    def purge_debris(self) -> tuple[int, int]:
        """Deep clean: drop the vertices nothing holds and the position
        entries that would hand one back. Returns
        ``(vertices dropped, ghost entries dropped)``.

        ``remove_face`` and ``remove_edge`` are deliberately additive — an
        edge may border another face, a corner may be left standing as a
        line — so whoever removes geometry that nothing else wants has to
        say so. Erasing does (``prune_orphan_vertices``); grouping did not:
        it carves faces and edges out of the loose mesh into a new container
        and the corners only they used stayed behind, invisible and
        unreferenced — eight of them for a whole box turned into a
        component. Nothing draws them, ``bounds()`` ignores them and the
        file format only stores what a face or an edge holds, so they die on
        save; but for the rest of the session they stay in the position
        registry, and the next thing drawn there welds to a ``Vertex`` the
        mesh no longer lists.

        That is the "ghost point" of the report: nothing draws it, nothing
        picks it, and yet a new face drawn at the spot ends up cut through
        it. The registry is therefore swept by IDENTITY, never by position
        key: an entry whose vertex is not in ``self.vertices`` goes, and so
        does a moved vertex still waiting in ``_displaced``.

        A face holds real ``Vertex`` objects in its loops, so "has no edges"
        is not enough on its own: the corners of a face with no free edges
        would go with it. Both are checked.
        """
        from core._native import native

        rings = (ring for f in self.faces for ring in (f.loop, *f.hole_loops))
        dropped, kept, ghosts, queues = native.mesh_debris(
            self.vertices, [v for v in self.vertices if not v.edges], rings,
            self._registry, self._displaced)
        for k, waiting in zip(list(self._displaced), queues, strict=True):
            if waiting:
                self._displaced[k] = waiting
            else:
                del self._displaced[k]
        if not dropped and not ghosts:
            return 0, 0
        if kept is not None:
            self.vertices[:] = kept
        for k in ghosts:
            del self._registry[k]
        self._chunk_dirty = True
        self._mut_serial += 1
        return dropped, len(ghosts)

    def relink_vertices(self, vertices) -> None:
        """Re-attach vertices a previous :meth:`drop_orphan_vertices` took
        out (redo), preserving their identity; a position already filed
        under another vertex keeps that one."""
        present = {id(v) for v in self.vertices}
        for v in vertices:
            if id(v) in present:
                continue
            self.vertices.append(v)
            present.add(id(v))
            self._registry.setdefault(_key(v.position), v)
        self._chunk_dirty = True
        self._mut_serial += 1

    def drop_orphan_vertices(self, vertices) -> int:
        """Drop the given vertices that nothing references any more — the
        targeted twin of :meth:`prune_orphan_vertices`, for an undo that
        knows exactly which vertices it created (no pass over the model).
        A face's corners always carry its boundary edges, so a vertex with
        no edges is in no face. The registry is cleaned by identity."""
        doomed = {id(v) for v in vertices if not v.edges}
        doomed &= {id(v) for v in self.vertices}
        if not doomed:
            return 0
        self.vertices[:] = [v for v in self.vertices if id(v) not in doomed]
        for v in vertices:
            if id(v) in doomed:
                k = _key(v.position)
                if self._registry.get(k) is v:
                    del self._registry[k]
        self._chunk_dirty = True
        self._mut_serial += 1
        return len(doomed)

    # ---- Bulk construction (imports / .igz load) ----------------------------
    def bulk_weld(self, pos, *, with_positions=False, source_order=False):
        """Weld a ``(P, 3)`` float array of positions into shared vertices —
        the exact vectorized equivalent of calling :meth:`vertex` on each
        point in order. Returns ``(vobjs, point_ids)``: the list of distinct
        :class:`Vertex` objects touched and a ``(P,)`` index array mapping
        each input point to its vertex in that list. With ``with_positions``,
        also return the welded float32 coordinates in vertex order.
        ``source_order`` preserves scalar insertion order in the mesh and
        registry. The returned table and ids are always local to this call.

        Parity strategy: a cell with NO neighbouring cell present (in the
        batch or the pre-existing registry) can never weld across a boundary
        — all its points resolve to one vertex at its first point, no probe
        needed. Points in *candidate* cells (a neighbour exists) replay the
        sequential per-point logic exactly, probes and all — including the
        subtle case where a probe welds a point WITHOUT claiming its cell,
        so a later, farther point of the same cell creates its own vertex."""
        import struct
        import numpy as np
        # Round-trip through float32 first: the sequential path stores every
        # position in a QVector3D (C float), so cell keys and probe distances
        # are computed on float32 values — a float64 input must quantize the
        # same way or boundary cells (and thus welds) diverge.
        pos = np.ascontiguousarray(pos, dtype=np.float32)
        if not len(pos):
            if with_positions:
                return [], np.empty(0, dtype=np.int64), np.empty((0, 3), dtype=np.float32)
            return [], np.empty(0, dtype=np.int64)
        # Promote only the scaled keys. Keep the original positions as f32
        # for QVector3D and round in place, with ties going to even.
        scaled = np.multiply(pos, _KEY_SCALE, dtype=np.float64)
        keys = np.rint(scaled, out=scaled).astype(np.int64)
        del scaled
        from core._native import require
        first, inverse, candidate = require().weld_cells(keys, self._registry)
        registry = self._registry
        vertices = self.vertices
        before = len(vertices)
        # Isolated cells are emitted first. No later probe can reach them,
        # so only the candidate subset needs an object-to-index mapping.
        mixed = candidate.any()
        isolated = first[~candidate] if mixed else first
        positions = pos[isolated]
        vobjs = [Vertex(p) for p in positions.tolist()]
        # Packed native int64 triples already match the registry's keys.
        # Unpack directly to tuples without a second list of every key.
        registry.update(zip(struct.iter_unpack("=qqq", keys[isolated]), vobjs))
        vertices.extend(vobjs)
        if not mixed:
            point_ids = inverse.astype(np.int64, copy=False)
            return (vobjs, point_ids, positions) if with_positions else (vobjs, point_ids)

        # Revisit candidate points in input order, including every use of a
        # cell that might have welded to a neighbour without claiming it.
        rank = np.cumsum(~candidate, dtype=np.int64) - 1
        point_ids = rank[inverse]
        cp = np.flatnonzero(candidate[inverse])
        probe = self._probe_neighbours
        touched = {}
        for i, cell, xyz in zip(cp.tolist(), keys[cp].tolist(), pos[cp].tolist()):
            k = tuple(cell)
            v = registry.get(k)
            if v is None:
                p = QVector3D(*xyz)
                v = probe(k, p)
                if v is None:
                    v = Vertex(p)
                    registry[k] = v
                    vertices.append(v)
            j = touched.setdefault(v, len(vobjs))
            if j == len(vobjs):
                vobjs.append(v)
            point_ids[i] = j
        if source_order and len(isolated) and len(vertices) > before + len(isolated):
            # Only a mixture of new isolated and new candidate vertices
            # could have changed insertion order. Leave old objects and
            # the local ids alone and publish new registry entries in order.
            first_use, _ = require().first_use_indices(point_ids, len(vobjs))
            order = point_ids[first_use]
            added = set(vertices[before:])
            ordered = [vobjs[i] for i in order.tolist() if vobjs[i] in added]
            vertices[before:] = ordered
            for vertex in ordered:
                key = _key(vertex.position)
                registry[key] = registry.pop(key)
        if with_positions:
            # A candidate may have welded to an older vertex, so use
            # the resolved positions for this subset, in first-use order.
            resolved = np.asarray([v.position.toTuple() for v in touched], dtype=np.float32)
            return vobjs, point_ids, np.concatenate((positions, resolved))
        return vobjs, point_ids

    def add_edges_welded(self, vobjs, ia, ib, flags=None):
        """Create the edges ``(vobjs[ia[i]], vobjs[ib[i]])`` — the vectorized
        equivalent of :meth:`add_edge` per pair: endpoints that welded to one
        vertex are skipped (the ``ValueError`` case), duplicates return the
        existing edge. ``flags`` is an optional per-edge ``(soft, curve,
        layer)`` tuple list. Returns ``{packed pair: Edge}`` over ``vobjs``
        indices — pass it to :meth:`add_faces_welded` so face boundaries
        reuse these edges without rescanning ``self.edges``."""
        self._chunk_dirty = True
        self._mut_serial += 1
        u = len(vobjs)
        emap: dict = {}
        ia = list(ia.tolist() if hasattr(ia, "tolist") else ia)
        ib = list(ib.tolist() if hasattr(ib, "tolist") else ib)
        for i in range(len(ia)):
            a = ia[i]
            b = ib[i]
            v0 = vobjs[a]
            v1 = vobjs[b]
            if v0 is v1:
                continue                       # degenerate: endpoints welded
            key = a * u + b if a <= b else b * u + a
            e = emap.get(key)
            if e is None:
                e = Edge(v0, v1)
                v0.edges.add(e)
                v1.edges.add(e)
                self.edges.append(e)
                emap[key] = e
            if flags is not None:
                soft, curve, layer = flags[i][:3]
                if soft:
                    e.soft = True
                if len(flags[i]) > 3 and flags[i][3]:
                    e.hidden = True
                if len(flags[i]) > 4 and flags[i][4]:
                    import copy
                    e.material = copy.deepcopy(flags[i][4])
                if curve is not None:
                    e.curve = curve
                if layer is not None:
                    e.layer = layer
        return emap

    def add_faces_welded(self, vobjs, inverse, ring_sizes, face_ring_counts,
                         attrs=None, edge_map=None, *, with_incidence=False,
                         preserve_empty_rings=False):
        """Create faces from pre-welded corners — the vectorized equivalent
        of :meth:`add_face` per face, minus the nested-hole filter (callers
        run :func:`core.topology._maximal_holes` while flattening, where the
        loops still exist as positions).

        ``inverse`` indexes every ring corner into ``vobjs``, rings
        concatenated in face order (outer first, then that face's holes);
        ``ring_sizes`` is each ring's corner count and ``face_ring_counts``
        how many rings each face owns. ``attrs`` (optional) is one dict or
        ``None`` per face, applied via ``face.attrs.update``. ``edge_map``
        is the pair→edge dict from :meth:`add_edges_welded` (or ``None`` to
        derive it from ``self.edges``). Returns the new faces in order.

        With ``with_incidence``, also return the offsets and local face
        indices for this batch's edges in first-use order. On a fresh
        mesh this is exactly mesh edge order, including collapsed edges.
        Explicit imported polygons can preserve empty rings as in add_face.
        The legacy JSON array format has its own closing-index convention."""
        import numpy as np
        from core._native import require
        self._chunk_dirty = True
        self._mut_serial += 1
        u = len(vobjs)
        inverse = np.require(inverse, dtype=np.int64, requirements=("C", "A"))
        ring_sizes = np.require(ring_sizes, dtype=np.int64, requirements=("C", "A"))
        face_ring_counts = np.require(face_ring_counts, dtype=np.int64,
                                      requirements=("C", "A"))
        if not len(face_ring_counts):
            if with_incidence:
                return [], np.zeros(1, dtype=np.int64), np.empty(0, dtype=np.int64)
            return []
        owners = None
        sizes, counts = ring_sizes, face_ring_counts
        if preserve_empty_rings and not ring_sizes.all():
            # Empty rings remain on the Face, but contribute no edges.
            # A face with no populated rings also has no radial incidence.
            populated = ring_sizes != 0
            starts = np.cumsum(face_ring_counts) - face_ring_counts
            # The Rust boundary consumes i64 counts. NumPy 1.x on Windows
            # otherwise reduces this boolean mask to 32-bit integers.
            per_face = np.add.reduceat(populated, starts, dtype=np.int64)
            owners = np.flatnonzero(per_face)
            sizes, counts = ring_sizes[populated], per_face[owners]
        elif len(ring_sizes) and ring_sizes[-1] == 0:
            # In the legacy JSON bulk reader a trailing empty ring refers
            # one past the last corner, or to -1 for an entirely empty batch.
            n = len(inverse)
            raise IndexError(f"index {n or -1} is out of bounds for axis 0 with size {n}")
        pairs, offsets, incidents = require().welded_boundaries(u, inverse, sizes, counts)
        if owners is not None:
            incidents = owners[incidents]
        # The plan already contains each edge once. Only an explicit
        # caller-owned map needs to receive newly created entries.
        publish_edges = edge_map is not None
        if edge_map is None:
            edge_map = {}
            if self.edges:
                # Only old vertices touched by this batch can own a shared
                # boundary. Visit each old edge from its first endpoint.
                vid_of = {v: i for i, v in enumerate(vobjs) if v.edges}
                order = None
                for v, i0 in vid_of.items():
                    for e in v.edges:
                        if e.v0 is not v:
                            continue
                        i1 = vid_of.get(e.v1)
                        if i1 is None:
                            continue
                        key = i0 * u + i1 if i0 <= i1 else i1 * u + i0
                        if key in edge_map:
                            # Multiple explicit input blocks can duplicate
                            # an edge. Preserve the first in mesh order.
                            if order is None:
                                order = {old: i for i, old in enumerate(self.edges)}
                            if order[e] > order[edge_map[key]]:
                                continue
                        edge_map[key] = e
        a, b = pairs.T
        if edge_map or publish_edges:
            keys = (np.minimum(a, b) * u + np.maximum(a, b)).tolist()
        else:
            keys = repeat(None)
        # Unpack one part of a large plan at a time. Keep the NumPy
        # incidence arrays for the importer that needs them for smoothing.
        edges = self._publish_edges(vobjs, zip(keys, a.tolist(), b.tolist()),
                                    edge_map, publish_edges)
        corners = [vobjs[i] for i in inverse.tolist()]
        boundaries = [0] + np.cumsum(ring_sizes).tolist()
        faces_out = self._publish_faces(corners, boundaries, face_ring_counts.tolist(), attrs)
        self._attach_faces(edges, faces_out, offsets[1:].tolist(), incidents.tolist())
        if with_incidence:
            return faces_out, offsets, incidents
        return faces_out

    def _publish_edges(self, vobjs, records, edge_map=None, publish_edges=False):
        """Materialize the first oriented use of each planned edge."""
        eobjs: list = []
        for key, i, j in records:
            e = edge_map.get(key) if edge_map else None
            if e is None:
                v0, v1 = vobjs[i], vobjs[j]     # first occurrence's orientation
                e = Edge(v0, v1)
                v0.edges.add(e)
                v1.edges.add(e)
                self.edges.append(e)
                if publish_edges:
                    edge_map[key] = e
            eobjs.append(e)
        return eobjs

    def _publish_faces(self, corner_list, boundaries, counts, attrs):
        # Face objects, loops sliced from the welded corner list (plain list
        # slicing — np.split into hundreds of thousands of views is slow).
        faces_out = []
        ri = 0
        for nr in counts:
            loop = corner_list[boundaries[ri]:boundaries[ri + 1]]
            holes = None
            if nr > 1:
                holes = [corner_list[boundaries[i]:boundaries[i + 1]]
                         for i in range(ri + 1, ri + nr)]
            ri += nr
            face = Face(loop, holes)
            if attrs is not None:
                a = attrs[len(faces_out)]
                if a:
                    face.attrs.update(a)
            self.faces.append(face)
            faces_out.append(face)
        return faces_out

    @staticmethod
    def _attach_faces(eobjs, faces_out, ends, incidents):
        # Radial incidence: every boundary segment registers its face on its
        # edge, in global segment order (= add_face's per-face order),
        # multiplicity preserved.
        sorted_faces = [faces_out[i] for i in incidents]
        b0 = 0
        for edge, b1 in zip(eobjs, ends):
            edge.faces.extend(sorted_faces[b0:b1])
            b0 = b1

    def add_ordered_faces(self, pos, ring_sizes, face_ring_counts, attrs, *,
                          with_index=False, with_incidence=False):
        """Append valid import regions as if added one at a time.

        The caller has already filtered nested holes. Return False without
        edits for coordinates outside the batch planner's integer grid so
        the importer can handle unbounded keys and malformed source rows.
        A fresh part can retain either the native edge index for applying
        display flags or the incidence rows for smoothing. Neither survives
        an edit.
        """
        if with_index and with_incidence:
            raise ValueError("Only one ordered plan can be requested")
        if not len(face_ring_counts):
            return True
        if not self.vertices and not self._registry and not self.edges:
            plan = _native.require().ordered_region_plan(
                pos, ring_sizes, face_ring_counts, _KEY_SCALE, (10.0 ** -_KEY_DECIMALS) ** 2,
                with_index=with_index)
            if plan is None:
                return False
            positions, keys, ids, (a, b, ends, incidents), index = plan
            vertices = [Vertex(p) for p in positions]
            self.vertices.extend(vertices)
            self._registry.update(zip(keys, vertices))
            self._chunk_dirty = True
            self._mut_serial += len(pos) + len(face_ring_counts)
            edges = self._publish_edges(vertices, zip(repeat(None), a, b))
            boundaries = list(accumulate(ring_sizes, initial=0))
            faces = self._publish_faces([vertices[i] for i in ids], boundaries,
                                        face_ring_counts, attrs)
            self._attach_faces(edges, faces, ends, incidents)
            if with_incidence:
                return positions, ids, ring_sizes, [0, *ends], incidents
            return index if with_index else True
        if with_index or with_incidence:
            raise ValueError("Only a new import part can retain an ordered plan")
        import numpy as np
        pos = np.asarray(pos, dtype=np.float32)
        limit = 2**63 / _KEY_SCALE
        if not (float(pos.max()) < limit and float(pos.min()) > -limit):
            return False
        vertices, ids = self.bulk_weld(pos, source_order=True)
        self.add_faces_welded(vertices, ids, ring_sizes, face_ring_counts, attrs)
        self._mut_serial += len(pos) + len(face_ring_counts) - 1
        return True

    def add_regions(self, iter_regions, *, retain_plain=False, with_index=False,
                    strict=False):
        """Append one ordered batch of (outer, holes, attrs, original loops).

        The caller supplies an iterator factory so transforming a component
        only needs one temporary region at a time. Irregular input may need
        a second pass to preserve partial point registration.
        Filter nested holes before the builder registers their edges. An
        unpainted batch without holes can retain its plan for smoothing.
        For a small transformed component the caller needs the boundary
        index instead, to attach the original edge flags in input order.
        When exporting live geometry, propagate invalid positions rather
        than using the importer's recovery from individual source loops.
        """
        points, sizes, counts, materials = [], [], [], []
        for outer, holes, attrs, _ in iter_regions():
            if not outer or (holes and any(len(hole) < 3 for hole in holes)):
                return self._add_irregular_regions(iter_regions(), strict=strict)
            points.extend(outer)
            sizes.append(len(outer))
            if len(holes) > 1:
                from core.topology import _maximal_holes
                holes = _maximal_holes(holes)
            for ring in holes:
                points.extend(ring)
                sizes.append(len(ring))
            counts.append(1 + len(holes))
            materials.append(attrs)
        if not counts:
            return None
        retain = retain_plain and len(sizes) == len(counts) and not any(materials)
        plan = self.add_ordered_faces([p.toTuple() for p in points], sizes, counts, materials,
                                      with_incidence=retain, with_index=with_index)
        if not plan:
            self._add_irregular_regions(iter_regions(), strict=strict)
        elif retain or with_index:
            return plan

    def _add_irregular_regions(self, regions, *, strict=False):
        """Resolve invalid points and unbounded integer keys in record order.
        Valid rings still go through the same native boundary planner."""
        from core.topology import _maximal_holes

        vertices = {}
        corners, sizes, counts, materials = [], [], [], []
        attempts = 0

        def collect(outer, holes, attrs):
            nonlocal attempts
            attempts += 1
            # Resolve the outer ring first. Even a rejected region may have
            # registered some of its points before the original loops are tried.
            points = [self.vertex(p) for p in outer]
            if len(holes) > 1:
                holes = _maximal_holes(holes)
            for hole in holes:
                points.extend(self.vertex(p) for p in hole)
            corners.extend(vertices.setdefault(v, len(vertices)) for v in points)
            sizes.append(len(outer))
            sizes.extend(map(len, holes))
            counts.append(1 + len(holes))
            materials.append(attrs)

        for outer, holes, attrs, originals in regions:
            try:
                collect(outer, holes, attrs)
            except (IndexError, ValueError, OverflowError):  # malformed source region
                if strict:
                    raise
                for pts in originals:
                    try:
                        collect(pts, (), attrs)
                    except (IndexError, ValueError, OverflowError):
                        continue

        if counts:
            self.add_faces_welded(list(vertices), corners, sizes, counts, materials,
                                  preserve_empty_rings=True)
        # add_face marks a change per attempted face and per linked segment.
        self._chunk_dirty = True
        self._mut_serial += attempts + len(corners) - bool(counts)

    def add_faces_bulk(self, pos, ring_sizes, face_ring_counts, attrs=None):
        """Convenience: :meth:`bulk_weld` + :meth:`add_faces_welded`."""
        vobjs, inverse = self.bulk_weld(pos)
        return self.add_faces_welded(vobjs, inverse, ring_sizes,
                                     face_ring_counts, attrs)

    # ---- Faces --------------------------------------------------------------
    def add_face(
        self,
        loop_positions: Iterable[QVector3D],
        hole_loops: Optional[Iterable[Iterable[QVector3D]]] = None,
    ) -> Face:
        """Add a face from position loops. Vertices weld, the boundary edges are
        created if missing (and the face is registered on each as an incident
        face — radial, so an edge can carry several).

        Nested holes are dropped here, at the single choke point every face
        creation path goes through (draw, push rebuild, heal, ``.igz`` load): a
        hole inside another hole of the same face is geometric nonsense — its
        region is already void — yet it corrupts earcut (phantom wedge
        triangles across the opening) and registers the face on rim edges it
        does not geometrically touch, which lets ``is_closed`` report a broken
        solid as watertight (defeating the BIM push guard)."""
        self._chunk_dirty = True
        self._mut_serial += 1
        loop = [self.vertex(p) for p in loop_positions]
        raw_holes = [list(h) for h in (hole_loops or [])]
        if len(raw_holes) > 1:
            from core.topology import _maximal_holes

            raw_holes = _maximal_holes(raw_holes)
        holes = [[self.vertex(p) for p in h] for h in raw_holes]
        face = Face(loop, holes)  # Face stores them as hole_loops (vertices)
        for lp in (loop, *holes):
            n = len(lp)
            for i in range(n):
                edge = self._link_edge(lp[i], lp[(i + 1) % n])
                edge.faces.append(face)
        self.faces.append(face)
        return face

    def surface_of(self, face: "Face") -> list:
        """The faces forming the same **curved surface** as ``face`` — the
        connected component reached by crossing **soft** edges (a circle/arc
        sweep's hidden seams). Faces joined by softened edges form one
        surface, so clicking/painting one acts on the whole curved
        side. Returns just ``[face]`` for ordinary (hard-edged) geometry."""
        seen = {face}
        stack = [face]
        while stack:
            f = stack.pop()
            for lp in (f.loop, *f.hole_loops):
                n = len(lp)
                for i in range(n):
                    e = self.find_edge(lp[i], lp[(i + 1) % n])
                    if e is None or not e.soft:
                        continue
                    for g in e.faces:
                        if g is not f and g not in seen:
                            seen.add(g)
                            stack.append(g)
        return list(seen)

    def _detach_face(self, face: Face) -> None:
        self._chunk_dirty = True
        self._mut_serial += 1
        for lp in (face.loop, *face.hole_loops):
            n = len(lp)
            for i in range(n):
                edge = self.find_edge(lp[i], lp[(i + 1) % n])
                if edge is not None and face in edge.faces:
                    edge.faces.remove(face)

    def remove_face(self, face: Face) -> None:
        """Drop a face and detach it from its boundary edges' radial lists. The
        edges themselves stay (they may border other faces or stand alone)."""
        self._detach_face(face)
        if face in self.faces:
            self.faces.remove(face)

    def remove_face_rows(self, rows: list[int]) -> list[Face]:
        """Apply the distinct rows returned by formo_core.EraseFaceQuery.

        Detach in request order, including hole and slit edges. Keep both
        the original face list and the order of its surviving objects.
        """
        if not rows:
            return []
        removed = [self.faces[i] for i in rows]
        for face in removed:
            self._detach_face(face)
        if len(rows) == 1:
            del self.faces[rows[0]]
        else:
            drop = set(rows)
            self.faces[:] = [face for i, face in enumerate(self.faces) if i not in drop]
        return removed

    # ---- Re-link (undo support) --------------------------------------------
    def relink_edge(self, edge: Edge) -> None:
        """Re-attach a previously removed edge object (undo), preserving its
        identity so other commands' references stay valid."""
        if edge in self.edges:
            return
        edge.v0.edges.add(edge)
        edge.v1.edges.add(edge)
        self.edges.append(edge)
        self._registry.setdefault(_key(edge.v0.position), edge.v0)
        self._registry.setdefault(_key(edge.v1.position), edge.v1)

    def relink_face(self, face: Face) -> None:
        """Re-attach a previously removed face object (undo), recreating any
        missing boundary edges and re-registering incidence."""
        if face in self.faces:
            return
        for lp in (face.loop, *face.hole_loops):
            n = len(lp)
            for i in range(n):
                edge = self._link_edge(lp[i], lp[(i + 1) % n])
                if face not in edge.faces:
                    edge.faces.append(face)
        self.faces.append(face)

    # ---- Holes --------------------------------------------------------------
    def add_hole(self, face: Face, loop_positions: Iterable[QVector3D]) -> list[Vertex]:
        """Punch a hole into ``face`` (a window/door drawn inside it). Welds the
        loop's vertices, ensures its boundary edges, and registers the face on
        them. Returns the vertex loop so undo can remove exactly this hole."""
        loop = [self.vertex(p) for p in loop_positions]
        face.hole_loops.append(loop)
        n = len(loop)
        for i in range(n):
            edge = self._link_edge(loop[i], loop[(i + 1) % n])
            if face not in edge.faces:
                edge.faces.append(face)
        return loop

    def remove_hole(self, face: Face, loop: list[Vertex]) -> None:
        if loop in face.hole_loops:
            face.hole_loops.remove(loop)
        n = len(loop)
        for i in range(n):
            edge = self.find_edge(loop[i], loop[(i + 1) % n])
            if edge is not None and face in edge.faces:
                edge.faces.remove(face)

    # ---- State snapshot (identity-preserving) -------------------------------
    def capture_state(self) -> dict:
        """Snapshot the mesh keeping *object identity*: the same vertex/edge/face
        objects, plus a copy of every mutable field. :meth:`restore_state` brings
        the exact objects back, so delta commands holding references stay valid.

        Used by the stitch pass, whose splits/merges/collapses interact too much
        for a clean per-op inverse — restoring the whole touched mesh is robust."""
        return self._capture_state(transient=False)

    @staticmethod
    def rollback_snapshot(state):
        """Materialize ordinary editable snapshots only on demand."""
        if Mesh._has_packed_positions(state):
            state["vpos"] = state["vpos"].mapping(state["vertices"], QVector3D)
            state["face_state"] = [(loop, holes or [], attrs, interior)
                                   for loop, holes, attrs, interior in state["face_state"]]
        return state

    @staticmethod
    def _has_packed_positions(state):
        if type(state) is not dict or type(state.get("vpos")) is dict:
            return False
        return type(state.get("vpos")) is _native.native.PositionSnapshot

    def _capture_state(self, *, transient: bool) -> dict:
        return {
            "vertices": self.vertices.copy(),
            "edges": self.edges.copy(),
            "faces": self.faces.copy(),
            "registry": self._registry.copy(),
            "vpos": (
                _native.native.PositionSnapshot(self.vertices, QVector3D) if transient else
                {v: QVector3D(v.position) for v in self.vertices}),
            "vedges": {v: v.edges.copy() for v in self.vertices},
            # Paint recipes are replaced as a whole, as for face attributes.
            # The scripting console additionally snapshots nested edits.
            "edge_state": [(e.faces.copy(), e.soft, e.hidden, e.layer, e.curve, e.material)
                           for e in self.edges],
            # Winding and the interior flag can change during the edit.
            "face_state": [(f.loop.copy(), [h.copy() for h in f.hole_loops]
                            if f.hole_loops else (None if transient else []),
                            f.attrs.copy(), f.interior) for f in self.faces],
        }

    def capture_transform(self, before: dict, *, painted: bool, moving=None,
                          winding=False) -> dict:
        """Capture the second state of a transform without a fold or weld.

        Both snapshots share unchanged connectivity and edge flags:
        restore_state always copies them back to the mesh. Mirrored
        faces can reverse both outer and inner loops without a fold.
        """
        face_state = before["face_state"]
        if winding:
            # Read actual loop order. A command may reference one face
            # twice, or only a subset of the faces touching moved points.
            face_state = [(face.loop.copy(), [h.copy() for h in face.hole_loops]
                           if face.hole_loops else [], state[2], state[3])
                          for face, state in zip(self.faces, face_state, strict=True)]
        if painted:
            face_state = face_state.copy()
            for i, face in enumerate(self.faces):
                if "texture" in face.attrs:
                    loop, holes, _, interior = face_state[i]
                    face_state[i] = loop, holes, face.attrs.copy(), interior
        if moving is None or len(moving) == len(self.vertices):
            positions = {v: QVector3D(v.position) for v in self.vertices}
        else:
            # The two snapshots own the unchanged vectors, which are
            # never published to the live mesh without a copy.
            positions = before["vpos"].copy()
            for v in moving:
                positions[v] = QVector3D(v.position)
        return {**before, "registry": self._registry.copy(),
                "vpos": positions, "face_state": face_state}

    def _replace_geometry(self, vertices, edges, faces, registry):
        """Keep the mesh and list objects held by the scene and history."""
        self._chunk_dirty = True
        # The faces' attrs come back too, and a repaint moves no vertex: a
        # bake that took this for a move kept the old material on screen.
        self._attrs_dirty = True
        self._mut_serial += 1
        self.vertices[:] = vertices
        self.edges[:] = edges
        self.faces[:] = faces
        self._registry.clear()
        self._registry.update(registry)
        self._displaced.clear()

    def adopt_geometry(self, built: Mesh) -> None:
        """Publish a freshly built temporary mesh with no other owners.

        Its vertices, edges and faces already own their final fields. Only a
        history snapshot needs the per-object field restoration below.
        """
        if built is self:
            raise ValueError("Cannot adopt the current mesh")
        self._replace_geometry(built.vertices, built.edges, built.faces, built._registry)

    def restore_state(self, snap: dict) -> None:
        """Restore a :meth:`capture_state` snapshot. Objects created since are
        dropped; captured ones are re-listed with their fields reset."""
        self._replace_geometry(snap["vertices"], snap["edges"], snap["faces"], snap["registry"])
        # Internal history can replay packed positions in mesh order. Any
        # caller requesting the public dictionary has already expanded them.
        packed = Mesh._has_packed_positions(snap)
        if packed:
            snap["vpos"].restore(self.vertices, QVector3D)
        else:
            for v, p in snap["vpos"].items():
                v.position = QVector3D(p)
        for v, es in snap["vedges"].items():
            v.edges = es.copy()
        for e, (fs, soft, hidden, layer, curve, material) in zip(self.edges, snap["edge_state"]):
            e.faces = fs.copy()
            e.soft = soft
            e.hidden = hidden
            e.layer = layer
            e.curve = curve
            e.material = material
        for f, (loop, holes, attrs, interior) in zip(self.faces, snap["face_state"]):
            f.loop = loop.copy()
            f.hole_loops = [h.copy() for h in holes] if holes else []
            f.attrs = attrs.copy()
            f.interior = interior

    def note_rewound(self) -> None:
        """Say that faces may have changed winding (#197): no count,
        coordinate or paint shows it, so the drawing's chunk has to be told.
        Marked dirty too, or a move in the same breath would carry the old
        triangles along on the translation fast path."""
        self._winding_rev = getattr(self, "_winding_rev", 0) + 1
        self._chunk_dirty = True
        self._attrs_dirty = True

    # ---- Reset --------------------------------------------------------------
    def clear(self) -> None:
        self._chunk_dirty = True
        self._mut_serial += 1
        self._registry.clear()
        self._displaced.clear()
        self.vertices.clear()
        self.edges.clear()
        self.faces.clear()

    # ---- Incidence queries --------------------------------------------------
    def edges_at(self, v: Vertex) -> set[Edge]:
        return set(v.edges)

    def faces_at(self, v: Vertex) -> set[Face]:
        return v.faces()

    # ---- Mutation -----------------------------------------------------------
    def move_vertices(self, vertices, *, delta=None, matrix=None, offsets=None) -> None:
        """Move an ordered selection of distinct vertices or a whole mesh.

        Plan keys before changing the registry. Publish each position and
        rekey it together, in order: a later holder may release a cell to a
        waiting vertex. Matrix mapping retains QMatrix4x4's exact arithmetic.
        """
        if not vertices:
            return
        plan = _native.require().motion_plan
        shift = delta.toTuple() if delta is not None else None
        self._chunk_dirty = True
        # Do not keep a second copy of the full mesh plus two lists of
        # registry keys alive during an edit. A move never inserts vertices.
        batch = 192
        for start in range(0, len(vertices), batch):
            part = vertices[start:start + batch]
            mapped = ([matrix.map(v.position).toTuple() for v in part]
                      if matrix is not None else None)
            steps = ([offsets[v].toTuple() for v in part] if offsets is not None else None)
            rows = plan([v.position.toTuple() for v in part], _KEY_SCALE,
                        delta=shift, mapped=mapped, offsets=steps)
            for v, (old, x, y, z, new) in zip(part, rows, strict=True):
                self._mut_serial += 1
                if old is None:
                    old = _key(v.position)
                v.position = QVector3D(x, y, z)
                if new is None:
                    new = _key(v.position)
                else:
                    # The native tuple is GC-tracked. Build the permanent
                    # integer key as in _key so published keys do not keep
                    # adding to the collector's pending object count.
                    i, j, k = new
                    new = (i, j, k)
                self._file_moved(v, old, new)

    def move_vertex(self, v: Vertex, delta: QVector3D) -> None:
        """Translate a vertex. Every edge and face referencing it follows for
        free (they hold the same object) — the headline win over the legacy
        position-matching move.

        The registry is re-keyed so later welds find it at the new spot. Merging
        when it lands exactly on another vertex is deliberately *not* done here;
        that topological merge is a separate operation (migration phase M2).
        """
        self._chunk_dirty = True
        self._mut_serial += 1
        old = _key(v.position)
        v.position = v.position + delta
        self._file_moved(v, old, _key(v.position))

    def _file_moved(self, v, old, new):
        if old == new:
            return
        reg = self._registry
        if not self._displaced and reg.get(old) is v and new not in reg:
            del reg[old]               # the common case, kept inline
            reg[new] = v
            return
        self._rekey(v, old, new)

    def place_vertex(self, v: Vertex, position: QVector3D) -> None:
        """Put a vertex AT ``position`` -- :meth:`move_vertex` with an
        absolute target. ``p + (q - p)`` is not ``q`` in single precision,
        so a preview that restores saved positions through deltas left
        nanometres of drift behind (issue #163); this assigns them."""
        self._chunk_dirty = True
        self._mut_serial += 1
        old = _key(v.position)
        v.position = QVector3D(position)
        self._file_moved(v, old, _key(v.position))

    def _rekey(self, v: Vertex, old: tuple, new: tuple) -> None:
        """File a moved vertex under its new key.

        A selection moved along itself -- two chained lines shifted one
        length down their own axis -- moves each vertex onto the spot the
        next one still holds. The newcomer cannot take that key yet, so it
        waits in ``_displaced``; when the holder moves on, the first waiter
        still standing there takes the key. Without the queue the moved
        vertex was never filed again: Delete missed its edges and a new line
        to it welded a duplicate."""
        if self._registry.get(old) is v:
            del self._registry[old]
            for w in self._displaced.pop(old, ()):
                if w is not v and w.edges:
                    claimed = _key(w.position)
                    if claimed == old:
                        # Use this vertex's permanent key, not the temporary
                        # one returned by the batch for the outgoing holder.
                        self._registry[claimed] = w
                        break
        else:
            waiting = self._displaced.get(old)
            if waiting is not None:
                waiting[:] = [w for w in waiting if w is not v]
                if not waiting:
                    del self._displaced[old]
        holder = self._registry.get(new)
        if holder is None:
            self._registry[new] = v
        elif holder is not v:
            self._displaced.setdefault(new, []).append(v)

    def split_edge(self, edge: Edge, position: QVector3D) -> tuple[Edge, Edge]:
        """Split ``edge`` at ``position``, inserting a shared vertex, and return
        the two sub-edges.

        Every incident face gains the new vertex in its loop, between the edge's
        endpoints — for *any* number of faces (non-manifold). This is the
        operation that, in the legacy model, needed position-matching plus a
        special ``split_edge_in_faces`` pass plus the holes patch; here it falls
        straight out of shared connectivity. The new vertex lands collinearly,
        so faces stay flat until it is later moved (a gable ridge, a T-junction).

        A face may walk the edge more than once: a slit (a line from its
        outline to a hole, walked up and back) or a jamb two of its holes
        share. The vertex goes into every use, and each half lists the face
        once per use, as :meth:`add_face` lists it — the first use alone
        left the others a segment with no edge.
        """
        v0, v1 = edge.v0, edge.v1
        mid = self.vertex(position)
        if mid is v0 or mid is v1:
            # position coincides with an endpoint → nothing to split
            return edge, edge
        incident = list({id(f): f for f in edge.faces}.values())
        self.remove_edge(edge)
        e0 = self._link_edge(v0, mid)
        e1 = self._link_edge(mid, v1)
        if edge.material:
            import copy
            for sub in (e0, e1):
                if sub.material is None:
                    sub.material = copy.deepcopy(edge.material)
        for face in incident:
            self._insert_at_every_use(face, v0, v1, mid)
            for sub in (e0, e1):
                missing = (self._uses(face, sub.v0, sub.v1)
                           - sum(1 for f in sub.faces if f is face))
                sub.faces.extend([face] * max(0, missing))
        return e0, e1

    @staticmethod
    def _insert_at_every_use(
        face: Face, v0: Vertex, v1: Vertex, mid: Vertex
    ) -> None:
        """Insert ``mid`` into every ``v0``/``v1`` segment of the face: in the
        outer loop and every hole, as many times as a loop walks it."""
        for loop in (face.loop, *face.hole_loops):
            i = 0
            while i < len(loop):
                j = (i + 1) % len(loop)
                if (loop[i] is v0 and loop[j] is v1) or (
                    loop[i] is v1 and loop[j] is v0
                ):
                    loop.insert(i + 1, mid)  # i+1 == len wraps to an append
                    i += 2
                else:
                    i += 1

    @staticmethod
    def _uses(face: Face, a: Vertex, b: Vertex) -> int:
        """How many segments of the face's loops run between ``a`` and ``b``."""
        n = 0
        for loop in (face.loop, *face.hole_loops):
            m = len(loop)
            for i in range(m):
                p, q = loop[i], loop[(i + 1) % m]
                if (p is a and q is b) or (p is b and q is a):
                    n += 1
        return n

    @staticmethod
    def _insert_into_face_loops(
        face: Face, v0: Vertex, v1: Vertex, mid: Vertex
    ) -> None:
        """Insert ``mid`` between the consecutive ``v0``/``v1`` pair in the
        face's outer loop or one of its holes (whichever carries that edge)."""
        for loop in (face.loop, *face.hole_loops):
            n = len(loop)
            for i in range(n):
                j = (i + 1) % n
                if (loop[i] is v0 and loop[j] is v1) or (
                    loop[i] is v1 and loop[j] is v0
                ):
                    loop.insert(i + 1, mid)  # i+1 == n wraps to an append
                    return

    # ---- Stitch primitives (watertight cleanup, all reversible) -------------
    def weld_coincident(self) -> bool:
        """Merge vertices occupying the same position — the debris a translation
        leaves when geometry lands exactly on existing geometry (a cap pushed
        flush onto the ring it came from). Edges and face loops are re-pointed
        onto the kept vertex; zero-length edges vanish, duplicate edges merge
        their incidence, and faces degenerated below three distinct vertices
        are dropped. Returns whether anything merged. No undo bookkeeping —
        callers run under a snapshot, like the rest of the stitch."""
        self._chunk_dirty = True
        self._mut_serial += 1
        groups: dict = {}
        for v in self.vertices:
            groups.setdefault(_key(v.position), []).append(v)
        changed = False
        for vs in groups.values():
            if len(vs) < 2:
                continue
            keep = vs[0]
            for dup in vs[1:]:
                self._weld_into(keep, dup)
            changed = True
        # Cross-cell pass: two coincident points can straddle a rounding
        # boundary into *different* cells (a slanted corner computed via two
        # float paths, 2e-6 apart across a 0.5e-4 edge). Probe neighbouring
        # cells and weld into the lexicographically smaller key — a
        # deterministic survivor.
        return self._weld_across_cells() or changed

    def _weld_across_cells(self) -> bool:
        """The cross-cell pass of :meth:`weld_coincident`: always the first
        vertex of ``self.vertices`` (registered in its own cell) with a
        close one in a neighbouring cell, welded into the smaller key —
        as the scan that started over after each weld did, without the
        scan.

        That scan probed 26 cells around every vertex, twice per push
        (~70 ms each in a 9 674-face group of the Plaza, 19-11). The cells
        that hold a vertex stay the cells that hold one (a weld only
        repoints the duplicate's cell to the vertex kept), so a vertex with
        no neighbour cell held at the start never welds; the ones that do
        are found with NumPy. A weld changes what a vertex finds only for
        the kept vertex and those registered around the duplicate's cell:
        they are looked at again, the others keep their answer."""
        import heapq
        step = 10.0 ** -_KEY_DECIMALS
        tol2 = step * step
        reg = self._registry
        verts = list(self.vertices)
        if not verts:
            return False
        keys = [_key(v.position) for v in verts]
        at = {id(v): i for i, v in enumerate(verts)}
        offsets = [(dx, dy, dz) for dx in (-1, 0, 1) for dy in (-1, 0, 1)
                   for dz in (-1, 0, 1) if (dx, dy, dz) != (0, 0, 0)]

        def pair(i):
            v, k = verts[i], keys[i]
            if reg.get(k) is not v:
                return None
            for dx, dy, dz in offsets:
                nk = (k[0] + dx, k[1] + dy, k[2] + dz)
                w = reg.get(nk)
                if (w is None or w is v
                        or (w.position - v.position).lengthSquared() >= tol2):
                    continue
                return (v, w) if k < nk else (w, v)
            return None

        heap = _cells_beside_held(keys, reg, offsets)
        changed = False
        while heap:
            i = heapq.heappop(heap)
            got = pair(i)
            if got is None:
                continue
            kp, dp = got
            dk = _key(dp.position)
            self._weld_into(kp, dp)
            changed = True
            again = {at.get(id(kp))}
            for dx in (-1, 0, 1):
                for dy in (-1, 0, 1):
                    for dz in (-1, 0, 1):
                        u = reg.get((dk[0] + dx, dk[1] + dy, dk[2] + dz))
                        if u is not None:
                            again.add(at.get(id(u)))
            for j in again:
                if j is not None:
                    heapq.heappush(heap, j)
        return changed

    def dedupe_faces(self) -> int:
        """Drop faces occupying the same *outer* edge cycle as another — a box
        pushed flat (top welded onto bottom), or a room raised whose shared
        wall the neighbour's push already built. Two faces over one region are
        always junk in a surface model; only one is kept. When the pair
        differs in holes (a plain cap collapsed onto a subdivided base), the
        one with more holes survives — it carries the user's subdivision, and
        its holes are filled by their own faces. Returns how many were
        removed."""
        self._chunk_dirty = True
        self._mut_serial += 1
        seen: dict = {}
        removed = 0
        # Two faces on one cycle have the same corners, so the same lowest
        # and highest corner id: a face alone with its pair can match no
        # other, and its cycle is never built — every face's was, twice a
        # push in a 9 674-face group of the Plaza (19-11).
        faces = list(self.faces)
        ends = [(min(map(id, f.loop)), max(map(id, f.loop))) if f.loop
                else None for f in faces]
        shared: dict = {}
        for k in ends:
            shared[k] = k in shared
        for f, k in zip(faces, ends):
            if not shared[k]:
                continue
            sig = frozenset(
                frozenset((id(f.loop[i]), id(f.loop[(i + 1) % len(f.loop)])))
                for i in range(len(f.loop))
            )
            other = seen.get(sig)
            if other is None:
                seen[sig] = f
                continue
            drop, keep = ((other, f) if len(f.hole_loops) > len(other.hole_loops)
                          else (f, other))
            if drop.attrs and not keep.attrs:
                keep.attrs = dict(drop.attrs)
            self.remove_face(drop)
            seen[sig] = keep
            removed += 1
        return removed

    def _weld_into(self, keep: Vertex, dup: Vertex) -> None:
        affected = {f for e in dup.edges for f in e.faces}
        for e in list(dup.edges):
            other = e.other(dup)
            incident = list(e.faces)
            self.remove_edge(e)
            if other is keep:
                continue  # zero-length edge vanishes
            kept_edge = self._link_edge(keep, other)
            for f in incident:
                if f not in kept_edge.faces:
                    kept_edge.faces.append(f)
        for f in affected:
            for loop in (f.loop, *f.hole_loops):
                for i, lv in enumerate(loop):
                    if lv is dup:
                        loop[i] = keep
                i = 0
                while len(loop) > 1 and i < len(loop):
                    if loop[i] is loop[(i + 1) % len(loop)]:
                        loop.pop(i if i + 1 < len(loop) else i + 1 - len(loop))
                    else:
                        i += 1
            if len({id(x) for x in f.loop}) < 3:
                self.remove_face(f)  # collapsed to a sliver
        if dup in self.vertices:
            self.vertices.remove(dup)
        if self._registry.get(_key(dup.position)) is dup:
            self._registry[_key(dup.position)] = keep

    def interior_vertex_on(self, edge: Edge) -> Optional[Vertex]:
        """An existing vertex lying strictly on ``edge``'s interior (a
        T-junction: ``edge`` runs past a vertex that belongs to another face),
        or ``None``. Splitting there is what makes mismatched subdivisions share
        connectivity instead of leaving a naked seam."""
        a = edge.v0.position
        b = edge.v1.position
        ab = b - a
        length = ab.length()
        if length < _STITCH_TOL:
            return None
        for v in self.vertices:
            if v is edge.v0 or v is edge.v1:
                continue
            t = QVector3D.dotProduct(v.position - a, ab) / (length * length)
            if t <= _STITCH_TOL / length or t >= 1.0 - _STITCH_TOL / length:
                continue
            if (v.position - (a + ab * t)).length() < _STITCH_TOL:
                return v
        return None

    def split_edge_at(self, edge: Edge, mid: Vertex, *,
                      _detached: set[Edge] | None = None) -> dict:
        """Split ``edge`` at the *existing* vertex ``mid`` on its interior.
        Returns a reversible record consumed by :meth:`revert_stitch`.

        A sub-edge may already exist — the T-junction's other face owns it — in
        which case :meth:`_link_edge` reuses it. The record tracks which sub-edges
        this split *created* so undo removes only those and merely detaches the
        face from the reused ones (never deleting a neighbour's edge).

        The junction sweep can collect detached edges and compact the ordered
        mesh edge list once. Incidence is updated immediately in either case."""
        v0, v1 = edge.v0, edge.v1
        incident = list(edge.faces)
        self.remove_edge(edge, _detached=_detached)
        e0_new = self.find_edge(v0, mid) is None
        e0 = self._link_edge(v0, mid)
        e1_new = self.find_edge(mid, v1) is None
        e1 = self._link_edge(mid, v1)
        # Sub-edges continue the split edge's curve/soft/layer identity.
        for sub, was_new in ((e0, e0_new), (e1, e1_new)):
            if was_new:
                stamp_edge_flags(sub, edge_flags(edge))
        for face in incident:
            self._insert_into_face_loops(face, v0, v1, mid)
            if face not in e0.faces:
                e0.faces.append(face)
            if face not in e1.faces:
                e1.faces.append(face)
        return {"kind": "split", "edge": edge, "e0": e0, "e1": e1,
                "e0_new": e0_new, "e1_new": e1_new, "mid": mid, "faces": incident}

    def collapsible_vertex(self, v: Vertex) -> bool:
        """Whether ``v`` is a redundant valence-2 collinear vertex: its two edges
        are collinear and border the same faces, so it is a spurious subdivision
        of a straight boundary (no edge or face needs it); a surface model keeps
        no such vertex. Removing it lets two coplanar faces share a single edge again."""
        if len(v.edges) != 2:
            return False
        e1, e2 = list(v.edges)
        if e1.material != e2.material:
            return False
        d1 = v.position - e1.other(v).position
        d2 = e2.other(v).position - v.position
        if d1.length() < _STITCH_TOL or d2.length() < _STITCH_TOL:
            return False
        if QVector3D.dotProduct(d1.normalized(), d2.normalized()) < 0.999:
            return False
        if set(e1.faces) != set(e2.faces):
            return False
        # A loop of three keeps its corners, however thin: a sliver hole in
        # an STL import lost one and became a hole of two, and the model
        # could no longer be saved (IndexError in _maximal_holes; Windows
        # round 0.6.2, already in 0.6.1).
        return not any(len(loop) <= 3 and v in loop
                       for face in e1.faces
                       for loop in (face.loop, *face.hole_loops))

    def collapse_vertex(self, v: Vertex) -> dict:
        """Remove the redundant valence-2 collinear vertex ``v`` (see
        :meth:`collapsible_vertex`), merging its two edges into one. Returns a
        reversible record."""
        e1, e2 = list(v.edges)
        n1, n2 = e1.other(v), e2.other(v)
        faces = list(set(e1.faces))
        self.remove_edge(e1)
        self.remove_edge(e2)
        new_edge_existed = self.find_edge(n1, n2) is not None
        new_edge = self._link_edge(n1, n2)
        if not new_edge_existed:
            stamp_edge_flags(new_edge, edge_flags(e1))
        for face in faces:
            for loop in (face.loop, *face.hole_loops):
                if v in loop:
                    loop.remove(v)
            if face not in new_edge.faces:
                new_edge.faces.append(face)
        if v in self.vertices:
            self.vertices.remove(v)
        if self._registry.get(_key(v.position)) is v:
            del self._registry[_key(v.position)]
        return {"kind": "collapse", "v": v, "e1": e1, "e2": e2, "n1": n1,
                "n2": n2, "new_edge": new_edge, "new_edge_new": not new_edge_existed,
                "faces": faces}

    def dissolve_edge_recorded(self, edge: Edge) -> Optional[dict]:
        """:meth:`dissolve_edge`, but returning a reversible record (the removed
        faces, the edge, and the merged face) instead of just the new face."""
        if len(edge.faces) != 2:
            return None
        face_a, face_b = edge.faces[0], edge.faces[1]
        if face_a is face_b:
            return None
        if QVector3D.dotProduct(face_a.normal(), face_b.normal()) < 0.999:
            return None
        merged = _splice_loops(face_a.loop, face_b.loop, edge.v0, edge.v1)
        if merged is None:
            return None
        loop_positions = [v.position for v in merged]
        hole_positions = [[v.position for v in h]
                          for h in (*face_a.hole_loops, *face_b.hole_loops)]
        self.remove_face(face_a)
        self.remove_face(face_b)
        self.remove_edge(edge)
        new_face = self.add_face(loop_positions, hole_positions or None)
        new_face.attrs = dict(_dominant_attrs((face_a, face_b)))
        return {"kind": "merge", "edge": edge, "face_a": face_a,
                "face_b": face_b, "merged": new_face}

    def dissolve_coplanar_pair(self, face_a: "Face", face_b: "Face") -> Optional[dict]:
        """Merge two coplanar faces into the boundary of their union, removing
        *every* edge they share — not just one. T-junction resolution can leave
        two coplanar faces sharing several edges (a footprint notch), which the
        single-edge splice can't fuse. Traces the union outline instead. Returns
        a reversible record, or ``None`` if they aren't a coplanar adjacent pair
        with a simple union outline."""
        if face_a is face_b:
            return None
        if QVector3D.dotProduct(face_a.normal(), face_b.normal()) < 0.999:
            return None
        a_loops = [face_a.loop, *face_a.hole_loops]
        b_loops = [face_b.loop, *face_b.hole_loops]
        counts: dict = {}
        for loops in (a_loops, b_loops):
            for loop in loops:
                n = len(loop)
                for i in range(n):
                    key = frozenset((id(loop[i]), id(loop[(i + 1) % n])))
                    counts[key] = counts.get(key, 0) + 1
        # Edges interior to the union appear in both faces; the outline is the
        # edges that appear exactly once.
        shared = [k for k, c in counts.items() if c >= 2]
        if not shared:
            return None  # not adjacent
        by_id = {id(v): v for loop in (a_loops + b_loops) for v in loop}
        outline: list[tuple[Vertex, Vertex]] = []
        for loops in (a_loops, b_loops):
            for loop in loops:
                n = len(loop)
                for i in range(n):
                    u, w = loop[i], loop[(i + 1) % n]
                    if counts[frozenset((id(u), id(w)))] == 1:
                        outline.append((u, w))
        loops_out = _trace_loops(outline)
        if loops_out is None:
            return None  # pinched / non-simple union → leave it
        # Largest-area loop is the outer boundary; the rest are holes.
        loops_out.sort(key=lambda lp: _loop_area(lp), reverse=True)
        outer = loops_out[0]
        holes = loops_out[1:]
        _orient_union_loops(outer, holes, face_a.normal())
        shared_edges = [self.find_edge(by_id[next(iter(k))],
                                       by_id[list(k)[-1]]) for k in shared]
        self.remove_face(face_a)
        self.remove_face(face_b)
        for e in shared_edges:
            if e is not None:
                self.remove_edge(e)
        merged = self.add_face([v.position for v in outer],
                               [[v.position for v in h] for h in holes] or None)
        merged.attrs = dict(_dominant_attrs((face_a, face_b)))
        return {"kind": "merge_pair", "face_a": face_a, "face_b": face_b,
                "edges": [e for e in shared_edges if e is not None], "merged": merged}

    def dissolve_coplanar_region(self, faces: Iterable["Face"],
                                 keep: Iterable[Edge] = ()) -> Optional["Face"]:
        """Merge a set of mutually-coplanar, edge-connected faces into one face
        spanning the boundary of their union, removing every interior edge
        except those in ``keep`` (they stay as free edges on the merged face).

        Pairwise merging is order-dependent — fusing two of three faces can leave
        a valence-3 junction the third can't bridge — so the stitch merges the
        whole coplanar component at once, which is deterministic. ``None`` if the
        faces aren't all coplanar, aren't connected, or the union isn't simple."""
        faces = list(faces)
        if len(faces) < 2:
            return None
        n0 = faces[0].normal()
        # Coplanar regardless of winding sign (a push/pull can flip a fragment's
        # winding): the union outline is traced from undirected edges, so an
        # opposite-wound coplanar face merges in cleanly.
        if any(abs(QVector3D.dotProduct(n0, f.normal())) < 0.999 for f in faces[1:]):
            return None
        counts: dict = {}
        for f in faces:
            for loop in (f.loop, *f.hole_loops):
                n = len(loop)
                for i in range(n):
                    key = frozenset((id(loop[i]), id(loop[(i + 1) % n])))
                    counts[key] = counts.get(key, 0) + 1
        if not any(c >= 2 for c in counts.values()):
            return None  # not edge-connected
        by_id = {id(v): v for f in faces
                 for loop in (f.loop, *f.hole_loops) for v in loop}
        outline = [
            (u, w)
            for f in faces
            for loop in (f.loop, *f.hole_loops)
            for u, w in zip(loop, loop[1:] + loop[:1])
            if counts[frozenset((id(u), id(w)))] == 1
        ]
        loops_out = _trace_loops(outline)
        if loops_out is None:
            return None
        if not loops_out:
            # The union has no boundary of its own: identical cycles stacked on
            # one another (raising a room whose shared wall the neighbour's push
            # already built). Keep one face, drop the duplicates.
            if not faces[0].attrs:
                faces[0].attrs = dict(_dominant_attrs(faces[1:]))
            for f in faces[1:]:
                self.remove_face(f)
            return faces[0]
        loops_out.sort(key=_loop_area, reverse=True)
        outer, holes = loops_out[0], loops_out[1:]
        _orient_union_loops(outer, holes, n0)
        interior = [self.find_edge(by_id[tuple(k)[0]], by_id[tuple(k)[-1]])
                    for k, c in counts.items() if c >= 2]
        kept = {id(e) for e in keep}
        for f in faces:
            self.remove_face(f)
        for e in interior:
            if e is not None and not e.faces and id(e) not in kept:
                self.remove_edge(e)
        merged = self.add_face([v.position for v in outer],
                               [[v.position for v in h] for h in holes] or None)
        merged.attrs = dict(_dominant_attrs(faces))
        return merged

    def revert_stitch(self, rec: dict) -> None:
        """Undo a single stitch primitive recorded by the methods above."""
        kind = rec["kind"]
        if kind == "split":
            for face in rec["faces"]:
                for loop in (face.loop, *face.hole_loops):
                    if rec["mid"] in loop:
                        loop.remove(rec["mid"])
            # New sub-edges are deleted; reused ones (a neighbour's edge) only
            # lose the faces this split added to them.
            for ekey, enew in (("e0", "e0_new"), ("e1", "e1_new")):
                sub = rec[ekey]
                if rec[enew]:
                    self.remove_edge(sub)
                else:
                    for face in rec["faces"]:
                        if face in sub.faces:
                            sub.faces.remove(face)
            self.relink_edge(rec["edge"])
            for face in rec["faces"]:
                if face not in rec["edge"].faces:
                    rec["edge"].faces.append(face)
        elif kind == "collapse":
            v = rec["v"]
            if v not in self.vertices:
                self.vertices.append(v)
            self._registry.setdefault(_key(v.position), v)
            if rec["new_edge_new"]:
                self.remove_edge(rec["new_edge"])
            else:
                for face in rec["faces"]:
                    if face in rec["new_edge"].faces:
                        rec["new_edge"].faces.remove(face)
            self.relink_edge(rec["e1"])
            self.relink_edge(rec["e2"])
            for face in rec["faces"]:
                self._insert_into_face_loops(face, rec["n1"], rec["n2"], v)
                if face not in rec["e1"].faces:
                    rec["e1"].faces.append(face)
                if face not in rec["e2"].faces:
                    rec["e2"].faces.append(face)
        elif kind == "merge":
            self.remove_face(rec["merged"])
            self.relink_edge(rec["edge"])
            self.relink_face(rec["face_a"])
            self.relink_face(rec["face_b"])
        elif kind == "merge_pair":
            self.remove_face(rec["merged"])
            for e in rec["edges"]:
                self.relink_edge(e)
            self.relink_face(rec["face_a"])
            self.relink_face(rec["face_b"])

    def dissolve_edge(self, edge: Edge) -> Optional[Face]:
        """Dissolve a *redundant* coplanar edge, merging its two faces into one.

        Coplanar merge: an edge bordering exactly two faces that lie
        in the same plane (same outward normal) carries no silhouette — it is the
        seam left when a pushed wall ends up flush with an adjacent one. Splicing
        the two face loops along the shared edge and dropping the edge yields a
        single face (the "L"), no phantom line.

        Returns the new merged face, or ``None`` if the edge is not mergeable
        (not exactly two faces, not coplanar, shared on a hole loop, or the
        splice would not be a simple loop). The radial model makes this cheap:
        the two incident faces are right there on ``edge.faces``; nothing is
        rediscovered by position.
        """
        if len(edge.faces) != 2:
            return None
        face_a, face_b = edge.faces[0], edge.faces[1]
        if face_a is face_b:
            return None  # both sides are the same face (a slit) — leave it
        dot = QVector3D.dotProduct(face_a.normal(), face_b.normal())
        if abs(dot) < 0.999:
            return None  # not coplanar
        # Opposite-wound coplanar fragments (a push/pull artefact) are still one
        # face — flip B so the splice closes instead of leaving a phantom seam.
        loop_b = face_b.loop if dot > 0 else list(reversed(face_b.loop))
        merged = _splice_loops(face_a.loop, loop_b, edge.v0, edge.v1)
        if merged is None:
            return None
        loop_positions = [v.position for v in merged]
        hole_positions = [
            [v.position for v in h]
            for h in (*face_a.hole_loops, *face_b.hole_loops)
        ]
        self.remove_face(face_a)
        self.remove_face(face_b)
        self.remove_edge(edge)
        merged_face = self.add_face(loop_positions, hole_positions or None)
        merged_face.attrs = dict(_dominant_attrs((face_a, face_b)))
        return merged_face



def _deferred_state(name):
    def get(self):
        self._materialize()
        return getattr(self, name)

    def put(self, value):
        self._materialize()
        setattr(self, name, value)
    return property(get, put)


class DeferredMesh(Mesh):
    """A mesh read from a document whose vertices, edges and faces are not
    built yet (the experimental engine's lazy meshes): the first touch of
    any of them builds them, with the very code an eager read runs, and
    turns the object back into a plain :class:`Mesh`. A big model whose
    groups are only looked at never pays for millions of Python objects.

    :meth:`defer` only takes an EMPTY mesh, so the deferred build welds
    against the same empty registry the eager one would."""

    vertices = _deferred_state("vertices")
    edges = _deferred_state("edges")
    faces = _deferred_state("faces")
    _registry = _deferred_state("_registry")
    _displaced = _deferred_state("_displaced")

    @staticmethod
    def defer(mesh: Mesh, build, nfaces: int, source=None, *,
              build_from_plan=None) -> bool:
        """Turn ``mesh`` into a deferred one that runs ``build(mesh)`` on
        first touch and makes exactly ``nfaces`` faces; ``source`` is what
        it is built from, for :mod:`core.lazy_mesh` (kept until built).
        If a plan has already been computed, ``build_from_plan(mesh, plan)``
        can build the equivalent editable mesh from it.
        False (nothing done) unless it is a plain empty mesh."""
        d = mesh.__dict__
        if (type(mesh) is not Mesh or d["vertices"] or d["edges"]
                or d["faces"] or d["_registry"]):
            return False
        d["_deferred"] = build
        d["_deferred_nfaces"] = nfaces
        d["_deferred_source"] = source
        if build_from_plan is not None:
            d["_deferred_build_from_plan"] = build_from_plan
        mesh.__class__ = DeferredMesh
        return True

    def _materialize(self) -> None:
        build = self.__dict__.pop("_deferred")
        del self.__dict__["_deferred_nfaces"]
        del self.__dict__["_deferred_source"]
        plan = self.__dict__.pop("_deferred_plan", None)
        build_from_plan = self.__dict__.pop("_deferred_build_from_plan", None)
        self.__class__ = Mesh
        if plan is not None and build_from_plan is not None:
            build_from_plan(self, plan)
        else:
            build(self)

    def __reduce_ex__(self, protocol):
        # deepcopy / pickle copy the built mesh, never the pending build.
        self._materialize()
        return self.__reduce_ex__(protocol)


def _plain_face_vertices(faces, placement):
    vertices = set()
    for face in faces:
        if (type(face) is not Face or type(getattr(face, "attrs", None)) is not dict
                or type(getattr(face, "loop", None)) is not list or not face.loop
                or type(getattr(face, "hole_loops", None)) is not list):
            return None
        if face.attrs:
            for key in face.attrs:
                if type(key) is not str:
                    return None
            name = face.attrs.get("layer")
            if ((name is not None and type(name) is not str)
                    or type(face.attrs.get("hidden", False)) is not bool
                    or (placement and "texture" in face.attrs)):
                return None
        holes = face.hole_loops
        if holes and any(type(h) is not list or h is face.loop or len(h) < 3 for h in holes):
            return None
        for ring in ((face.loop, *holes) if holes else (face.loop,)):
            for v in ring:
                if type(v) is not Vertex:
                    return None
            vertices.update(ring)
    return vertices


def _plain_positions(vertices):
    for vertex in vertices:
        point = getattr(vertex, "position", None)
        if type(point) is not QVector3D or point.__dict__:
            return False
    return True


def plain_face_rows(faces):
    """Positions read during the face display pass cannot change later flags."""
    if (not standard_point_reads() or type(faces) is not list
            or Vertex.__hash__ is not object.__hash__ or Vertex.__eq__ is not object.__eq__
            or "__getattr__" in vars(Vertex)):
        return False
    vertices = _plain_face_vertices(faces, False)
    return vertices is not None and _plain_positions(vertices)


def plain_mesh_rows(mesh, *, placement=False):
    """May a drawing or STL export read this mesh in one batch?

    Inspect actual references, including detached corners and free wires.
    Even an exact QVector3D can have an instance-level toTuple override.
    Placement export also requires simple edge and texture attributes.
    """
    if (not standard_point_reads() or type(mesh.faces) is not list
            or type(mesh.edges) is not list or type(mesh.vertices) is not list):
        return False
    vertices = _plain_face_vertices(mesh.faces, placement)
    if vertices is None:
        return False
    for e in mesh.edges:
        if (type(e) is not Edge or type(e.hidden) is not bool or type(e.soft) is not bool
                or (e.layer is not None and type(e.layer) is not str)
                or (placement and (e.material is not None or e.curve is not None))
                or (e.soft and type(e.faces) is not list)
                or type(e.v0) is not Vertex or type(e.v1) is not Vertex):
            return False
        if e.soft:
            for f in e.faces:
                if type(f) is not Face:
                    return False
        vertices.add(e.v0)
        vertices.add(e.v1)
    return _plain_positions(vertices)


def face_count(mesh) -> int:
    """``len(mesh.faces)``, without building a deferred mesh to learn it."""
    if type(mesh) is DeferredMesh:
        return mesh.__dict__["_deferred_nfaces"]
    return len(mesh.faces)


def edge_materials(mesh):
    """Independent edge paints, including those of an unbuilt mesh."""
    if type(mesh) is DeferredMesh:
        from core.lazy_mesh import plan_of
        from formats.igz import _edge_material_map
        meta = mesh.__dict__["_deferred_source"]["meta"]
        if meta.get("edge_materials"):
            yield from _edge_material_map(meta, plan_of(mesh)).values()
    else:
        for edge in mesh.edges:
            if edge.material:
                yield edge.material


def face_attrs(mesh):
    """Each face's own attrs, in face order — for a deferred mesh only the
    first face of each distinct set (what a first-wins tally of materials
    needs), read from the document without building the mesh."""
    if type(mesh) is DeferredMesh:
        import numpy as np
        from formats.igz import _face_attrs_from_json
        src = mesh.__dict__["_deferred_source"]
        table = src["meta"].get("face_attrs") or []
        fa = np.asarray(src["face_attr"], dtype=np.int64)
        _u, first = np.unique(fa, return_index=True)
        for k in fa[np.sort(first)].tolist():
            yield (_face_attrs_from_json(table[k]) or {}) if k >= 0 else {}
        return
    for f in mesh.faces:
        yield f.attrs


def turn_face_over(face) -> None:
    """Reverse ``face``'s winding for the automatic orientation passes —
    which must not move paint from one side of a wall to the other.

    Paint lives by side: the front's in ``attrs`` (``PAINT_KEYS``), the
    back's own in ``attrs["back"]`` (a dict), or ``True`` when the back
    mirrors the front. Reversing the loop alone moves "front" to the other
    geometric side and takes its paint along. When the BACK has paint of
    its own, the sides were painted deliberately — a house wall, brick
    outside and plaster inside, wound the wrong way — and the two paints
    trade places as the winding turns, so the street keeps its brick and
    only the face now points the right way (Marco's question, 2026-09-18).

    A face painted on ONE side keeps the old rule: the paint follows the
    front. That is what a painted rectangle pulled into a box relies on —
    the base, turned over to face down, must come out painted OUTSIDE, «a
    painted box, not a box with one painted face» (Marco, 2026-08-27). The
    two rules meet where they should: paint on both sides pins the sides;
    paint on one side goes with the correction.

    The explicit Reverse Faces command (``FlipFacesCommand``) swaps nothing,
    by design: there the material follows the front, the classic behaviour."""
    attrs = face.attrs if face.attrs is not None else {}
    back = attrs.get("back")
    if isinstance(back, dict):
        front = {k: attrs.pop(k) for k in PAINT_KEYS if k in attrs}
        attrs.pop("back", None)
        attrs.update(back)
        if front:
            attrs["back"] = front
        face.attrs = attrs
    face.loop.reverse()
    for h in face.hole_loops:
        h.reverse()


def _dominant_attrs(faces) -> dict:
    """The attrs of the largest-area face that carries any — the dominant
    contributor when a merge collapses several faces into one survivor."""
    best: dict = {}
    best_area = -1.0
    for f in faces:
        if f.attrs and f.area() > best_area:
            best = f.attrs
            best_area = f.area()
    return best


def _shared_edge_index(loop: list[Vertex], v0: Vertex, v1: Vertex) -> Optional[int]:
    """Index ``i`` where ``loop[i]``–``loop[i+1]`` is the edge ``{v0, v1}``."""
    n = len(loop)
    for i in range(n):
        a, b = loop[i], loop[(i + 1) % n]
        if (a is v0 and b is v1) or (a is v1 and b is v0):
            return i
    return None


def _splice_loops(
    loop_a: list[Vertex], loop_b: list[Vertex], v0: Vertex, v1: Vertex
) -> Optional[list[Vertex]]:
    """Merge two vertex loops sharing the edge ``{v0, v1}`` into one, dropping the
    shared edge. Both loops must carry the edge on their *outer* boundary with
    consistent winding (the edge runs ``u→w`` in one and ``w→u`` in the other);
    returns ``None`` otherwise, or if the result would repeat a vertex."""
    ia = _shared_edge_index(loop_a, v0, v1)
    ib = _shared_edge_index(loop_b, v0, v1)
    if ia is None or ib is None:
        return None
    na, nb = len(loop_a), len(loop_b)
    u, w = loop_a[ia], loop_a[(ia + 1) % na]  # A traverses the edge u → w
    # Consistent winding requires B to traverse it the other way, w → u.
    if not (loop_b[ib] is w and loop_b[(ib + 1) % nb] is u):
        return None
    sa = (ia + 1) % na                          # rotate A to start at w → [w … u]
    a_path = loop_a[sa:] + loop_a[:sa]
    sb = (ib + 1) % nb                          # rotate B to start at u → [u … w]
    b_path = loop_b[sb:] + loop_b[:sb]
    merged = a_path[:-1] + b_path[:-1]          # drop the duplicated u and w
    if len({id(v) for v in merged}) != len(merged):
        return None                             # a vertex repeats → not simple
    return merged


def _trace_loops(outline: list[tuple[Vertex, Vertex]]) -> Optional[list[list[Vertex]]]:
    """Trace a set of undirected boundary edges into closed vertex loops. Returns
    ``None`` if any vertex has valence ≠ 2 (a pinched / non-simple outline)."""
    adj: dict[Vertex, list[Vertex]] = {}
    edges: set = set()
    for u, w in outline:
        if u is w:
            # An edge onto itself: the outline is pinched, not simple. Some
            # imported models carry one, and it must be a refusal here rather
            # than a set of one endpoint further down.
            return None
        adj.setdefault(u, []).append(w)
        adj.setdefault(w, []).append(u)
        edges.add(frozenset((u, w)))
    for nbrs in adj.values():
        if len(nbrs) != 2:
            return None
    loops: list[list[Vertex]] = []
    while edges:
        a, b = tuple(next(iter(edges)))
        edges.discard(frozenset((a, b)))
        loop = [a, b]
        prev, cur = a, b
        while True:
            nbrs = adj[cur]
            nxt = nbrs[0] if nbrs[0] is not prev else nbrs[1]
            edges.discard(frozenset((cur, nxt)))
            if nxt is loop[0]:
                break
            loop.append(nxt)
            prev, cur = cur, nxt
        loops.append(loop)
    return loops


def _orient_union_loops(
    outer: list[Vertex], holes: list[list[Vertex]], normal: QVector3D
) -> None:
    """Restore face winding after tracing an undirected union boundary.

    The tracer may choose either direction independently for each loop.
    Keep the source face's front side and wind holes opposite to the outer
    boundary, without swapping front/back paint.
    """
    if QVector3D.dotProduct(Face(outer).normal(), normal) < 0:
        outer.reverse()
    for hole in holes:
        if QVector3D.dotProduct(Face(hole).normal(), normal) > 0:
            hole.reverse()


def _loop_area(loop: list[Vertex]) -> float:
    """Newell-magnitude area of a vertex loop (orientation-independent)."""
    n = QVector3D(0.0, 0.0, 0.0)
    count = len(loop)
    for i in range(count):
        cur = loop[i].position
        nxt = loop[(i + 1) % count].position
        n = n + QVector3D(
            (cur.y() - nxt.y()) * (cur.z() + nxt.z()),
            (cur.z() - nxt.z()) * (cur.x() + nxt.x()),
            (cur.x() - nxt.x()) * (cur.y() + nxt.y()),
        )
    return 0.5 * n.length()
