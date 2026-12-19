# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""STL import/export — triangle soup for 3D printing and mesh interchange.

Binary STL: every face (the loose mesh plus every group) is triangulated and
written with its outward geometric normal. The engine keeps solids
outward-consistent (``orient_outward``), so the normals come out right for
slicers. STL carries no colour or units, so the file is written in the unit
the caller picks: ``save_stl`` defaults to the model's own metres, and the
export menu asks — millimetres first, which is what slicers assume (#513).
"""
from __future__ import annotations

import math
import struct
from pathlib import Path

from PySide6.QtGui import QVector3D

STL_UNITS = {"m": 1.0, "cm": 0.01, "mm": 0.001, "in": 0.0254, "ft": 0.3048}
_BINARY_HEADER_SIZE = 84
_BINARY_TRIANGLE_SIZE = 50
_MAX_FLOAT32 = 3.4028234663852886e38
_BATCH_SIZE = 4096


def _sources(scene, group_visible=None, *, local=None):
    """Run of loose faces or a placement, in render order.

    With no root matrices render_faces exposes every local mesh separately.
    A preflight can choose that walk without building the deferred groups.
    """
    if not hasattr(scene, "render_faces"):
        yield (scene.mesh.faces if hasattr(scene, "mesh") else scene.faces), None
        return
    groups = getattr(scene, "groups", [])
    if local is None:
        if not any(getattr(g, "xform", None) is not None for g in groups):
            yield scene.render_faces(), None
            return
    elif local:
        from core.mesh import DeferredMesh
        yield (f for f in scene.loose_mesh.faces if scene.entity_visible(f)), None
        for g, _ in scene.placements():
            if type(g.mesh) is DeferredMesh:
                yield None, g
            else:
                yield g.mesh.faces, None
        return
    yield (f for f in scene.loose_mesh.faces if scene.entity_visible(f)), None
    if group_visible is None:
        for g in groups:
            if scene.entity_visible(g) and not getattr(g, "billboard", False):
                yield None, g
        return
    # The caller verified ordinary groups. An untagged root shares a
    # layer decision, but its own hide flag still takes precedence.
    untagged = None
    for g in groups:
        if g.hidden or g.billboard:
            continue
        if not g.layer:
            if untagged is None:
                untagged = bool(group_visible(g))
            if untagged:
                yield None, g
        elif group_visible(g):
            yield None, g


def _faces(scene):
    """Every renderable world-space face, including component instances."""
    from core.group import world_mesh
    for faces, group in _sources(scene):
        yield from faces if group is None else world_mesh(group).faces


def _placed_runs(scene, hypot, min_area, drawings, local):
    import sys
    from core import mesh
    from core._native import native
    from core.group import bulk_export_triangles, repeated_part, world_mesh

    # The caller checked the source objects. Neither cache survives an export.
    templates = {}
    bulk = {}
    scale = mesh._KEY_SCALE
    tol2 = (10. ** -mesh._KEY_DECIMALS) ** 2
    batch = None

    def finish():
        xyz, rings, faces, *_ = batch.take()
        indices, _, _ = native.triangulate_faces(
            xyz, [0, *rings], [0, *faces], sys.version_info >= (3, 12),
            hypot, None, probes=False, min_area=min_area)
        return xyz[indices]

    group_visible = None if scene._edit_stack else scene._visible_mesh_layer()
    for faces, g in _sources(scene, group_visible, local=local):
        if g is not None and g.xform is not None:
            part = templates.get(g.mesh)
            if part is None:
                part = repeated_part(g.mesh, templates)
            if part:
                if batch is None:
                    batch = native.HlrPlanBatch(0, 0, 0)
                if part.append(batch, g.xform.data(), scale, tol2, include_edges=False) is not None:
                    continue
        if batch is not None:
            yield True, finish()
            batch = None
        if g is None:
            yield False, faces
        elif type(g.mesh) is mesh.DeferredMesh:
            yield native.PlacementSnapshot, drawings[g.mesh]
        else:
            packed = (bulk_export_triangles(g, hypot, min_area, bulk)
                      if g.xform is not None else None)
            if packed is not None:
                yield True, packed
            else:
                yield False, world_mesh(g).faces
    if batch is not None:
        yield True, finish()


def _placement_order(scene, hypot, min_area, drawings):
    """True for a nested local walk, False for roots, None for a live read.

    A later plugin can edit an earlier face while it is pending. Keep
    the original 4096-face blocks in that case. Check types before
    touching containers, even on a hidden component.
    """
    from PySide6.QtGui import QMatrix4x4
    from core.group import Group
    from core.mesh import DeferredMesh, Mesh, plain_mesh_rows

    groups = scene.groups
    if type(groups) is not list:
        return None
    placed = False
    for g in groups:
        if type(g) is not Group:
            return None
        if g.xform is not None:
            placed = True
    if not placed and ("render_faces" in vars(scene) or "placements" in vars(scene)
                       or not any(type(g.mesh) is DeferredMesh for g in groups)):
        return None
    loose = scene.loose_mesh
    if type(loose) is not Mesh:
        return None
    sources = {loose}
    drawing_for = None
    branches = set()
    pending = [groups]
    while pending:
        for g in pending.pop():
            if (type(g) is not Group or type(g.children) is not list
                    or type(g.hidden) is not bool or type(g.billboard) is not bool
                    or (g.layer is not None and type(g.layer) is not str)):
                return None
            if g.hidden or g.billboard:
                continue
            if g.children:
                if placed or id(g.children) in branches:
                    return None
                branches.add(id(g.children))
                pending.append(g.children)
            if g.xform is not None and (type(g.xform) is not QMatrix4x4 or g.xform.__dict__):
                return None
            if type(g.mesh) is Mesh:
                sources.add(g.mesh)
            elif type(g.mesh) is DeferredMesh and g.xform is None:
                if g.mesh not in drawings:
                    if drawing_for is None:
                        from formats.igz import _drawing_check
                        drawing_for = _drawing_check(hypot, min_area)
                    drawing = drawing_for(g.mesh)
                    if drawing is not None:
                        drawings[g.mesh] = drawing
                    elif scene.entity_visible(g):
                        return None
            elif scene.entity_visible(g):
                return None
    if not all(plain_mesh_rows(m, placement=True) for m in sources):
        return None
    return not placed and bool(branches or scene._edit_stack)


def _triangle_batches(scene, hypot):
    from itertools import chain, groupby
    from operator import itemgetter
    from .meshexport import _MIN_TRI_AREA, export_triangle_batches

    from core.scene import default_visibility
    from core._native import native

    # A later visibility callback can still edit an earlier loose face
    # while it is pending in a 4096-face block.
    drawings = {}
    local = None
    if hypot is not None and default_visibility(scene):
        local = _placement_order(scene, hypot, _MIN_TRI_AREA, drawings)
    if local is None:
        yield from export_triangle_batches(_faces(scene))
        return
    # Keep small adjacent meshes together. A packed instance must not move
    # ahead of the loose or ordinary faces that preceded it.
    runs = _placed_runs(scene, hypot, _MIN_TRI_AREA, drawings, local)
    for packed, parts in groupby(runs, itemgetter(0)):
        rows = map(itemgetter(1), parts)
        if packed is native.PlacementSnapshot:
            yield native.PlacementSnapshot.triangle_positions(list(rows))
        elif packed:
            yield from rows
        else:
            yield from export_triangle_batches(chain.from_iterable(rows))


def iter_triangles(scene):
    """Yield ``(a, b, c)`` world-space triangles for the whole scene."""
    from .meshexport import export_triangles
    for face in _faces(scene):
        yield from export_triangles(face)


def _normal(a: QVector3D, b: QVector3D, c: QVector3D) -> QVector3D:
    n = QVector3D.crossProduct(b - a, c - a)
    length = n.length()
    return n / length if length > 1e-12 else QVector3D(0.0, 0.0, 0.0)


def _tick(progress, fraction: float, message: str) -> None:
    if progress is not None:
        progress(fraction, message)


def _scaled_point(values, scale: float) -> tuple[float, float, float]:
    point = tuple(value * scale for value in values)
    if not all(math.isfinite(value) and abs(value) <= _MAX_FLOAT32
               for value in point):
        raise ValueError("STL contains a coordinate outside the supported range")
    return point


def _non_degenerate(triangle) -> bool:
    a, b, c = triangle
    ab = (b[0] - a[0], b[1] - a[1], b[2] - a[2])
    ac = (c[0] - a[0], c[1] - a[1], c[2] - a[2])
    cross = (ab[1] * ac[2] - ab[2] * ac[1],
             ab[2] * ac[0] - ab[0] * ac[2],
             ab[0] * ac[1] - ab[1] * ac[0])
    return math.hypot(*cross) > 1e-12


def _binary_chunks(path, count, scale, progress, box):
    """Read up to the next callback, weld in batches of accepted triangles."""
    import numpy as np
    from core._native import require

    decode = require().binary_stl_points
    step = max(count // 100, 1)
    next_tick = 1
    limit = 3 * _BATCH_SIZE
    parts, buffered = [], 0
    with path.open("rb") as source:
        source.seek(_BINARY_HEADER_SIZE)
        index = 0
        while index < count:
            take = min(_BATCH_SIZE, count - index)
            if progress is not None:
                take = min(take, next_tick - index)
            size = take * _BINARY_TRIANGLE_SIZE
            data = source.read(size)
            points, bounds = decode(data, scale)
            if len(data) != size:
                raise ValueError("STL binary facet data is truncated")
            if bounds is not None:
                box.add(*bounds[0])
                box.add(*bounds[1])
            # Degenerate records do not consume space in a weld batch.
            # Preserve the old split even across progress callbacks.
            need = limit - buffered
            if len(points) >= need:
                yield np.concatenate([*parts, points[:need]]) if parts else points
                parts.clear()
                buffered = 0
                points = points[need:]
            if len(points):
                parts.append(points)
                buffered += len(points)
            index += take
            if progress is not None and index == next_tick:
                _tick(progress, 0.05 + 0.65 * index / count, "Reading file…")
                next_tick += step
    if parts:
        yield np.concatenate(parts) if len(parts) > 1 else parts[0]


def _ascii_stl(path: Path, scale: float, progress, file_size: int):
    state = "outside"
    vertices = []
    line_number = 0
    with path.open("r", encoding="utf-8-sig", errors="replace") as source:
        while True:
            line = source.readline()
            if not line:
                break
            line_number += 1
            parts = line.split()
            if not parts or parts[0].startswith("#"):
                continue
            keyword = parts[0].lower()
            if state == "outside":
                if keyword == "facet":
                    if (len(parts) != 5 or parts[1].lower() != "normal"):
                        raise ValueError(
                            f"Invalid STL facet normal on line {line_number}")
                    try:
                        normal = tuple(float(value) for value in parts[2:])
                    except ValueError as exc:
                        raise ValueError(
                            f"Invalid STL facet normal on line {line_number}") from exc
                    if not all(math.isfinite(value) for value in normal):
                        raise ValueError(
                            f"Non-finite STL facet normal on line {line_number}")
                    vertices = []
                    state = "outer"
                elif keyword not in ("solid", "endsolid"):
                    continue
            elif state == "outer":
                if len(parts) != 2 or keyword != "outer" or \
                        parts[1].lower() != "loop":
                    raise ValueError(
                        f"Expected 'outer loop' on STL line {line_number}")
                state = "vertices"
            elif state == "vertices":
                if keyword != "vertex" or len(parts) != 4:
                    raise ValueError(
                        f"Expected an STL vertex on line {line_number}")
                try:
                    point = _scaled_point(
                        (float(value) for value in parts[1:]), scale)
                except ValueError as exc:
                    raise ValueError(
                        f"Invalid STL vertex on line {line_number}: {exc}") from exc
                vertices.append(point)
                if len(vertices) == 3:
                    state = "endloop"
            elif state == "endloop":
                if keyword != "endloop" or len(parts) != 1:
                    raise ValueError(
                        f"Expected 'endloop' on STL line {line_number}")
                state = "endfacet"
            elif state == "endfacet":
                if keyword != "endfacet" or len(parts) != 1:
                    raise ValueError(
                        f"Expected 'endfacet' on STL line {line_number}")
                yield tuple(vertices)
                state = "outside"
            if line_number % 4096 == 0:
                fraction = min(source.tell() / max(file_size, 1), 1.0)
                _tick(progress, 0.05 + 0.65 * fraction, "Reading file…")
    if state != "outside":
        raise ValueError("STL ASCII facet is incomplete")


def load_stl(scene, path, progress=None, scale: float = 1.0,
             simplify_mode: str = "none"):
    """Add binary or ASCII STL geometry to ``scene``.

    STL has no unit declaration, so callers supply the metres-per-unit scale.
    ``simplify_mode`` is ``"none"``, ``"principal"`` (XY/XZ/YZ planes), or
    ``"all"`` (coplanar surfaces in any orientation); curved facets stay split.
    Small imports are merged into the editable loose mesh; larger imports are
    kept as a named reference group to avoid costly topology cleanup.
    Returns the survey offset the file was moved by (formats/recenter.py),
    or ``None``.
    """
    report: dict = {}
    target = parse_stl(path, progress=progress, scale=scale,
                       simplify_mode=simplify_mode, report=report)
    add_stl_mesh(scene, path, target)
    return report.get("offset")


def parse_stl(path, progress=None, scale: float = 1.0,
              simplify_mode: str = "none", report: dict | None = None):
    """Parse and prepare STL geometry without touching a scene.

    Safe to call from a worker thread; returned mesh insertion belongs on the
    UI thread via :func:`add_stl_mesh`. A file in survey coordinates is moved
    near the origin before its first vertex turns single precision; the
    offset lands in ``report["offset"]`` (``None`` when it was not moved).
    """
    import gc

    was_enabled = gc.isenabled()
    gc.disable()
    try:
        return _parse_stl_inner(Path(path), progress=progress, scale=scale,
                                simplify_mode=simplify_mode,
                                report=report)
    finally:
        if was_enabled:
            gc.enable()


def _parse_stl_inner(path: Path, progress=None, scale: float = 1.0,
                     simplify_mode: str = "none", report: dict | None = None):
    if not math.isfinite(scale) or scale <= 0:
        raise ValueError("STL unit scale must be a positive finite number")
    if simplify_mode not in ("none", "principal", "all"):
        raise ValueError("STL simplification mode must be none, principal, or all")
    _tick(progress, 0.02, "Reading file…")

    size = path.stat().st_size
    binary = False
    with path.open("rb") as source:
        header = source.read(_BINARY_HEADER_SIZE)
        if len(header) == _BINARY_HEADER_SIZE:
            (count,) = struct.unpack_from("<I", header, 80)
            expected_size = (_BINARY_HEADER_SIZE
                             + count * _BINARY_TRIANGLE_SIZE)
            binary = (size >= expected_size
                      and (size == expected_size
                           or header[:5].lower() != b"solid"))

    import numpy as np
    from core.mesh import Mesh
    from formats.recenter import Bounds
    target = Mesh()
    # The triangles wait in double precision until the whole file is
    # measured: a file in survey coordinates must move near the origin
    # BEFORE its first vertex turns single precision in the mesh.
    chunks: list = []
    box = Bounds()

    if binary:
        chunks.extend(_binary_chunks(path, count, scale, progress, box))
    else:
        batch = []

        def flush_batch():
            if not batch:
                return
            positions = np.asarray(batch, dtype=np.float64).reshape(-1, 3)
            box.add_array(positions)
            chunks.append(positions)
            batch.clear()

        for triangle in _ascii_stl(path, scale, progress, size):
            if _non_degenerate(triangle):
                batch.append(triangle)
                if len(batch) >= _BATCH_SIZE:
                    flush_batch()
        flush_batch()

    offset = box.offset()
    if report is not None:
        report["offset"] = offset
    shift = np.asarray(offset or (0.0, 0.0, 0.0), dtype=np.float64)
    for positions in chunks:
        count = len(positions) // 3
        target.add_faces_bulk(
            positions - shift if offset else positions,
            np.full(count, 3, dtype=np.int64),
            np.ones(count, dtype=np.int64))
    chunks.clear()

    if not target.faces:
        raise ValueError("STL file contains no usable triangles")

    from formats.dae import _MAX_FUSE_LOOPS
    if simplify_mode != "none":
        from formats.fuse import simplify_mesh

        _tick(progress, 0.75, "Merging flat surfaces…")
        simplify_mesh(
            target, principal_planes=simplify_mode == "principal")

    if len(target.faces) > _MAX_FUSE_LOOPS:
        _tick(progress, 1.0, "Done")
        return target

    from core.history import run_stitch
    from core.orient import orient_outward
    from core.topology import _key

    seed = {_key(point) for face in target.faces for point in face.vertices}
    new_faces = set(target.faces)
    _tick(progress, 0.85, "Joining triangles…")
    if simplify_mode != "none":
        orient_outward(target)
    else:
        run_stitch(target, seed, new_faces, coplanar_merge=True)
        orient_outward(target, only=new_faces)
    _tick(progress, 1.0, "Done")
    return target


def add_stl_mesh(scene, path, target) -> None:
    """Insert a prepared STL mesh into a scene (must run on the UI thread)."""
    from formats.dae import _MAX_FUSE_LOOPS

    if len(target.faces) > _MAX_FUSE_LOOPS:
        from core.group import Group
        scene.groups.append(Group(target, name=Path(path).stem))
    else:
        for face in target.faces:
            scene.mesh.add_face(face.vertices, face.holes)
    scene.version += 1


def save_stl(scene, path, unit: str = "m") -> None:
    """Write the scene as a binary STL to ``path``, its coordinates in
    ``unit`` (a key of ``STL_UNITS``). The model is in metres; a slicer reads
    an STL as millimetres, so a metre file came in 1000x too small (#513)."""
    import numpy as np

    from core._native import native, qt_hypot

    scale = 1.0 / STL_UNITS[unit]
    hypot = qt_hypot()
    # Collect packed coordinates before opening the destination. A malformed
    # face must not truncate an existing file, and the count goes first.
    batches = list(_triangle_batches(scene, hypot))
    with open(Path(path), "wb") as f:
        f.write("FORMO · 方墨 STL export".encode("utf-8").ljust(80, b"\x00"))  # 80-byte header
        f.write(struct.pack("<I", sum(map(len, batches))))
        for batch in batches:
            for start in range(0, len(batch), _BATCH_SIZE):
                points = batch[start:start + _BATCH_SIZE].astype(np.float32, copy=False)
                normals = None
                if hypot is None:
                    normals = np.asarray([
                        _normal(*(QVector3D(*p) for p in tri)).toTuple()
                        for tri in points.tolist()
                    ], dtype=np.float32)
                f.write(native.binary_facets(points, scale, hypot, normals))
