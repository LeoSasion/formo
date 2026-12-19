# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Ahsan Mehmood (OpenSKP) — IngeTrazo plugin contribution.
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Model data shared by the workbench, bound MCP and model information view."""
from __future__ import annotations

import csv
import io
from pathlib import Path

from PySide6.QtGui import QVector3D

from core import bim


def _location(scene):
    """The model's geographic location as plain numbers, or None."""
    datum = getattr(scene, "georef", None)
    if datum is None:
        return None
    from georef.datum import utm_forward
    east, north = utm_forward(datum.lat, datum.lon, datum.zone)
    return {"lat": datum.lat, "lon": datum.lon, "alt": datum.alt,
            "zone": datum.zone, "northern": datum.northern,
            "east": east, "north": north,
            "north_deg": float(getattr(datum, "north", 0.0) or 0.0)}


def _location_anchored(scene) -> bool:
    """Whether the document holds things placed by its location — survey
    points, traced paths, a drone survey: moving or clearing the location
    from here would leave them behind, so the Terrain panel does that."""
    return bool(getattr(scene, "geo_points", None)
                or getattr(scene, "geo_paths", None)
                or getattr(scene, "photo_mesh", None) is not None)


def _bounds(native, placements):
    """Match Qt vertex mapping, including order and signs on equal coordinates.

    Signed axis permutations, shifts and axis scales have separable extrema.
    For a shear, rotation mixing axes or an uncertain zero use the mapped
    vertices themselves. A rotated local bounding box can overstate the part.
    """
    import numpy as np
    from core.group import _local_points

    cache = {}
    separable = {}
    pieces = []
    pending = []
    for mesh, transform, entries, _ in placements:
        if mesh not in cache:
            points = _local_points(mesh)
            if points is None:
                cache[mesh] = None
            elif not np.isfinite(points).all():
                cache[mesh] = points
            else:
                cache[mesh] = native.placement_bounds(points)
        local = cache[mesh]
        if local is None:
            continue
        if transform is None:
            pieces.append(local)
            continue
        basis = entries[:12]
        if basis not in separable:
            separable[basis] = all(sum(c != 0 for c in basis[k::4]) <= 1 for k in range(3))
        if separable[basis] and not isinstance(local, np.ndarray):
            pending.append((len(pieces), local, entries, mesh, transform))
            pieces.append(None)
        else:
            pieces.append([transform.map(v.position).toTuple() for v in mesh.vertices])
    if pending:
        boxes, valid = native.qt_world_boxes(
            np.asarray([p[1] for p in pending], dtype=np.float32).reshape(-1, 6),
            np.asarray([p[2] for p in pending], dtype=np.float32))
        if len(pending) == len(pieces) and valid.all():
            # All placements already occupy adjacent rows in traversal order.
            pieces = [boxes.reshape(-1, 3).astype(np.float64)]
        else:
            for (index, _, _, mesh, transform), row, ok in zip(pending, boxes, valid, strict=True):
                if ok:
                    pieces[index] = row.reshape(2, 3)
                else:
                    pieces[index] = [transform.map(v.position).toTuple() for v in mesh.vertices]
    if not pieces:
        lo = hi = (0., 0., 0.)
    elif len(pieces) == 1:
        lo, hi = native.placement_bounds(np.asarray(pieces[0], dtype=np.float64))
    else:
        lo, hi = native.placement_bounds(np.concatenate(pieces, dtype=np.float64))
    return {"min_x": lo[0], "max_x": hi[0], "min_y": lo[1], "max_y": hi[1],
            "min_z": lo[2], "max_z": hi[2], "width": hi[0]-lo[0],
            "depth": hi[1]-lo[1], "height": hi[2]-lo[2]}


def _face_rows(mesh, native):
    """Reuse the batched outer-ring measurements and calibrated Qt frame.

    A hole changes area but never the outer tangent plane. Keep the existing
    net-area measurement for those faces. Only called for painted meshes.
    """
    import numpy as np
    from core._native import qt_hypot
    from core.topology import _heal_geometry

    normals, gross, *_ = _heal_geometry(mesh.faces, keep_loops=False)
    net = gross.tolist()
    for index, face in enumerate(mesh.faces):
        if face.hole_loops:
            net[index] = bim.face_net_area(face)
    h = qt_hypot()
    axes = None
    if h is not None:
        _, _, u, v = native.qt_vector_probe(normals.astype(np.float32), h)
        axes = list(zip(u.tolist(), v.tolist(), strict=True))
    return net, axes


def collect_stats(scene) -> dict:
    """Read one model in tree order. All caches live for this report only."""
    from core import _native
    from core.group import iter_painted_placements
    from core.materials import effective_attrs, material_sig
    from core.triangulate import plane_axes

    native = _native.require()
    loose = scene.loose_mesh
    groups = scene.groups
    group_count = len(groups)
    instance_count = sum(1 for g in groups if g.is_component())
    placements = [(loose, None, None, None)]
    for group in groups:
        for part, matrix, paint in iter_painted_placements(group):
            entries = tuple(matrix.data()) if matrix is not None else None
            placements.append((part.mesh, matrix, entries, paint))

    # Grouping materials and computing net face areas are existing business
    # rules. The Rust reduction consumes ordered, unrounded contributions.
    colors, textures = {}, {}
    materials = []
    shapes, slots, areas, uses = [], [], [], []
    rows = {}
    measures = {}
    for mesh, matrix, entries, inherited in placements:
        # Qt still applies the tangent-plane factor on a nonzero translation.
        # Only identical linear parts and equivalent paint share a row.
        linear = entries[:12] if matrix is not None and not matrix.isIdentity() else None
        key = (mesh, linear, material_sig(inherited))
        if key not in rows:
            rows[key] = len(shapes)
            shapes.append([len(mesh.vertices), len(mesh.edges), *(len(f.loop) for f in mesh.faces)])
            indices, values = [], []
            packed = len(mesh.faces) >= 128 and all(f.loop for f in mesh.faces)
            for index, face in enumerate(mesh.faces):
                attrs = effective_attrs(face.attrs, inherited)
                name = attrs.get("mat")
                tex = attrs.get("texture")
                if tex and tex.get("path"):
                    table, identity = textures, (name, tex["path"])
                else:
                    color = attrs.get("color")
                    if color is None:
                        continue
                    table, identity = colors, (name, tuple(color))
                if identity not in table:
                    entry = ({"name": Path(identity[1]).stem} if table is textures
                             else {"rgb": identity[1]})
                    table[identity] = len(materials)
                    if name:
                        entry["mat"] = name
                    materials.append(entry)
                indices.append(table[identity])
                if packed:
                    if mesh not in measures:
                        measures[mesh] = _face_rows(mesh, native)
                    net, axes = measures[mesh]
                    area = net[index]
                else:
                    area, axes = bim.face_net_area(face), None
                if area and linear is not None:
                    if axes is None:
                        u, v = plane_axes(face.normal())
                    else:
                        u, v = (QVector3D(*p) for p in axes[index])
                    area *= QVector3D.crossProduct(matrix.mapVector(u), matrix.mapVector(v)).length()
                values.append(area)
            slots.append(indices)
            areas.append(values)
        uses.append(rows[key])

    geometry, face_counts, painted = native.model_totals(shapes, slots, areas, uses)
    for item, count, area in zip(materials, face_counts, painted, strict=True):
        item.update(faces=count, area=area)
    loose_verts, loose_edges = shapes[0][:2]
    loose_faces = len(shapes[0]) - 2
    vertices, edges, faces, tri_count = geometry
    group_verts = vertices - loose_verts
    group_edges = edges - loose_edges
    group_faces = faces - loose_faces
    bbox = _bounds(native, placements)

    # --- BIM objects — the same call behind the BIM tray and IFC export ----
    objects = [{"class": o["class"], "name": o["name"],
                "area": o["area"], "volume": o["volume"]}
               for o in bim.collect_objects(scene, memo={})]
    by_class: dict[str, int] = {}
    for o in objects:
        by_class[o["class"]] = by_class.get(o["class"], 0) + 1

    return {
        "loose_verts": loose_verts, "loose_edges": loose_edges,
        "loose_faces": loose_faces,
        "group_count": group_count,
        "instances": instance_count,
        "classic_groups": group_count - instance_count,
        "group_verts": group_verts, "group_edges": group_edges,
        "group_faces": group_faces,
        "total_verts": loose_verts + group_verts,
        "total_edges": loose_edges + group_edges,
        "total_faces": loose_faces + group_faces,
        "tri_count": tri_count,
        "bbox": bbox,
        "colors": [materials[k] for k in colors.values()],
        "textures": [materials[k] for k in textures.values()],
        "layers": [{"name": ly.name, "visible": ly.visible,
                    "locked": ly.locked} for ly in scene.layers],
        "bim_objects": objects,
        "bim_by_class": by_class,
        "dims_count": len(scene.dimensions),
        "text_count": len(scene.text_labels),
        "guides_count": len(scene.guides),
        "saved_views_count": len(scene.saved_views),
        "geo_paths_count": len(scene.geo_paths),
        "location": _location(scene),
        "style": dict(scene.dimension_style),
    }


def material_rows(stats: dict) -> list[dict]:
    """The materials-in-use table as rows, in the order the tab shows:
    named materials first, then by painted area, largest first.

    One row per entry of ``stats["textures"]`` / ``stats["colors"]``:
    ``label`` (the registry name, the texture's name, or ``rgb(r,g,b)``
    for an anonymous colour), ``faces``, ``area`` (raw square metres)
    and ``rgb`` (the colour's floats 0-1, or ``None`` for a texture).
    Shared by the table itself and :func:`materials_csv`, so the
    spreadsheet a user takes to a budget is the table they saw."""
    rows = []
    for m in stats["textures"]:
        rows.append({"label": m.get("mat") or m["name"],
                     "faces": m["faces"], "area": m["area"],
                     "rgb": None, "mat": m.get("mat")})
    for m in stats["colors"]:
        r, g, b = (int(round(c * 255)) for c in m["rgb"][:3])
        rows.append({"label": m.get("mat") or f"rgb({r},{g},{b})",
                     "faces": m["faces"], "area": m["area"],
                     "rgb": m["rgb"], "mat": m.get("mat")})
    rows.sort(key=lambda m: (0 if m.get("mat") else 1, -m["area"]))
    return rows


def materials_csv(stats: dict, *, rows=None) -> str:
    """The materials-in-use table as CSV — its spreadsheet form (#1277).

    The columns mirror the tab (material, faces, area); the area is the
    raw square-metre number, not the document-unit text the tab shows,
    so a spreadsheet can sum it straight into a budget. Names go through
    the csv module: a material called ``Paint, white`` must not split
    into two columns."""
    out = io.StringIO()
    writer = csv.writer(out, lineterminator="\n")
    writer.writerow(["material", "faces", "area_m2"])
    for m in (material_rows(stats) if rows is None else rows):
        writer.writerow([m["label"], m["faces"], f"{m['area']:.4f}"])
    return out.getvalue()
