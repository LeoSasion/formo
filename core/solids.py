# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Solid booleans on groups and components — the classic Solid Tools.

Outer Shell, Union, Subtract, Trim, Intersect and Split, with the
classic rules:

* A **solid** is a group or component instance with a closed volume: every
  edge borders exactly two faces, no stray edges, no groups nested inside.
* The result is always a **group** (a component instance used as input is
  replaced by a group; its definition and other instances do not change).
* Every face keeps the material it had; the faces a cut creates take the
  material of the solid that cut them. A container's paint is baked onto
  the faces that wore it.
* Subtract: the FIRST solid cuts the SECOND and disappears. Trim: the same,
  the cutter stays. Split: A−B, B−A and A∩B, three groups. Outer Shell:
  the union without anything inside (inner voids go too); Union keeps them.

Deviation, on purpose: the result goes on the layer of the solid that
receives the operation, not on the current layer (a habit of the classic
tool that its users complain about).

The arithmetic is manifold3d (Apache-2.0, the kernel of OpenSCAD and
Blender's booleans): robust on the coincident faces and shared edges real
models are full of. Each triangle carries the id of the face it came from,
which is how materials survive; the result's triangles are merged back into
clean polygons with holes by ``formats.fuse`` (coplanar, same material), and
the seams of curved surfaces stay soft.
"""
from __future__ import annotations

import numpy as np
from PySide6.QtGui import QVector3D

from core.group import Group, world_mesh
from core.mesh import Mesh

#: Operations, in the classic order.
OUTER_SHELL, UNION, SUBTRACT, TRIM, INTERSECT, SPLIT = (
    "outer_shell", "union", "subtract", "trim", "intersect", "split")
OPS = (OUTER_SHELL, UNION, SUBTRACT, TRIM, INTERSECT, SPLIT)

#: The group names given to the results (translated where shown).
RESULT_NAMES = {OUTER_SHELL: "Outer shell", UNION: "Union",
                SUBTRACT: "Difference", TRIM: "Trimmed",
                INTERSECT: "Intersection", SPLIT: "Split"}


class SolidError(Exception):
    """An operation that cannot run; the message is for the user."""


# ---- What is a solid ---------------------------------------------------------

def _lazily_open(mesh) -> bool:
    """Whether a still-unbuilt mesh already shows it is no solid: an edge not
    between exactly two faces (no face of a document read back is interior).
    Selecting a big group built it, and its copy in the world when placed,
    only for the panel to say nothing about a volume (#1092)."""
    from core.lazy_mesh import plan_of
    plan = plan_of(mesh)
    return plan is not None and bool((np.diff(plan.ef_start) != 2).any())


def _solid_faces(mesh):
    if _lazily_open(mesh) or not mesh.faces:
        return []
    for e in mesh.edges:
        n = sum(1 for f in e.faces if not getattr(f, "interior", False))
        if n != 2:
            return []
    return [f for f in mesh.faces if not getattr(f, "interior", False)]


def solid_report(mesh) -> tuple[bool, float | None]:
    """``(is_solid, volume)`` for a mesh: every edge between exactly two
    faces, no stray edges, at least one face. Volume in m³ when solid."""
    from core.bim import face_set_volume
    vol = face_set_volume(_solid_faces(mesh))
    if vol is None or vol <= 1e-12:
        return False, None
    return True, vol


def is_solid(group) -> bool:
    return solid_volume(group) is not None


def solid_volume(group) -> float | None:
    """The group's volume when it is a solid (a «Solid Group»),
    else ``None``. Nested groups disqualify it."""
    mesh = _candidate(group)
    if mesh is None:
        return None
    ok, vol = solid_report(mesh)
    return vol if ok else None


def _candidate(group):
    if (not isinstance(group, Group) or getattr(group, "children", None)
            or _lazily_open(group.mesh)):
        return None
    return world_mesh(group)


# ---- Group <-> manifold --------------------------------------------------------

class _Sources:
    """Every source face, globally numbered across the inputs: what a
    result triangle's ``face_id`` points back to."""

    def __init__(self) -> None:
        self.attrs: list[dict] = []
        #: Pairs of source face ids joined by a soft edge (curved surfaces).
        self.soft_pairs: set[tuple[int, int]] = set()
        #: Source edges that carry more than their ends — a circle's curve
        #: id, a tag, hidden — as ``(a, b, curve_key, layer, hidden)`` in
        #: world space; ``curve_key`` is ``(input index, id)`` because two
        #: instances of one component share their curve ids.
        self.flagged: list[tuple] = []


def _inward(operands):
    """One cross product batch, with a separate, ordered sum per operand.

    The winding check uses the world origin, not the local reference point
    used by the volume guard. Keep NumPy's reduction even near cancellation.
    Bound the temporary arrays when many large shells are in the selection.
    """
    start = 0
    while start < len(operands):
        end = start + 1
        total = len(operands[start][2][1])
        while end < len(operands):
            count = len(operands[end][2][1])
            if total + count > 8192:
                break
            total += count
            end += 1
        batch = [rows for _, _, rows in operands[start:end]]
        if len(batch) == 1:
            v, t, _ = batch[0]
            a, b, c = v[t[:, 0]], v[t[:, 1]], v[t[:, 2]]
        else:
            a, b, c = (np.concatenate([v[t[:, j]] for v, t, _ in batch]) for j in range(3))
        terms = np.einsum("ij,ij->i", a, np.cross(b, c))
        del a, b, c
        pos = 0
        for _, t, _ in batch:
            stop = pos + len(t)
            yield terms[pos:stop].sum() < 0
            pos = stop
        start = end


def _register_sources(group, mesh, faces, sources: _Sources, index_in_op: int):
    """Index material, layer, curve and smoothing provenance before native conversion."""
    from core.materials import effective_attrs
    from core.group import effective_material
    paint = effective_material(group)
    face_id: dict = {}

    for face in faces:
        fid = len(sources.attrs)
        face_id[id(face)] = fid
        attrs = effective_attrs(dict(face.attrs or {}), paint)
        sources.attrs.append({k: (dict(v) if isinstance(v, dict) else v)
                              for k, v in attrs.items()})
    for e in mesh.edges:
        if getattr(e, "soft", False):
            fs = [face_id.get(id(face)) for face in e.faces]
            fs = [x for x in fs if x is not None]
            if len(fs) == 2:
                sources.soft_pairs.add((min(fs), max(fs)))
        cid = getattr(e, "curve", None)
        layer = getattr(e, "layer", None)
        hidden = getattr(e, "hidden", False)
        if cid is not None or layer is not None or hidden:
            sources.flagged.append((
                e.a.toTuple(), e.b.toTuple(),
                None if cid is None else (index_in_op, cid), layer, hidden))


def _to_manifold(group, operand, sources: _Sources, index_in_op: int, inward):
    import manifold3d as m3d
    mesh, faces, (v, t, f) = operand
    _register_sources(group, mesh, faces, sources, index_in_op)
    if not len(t):
        raise SolidError("empty")
    if inward:
        t = t[:, ::-1].copy()
    man = m3d.Manifold(m3d.Mesh64(vert_properties=v, tri_verts=t, face_id=f))
    if man.status() != m3d.Error.NoError:
        # A face's triangulation can leave a corner of a neighbouring face
        # lying ON one of its triangle edges — two door openings in a row,
        # their tops at one height, give a triangle whose long edge runs
        # past both holes' corners. That draws fine but is not a closed
        # triangle surface, and the boolean refuses it (#227). Only then,
        # split those triangles at the corners and try once more: what
        # converts today converts exactly as before.
        v, t, f = _conform_t_junctions(v, t, f)
        man = m3d.Manifold(m3d.Mesh64(vert_properties=v, tri_verts=t,
                                      face_id=f))
        if man.status() != m3d.Error.NoError:
            raise SolidError("not manifold")
    return man


def _conform_t_junctions(v, t, f, rel_tol: float = 1e-9):
    """Split every triangle that has a vertex of the mesh lying inside one
    of its edges: the triangle's outline with those vertices inserted, in
    order, fanned from a new point at its centroid (strictly inside, so no
    sliver comes out). Returns new ``(vertices, triangles, face_ids)``."""
    scale = max(1.0, float(np.abs(v).max())) if len(v) else 1.0
    tol = rel_tol * scale
    verts = [tuple(p) for p in v.tolist()]
    out_t: list = []
    out_f: list = []
    for tri, fid in zip(t.tolist(), f.tolist()):
        ring: list = []
        split = False
        for k in range(3):
            a, b = tri[k], tri[(k + 1) % 3]
            ring.append(a)
            pa, pb = v[a], v[b]
            d = pb - pa
            length2 = float(d @ d)
            if length2 <= tol * tol:
                continue
            box_lo = np.minimum(pa, pb) - tol
            box_hi = np.maximum(pa, pb) + tol
            near = np.flatnonzero(np.all((v >= box_lo) & (v <= box_hi),
                                         axis=1))
            hits = []
            for i in near.tolist():
                if i in (a, b):
                    continue
                s = float((v[i] - pa) @ d) / length2
                if s <= 1e-9 or s >= 1.0 - 1e-9:
                    continue
                off = v[i] - (pa + s * d)
                if float(off @ off) <= tol * tol:
                    hits.append((s, i))
            if hits:
                split = True
                ring.extend(i for _s, i in sorted(hits))
        if not split:
            out_t.append(tri)
            out_f.append(fid)
            continue
        c = len(verts)
        verts.append(tuple(v[tri].mean(axis=0).tolist()))
        n = len(ring)
        for k in range(n):
            out_t.append((c, ring[k], ring[(k + 1) % n]))
            out_f.append(fid)
    return (np.asarray(verts, dtype=np.float64),
            np.asarray(out_t, dtype=np.uint32),
            np.asarray(out_f, dtype=np.uint32))


def _loops_from(man, sources: _Sources, drop_voids: bool = False):
    """The result's triangles as ``(pts, attrs, fid)`` loops, optionally
    without the inner shells (Outer Shell)."""
    mesh = man.to_mesh64()
    v = np.asarray(mesh.vert_properties, dtype=np.float64)[:, :3]
    t = np.asarray(mesh.tri_verts, dtype=np.int64)
    fid = np.asarray(mesh.face_id, dtype=np.int64)
    if len(t) == 0:
        return []
    keep = np.ones(len(t), dtype=bool)
    if drop_voids:
        keep = _outer_shell_mask(v, t)
    # Only the lists of corners change during fusion and simplification.
    # Materialise each output vector once, then let Mesh own its vertices.
    coords = [QVector3D(*row) for row in v.tolist()]
    loops = []
    for (i, j, k), f, ok in zip(t.tolist(), fid.tolist(), keep.tolist()):
        if not ok:
            continue
        pts = [coords[i], coords[j], coords[k]]
        attrs = sources.attrs[f] if 0 <= f < len(sources.attrs) else {}
        loops.append((pts, attrs, f))
    return loops


def _outer_shell_mask(v, t):
    """Keep the triangles of the shells that bound volume from outside:
    an inner void is a connected shell of negative signed volume."""
    n = len(t)
    parent = list(range(len(v)))

    def find(x):
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x

    for a, b, c in t.tolist():
        ra, rb, rc = find(a), find(b), find(c)
        parent[rb] = ra
        parent[find(rc)] = ra
    roots = np.array([find(a) for a in t[:, 0].tolist()])
    a, b, c = v[t[:, 0]], v[t[:, 1]], v[t[:, 2]]
    vol = np.einsum("ij,ij->i", a, np.cross(b, c))
    keep = np.ones(n, dtype=bool)
    for r in set(roots.tolist()):
        sel = roots == r
        if vol[sel].sum() < 0:
            keep[sel] = False
    return keep


def _group_from_loops(loops, sources: _Sources, name: str, layer):
    """A new group with clean polygon faces: coplanar same-material
    triangles merged (formats.fuse), collinear corners dropped, and the
    seams between faces that came from a soft pair kept soft."""
    from formats.fuse import fuse_coplanar_loops
    tagged = []
    # Triangles of one source face share read-only attributes until
    # add_regions gives each resulting face its own dictionary.
    by_face = {}
    for pts, attrs, f in loops:
        key = (f, id(attrs))
        a = by_face.get(key)
        if a is None:
            a = by_face[key] = dict(attrs)
            a["_solid_src"] = f
        tagged.append((pts, a))
    fused = fuse_coplanar_loops(tagged)
    mesh = Mesh()
    polys = []
    for outer, holes, attrs, originals in fused:
        polys.append((list(outer), [list(h) for h in (holes or [])],
                      attrs, originals))
    _drop_collinear(polys)
    # Retain the source number until the new edges have their incidences.
    # Each face owns its attribute dictionary, even for repaired regions.
    mesh.add_regions(lambda: iter(polys))
    if sources.soft_pairs:
        for e in mesh.edges:
            if len(e.faces) != 2:
                continue
            left, right = e.faces
            a, b = left.attrs.get("_solid_src"), right.attrs.get("_solid_src")
            if a is not None and b is not None:
                pair = (a, b) if a <= b else (b, a)
                if pair in sources.soft_pairs:
                    e.soft = True
    for face in mesh.faces:
        face.attrs.pop("_solid_src", None)
    _carry_edge_flags(mesh, sources)
    g = Group(mesh, name=name)
    if layer is not None:
        g.layer = layer
    return g


def _carry_edge_flags(mesh, sources: _Sources, rel_tol: float = 1e-7) -> None:
    """Every result edge lying along a source edge takes that edge's curve,
    tag and hidden flag. Without this a cylinder's top circle came out of
    any cut as loose segments — even when the cut never touched it. A curve
    the cut broke comes back as one curve per remaining arc."""
    if not sources.flagged or not mesh.edges:
        return
    from core._native import native

    origins = native.solid_edge_sources(
        [row[:2] for row in sources.flagged],
        [(e.a.toTuple(), e.b.toTuple()) for e in mesh.edges], rel_tol)
    by_key: dict = {}
    for e, index in zip(mesh.edges, origins, strict=True):
        if index < 0:
            continue
        _a, _b, key, layer, hidden = sources.flagged[index]
        e.layer = layer
        e.hidden = bool(hidden)
        if key is not None:
            by_key.setdefault(key, []).append(e)
    # One id per unbroken run: the chain goes on through a vertex where
    # exactly two of its edges meet (the side seams of a cylinder meet the
    # rim there too, so other edges do not break it).
    for edges in by_key.values():
        parent = {e: e for e in edges}

        def find(x):
            while parent[x] is not x:
                parent[x] = parent[parent[x]]
                x = parent[x]
            return x

        incident = {}
        for e in edges:
            incident.setdefault(e.v0, []).append(e)
            if e.v1 is not e.v0:
                incident.setdefault(e.v1, []).append(e)
        for mine in incident.values():
            if len(mine) == 2:
                parent[find(mine[0])] = find(mine[1])
        ids: dict = {}
        for e in edges:
            r = find(e)
            if r not in ids:
                ids[r] = Mesh.next_curve_id()
            e.curve = ids[r]


def _drop_collinear(polys, tol: float = 1e-9) -> None:
    """A corner every ring passes straight through is not a corner: the
    triangulation left them along edges, and the classic result has none."""
    from core._native import native, qt_hypot

    rings = [ring for outer, holes, *_ in polys for ring in (outer, *(holes or ()))]
    if not rings:
        return
    hypot = qt_hypot(calibrate=sum(map(len, rings)) >= 4096)
    metrics = None
    if hypot is None:
        # On an uncalibrated build Qt supplies only the vector quantities.
        metrics = []
        for ring in rings:
            for i, point in enumerate(ring):
                a, b = point - ring[i - 1], ring[(i + 1) % len(ring)] - point
                metrics.append((QVector3D.crossProduct(a, b).length(), a.length(),
                                b.length(), QVector3D.dotProduct(a, b)))
    edits = native.solid_ring_edits(
        [[p.toTuple() for p in ring] for ring in rings], tol, hypot, metrics)
    for index, keep in edits:
        ring = rings[index]
        ring[:] = [ring[i] for i in keep]


# ---- The operations ------------------------------------------------------------

def _need_solid(g, base):
    from core._native import native, qt_hypot
    from core.mesh import Face
    from core.orient import _face_shape, _project_faces

    mesh = _candidate(g)
    faces = _solid_faces(mesh) if mesh is not None else []
    if not faces:
        raise SolidError("not a solid")
    if all(type(f) is Face for f in faces):
        rings = [ring for f in faces for ring in (f.loop, *f.hole_loops)]
        if not native.shell_closed(rings):
            raise SolidError("not a solid")
        hypot = qt_hypot(calibrate=len(faces) >= 512)
        projection = _project_faces(faces) if hypot is None else None
        volume, rows = native.solid_shell(
            [_face_shape(f) for f in faces], base, hypot, projection)
    else:
        # Custom face providers own their tessellation.
        from core.bim import face_set_volume
        volume = face_set_volume(faces)
        rows = None
    if volume is None or volume <= 1e-12:
        raise SolidError("not a solid")
    if rows is None:
        rows = native.solid_triangles(
            [[tuple((p.x(), p.y(), p.z()) for p in tri)
              for tri in f.triangulate(f.normal())] for f in faces], base)
    return mesh, faces, rows


def run(op: str, groups: list) -> tuple[list, list]:
    """Run ``op`` on ``groups`` (in pick order: for Subtract and Trim the
    first is the cutter, the second the target). Returns
    ``(removed, created)`` — the groups to take out of the model and the
    new result groups, in the order they should appear."""
    import manifold3d as m3d
    if op not in OPS:
        raise ValueError(op)
    if len(groups) < 2:
        raise SolidError("two solids")
    # Validate the entire selection before starting a boolean. A placed
    # mesh includes transformed materials and can serve both operations.
    operands = []
    base = 0
    for g in groups:
        operand = _need_solid(g, base)
        base += len(operand[1])
        operands.append(operand)
    sources = _Sources()
    mans = [_to_manifold(groups[i], operands[i], sources, i, inward)
            for i, inward in enumerate(_inward(operands))]
    del operands, operand
    first, second = groups[0], groups[1]
    from core.i18n import tr
    name = tr(RESULT_NAMES[op])

    def out(man, label, layer, drop_voids=False):
        loops = _loops_from(man, sources, drop_voids)
        if not loops:
            return None
        return _group_from_loops(loops, sources, label, layer)

    target_layer = getattr(second if op in (SUBTRACT, TRIM) else first,
                           "layer", None)
    if op in (UNION, OUTER_SHELL):
        man = m3d.Manifold.batch_boolean(mans, m3d.OpType.Add)
        res = out(man, name, target_layer, drop_voids=(op == OUTER_SHELL))
        if res is None:
            raise SolidError("empty")
        return list(groups), [res]
    if op == INTERSECT:
        man = m3d.Manifold.batch_boolean(mans, m3d.OpType.Intersect)
        res = out(man, name, target_layer)
        if res is None:
            raise SolidError("no overlap")
        return list(groups), [res]
    a, b = mans[0], mans[1]
    if (a ^ b).is_empty():
        raise SolidError("no overlap")
    if op in (SUBTRACT, TRIM):
        res = out(b - a, name, target_layer)
        if res is None:
            raise SolidError("empty")
        removed = [first, second] if op == SUBTRACT else [second]
        return removed, [res]
    # SPLIT: B−A, A−B, A∩B — three groups.
    made = [out(b - a, name, getattr(second, "layer", None)),
            out(a - b, name, getattr(first, "layer", None)),
            out(a ^ b, name, getattr(first, "layer", None))]
    return [first, second], [g for g in made if g is not None]


# ---- Undoable command ----------------------------------------------------------

from core.history import Command  # noqa: E402  (history imports group, not us)


class SolidOperationCommand(Command):
    """One solid operation as one undo step: the inputs leave the list they
    live in (the model, or the container being edited), the results take
    the place of the first input that left, and they end up selected."""

    def __init__(self, op: str, groups: list) -> None:
        self.op = op
        self.groups = list(groups)
        self.removed: list | None = None
        self.created: list | None = None
        self._slots: list = []            # (owner list, index, group)
        self._home = None
        self._selection = None

    def prepare(self) -> None:
        """Run the boolean now, so a :class:`SolidError` reaches the caller
        (``History.execute`` swallows what ``do`` raises)."""
        if self.created is None:
            self.removed, self.created = run(self.op, self.groups)

    def do(self, scene) -> None:
        from core.history import group_owner_list
        self.prepare()                     # once; redo reuses the result
        self._selection = set(scene.selection)
        home = group_owner_list(scene, self.groups[-1 if self.op in (
            SUBTRACT, TRIM) else 0]) or scene.groups
        self._home = home
        self._slots = []
        for g in self.removed:
            owner = group_owner_list(scene, g)
            if owner is None:
                continue
            i = owner.index(g)
            self._slots.append((owner, i, g))
        at = min((i for o, i, _g in self._slots if o is home),
                 default=len(home))
        for owner, _i, g in self._slots:
            owner.remove(g)
            scene.selection.discard(g)
        home[at:at] = self.created
        scene.selection = set(self.created)
        scene.version += 1

    def undo(self, scene) -> None:
        for g in self.created or []:
            if g in self._home:
                self._home.remove(g)
        for owner, i, g in sorted(self._slots, key=lambda s: s[1]):
            owner.insert(min(i, len(owner)), g)
        scene.selection = set(self._selection or ())
        scene.version += 1
