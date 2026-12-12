# SPDX-License-Identifier: GPL-3.0-or-later
"""Local survey terrain, contour lines and longitudinal profiles for Workbench."""
from __future__ import annotations

import math
from pathlib import Path
from uuid import uuid4

import numpy as np
from PySide6.QtGui import QVector3D

from core._native import require
from core.group import iter_placements, visible_placements
from core.history import (AddGeoPathCommand, AddGeoPointsCommand, Command,
                          CompoundCommand, DeleteGeoPathsCommand, InsertGroupCommand)
from core.terrain_build import points_terrain
from core.terrain_mesh import terrain_group
from formats.meshexport import export_triangles
from georef.geopath import GeoPath
from georef.photomesh import PhotoMesh, PhotoMeshSampler
from georef.points import GeoPoint, datum_for_rows, parse_points_csv, points_from_rows
from georef.profile import profile_to_csv, sample_profile

MAX_CSV = 2 * 1024 * 1024
KEY = "formo.terrain"
SCULPT = {"terrain_grid", "terrain_deform", "terrain_stamp", "terrain_drape",
          "terrain_height", "terrain_contours", "terrain_points"}
COMMANDS = {"terrain_settings", "terrain_use_selection", "terrain_profile_add", "terrain_profile_remove"} | SCULPT


def _entry(group):
    info = (group.ext or {}).get(KEY)
    return info if isinstance(info, dict) else None


def _terrain_groups(scene):
    # A placement can live below an open group, so index the tree independently
    # from visibility. Hidden terrain remains available in its inspector.
    from core.outliner import walk
    return {group.uid: group for group, _, _ in walk(scene.groups) if _entry(group) is not None}


def snapshot(doc):
    scene = doc.scene
    groups = _terrain_groups(scene)
    profiles = [{"id": route.uid, "name": route.name, "terrain_id": route.terrain_uid}
                for route in scene.geo_paths if isinstance(route.uid, str) and route.terrain_uid in groups]
    surfaces = []
    for group in groups.values():
        source = _entry(group)
        surfaces.append({"id": group.uid, "name": group.name,
                         "source": source.get("source", ""),
                         "points": source.get("points", 0),
                         "show_contours": bool(source.get("show_contours", True)),
                         "spacing": _read_spacing(source), "visible": scene.entity_visible(group)})
    datum = scene.georef
    return {"surfaces": surfaces, "profiles": profiles,
            "datum": {"zone": datum.zone, "northern": datum.northern} if datum is not None else None}


def _read_spacing(info):
    value = info.get("spacing", 1.0)
    return float(value) if type(value) in (int, float) and 0.001 <= value <= 1e6 else 1.0


def import_survey(scene, data, name, coordinates, zone, northern):
    safe_name = Path(name.replace("\\", "/")).name
    if not safe_name or len(safe_name) > 240:
        raise ValueError("Choose a named survey CSV file.")
    try:
        text = data.decode("utf-8-sig")
    except UnicodeDecodeError as exc:
        raise ValueError("The survey CSV must use UTF-8.") from exc
    rows = parse_points_csv(text)
    if any(not all(math.isfinite(row[k]) and abs(row[k]) <= 1e8
                   for k in ("east", "north", "z")) for row in rows):
        raise ValueError("Survey coordinates must be finite metre values.")
    datum = None
    if coordinates == "utm":
        if not 1 <= zone <= 60 or northern not in ("true", "false"):
            raise ValueError("Choose a UTM zone (1–60) and hemisphere.")
        north = northern == "true"
        if any(not 100000 <= row["east"] <= 900000 or not 0 <= row["north"] <= 10000000
               for row in rows):
            raise ValueError("Survey easting or northing is outside the UTM grid.")
        datum = scene.georef
        if datum is not None and (datum.zone != zone or datum.northern != north):
            raise ValueError("The survey uses a different UTM zone or hemisphere from this document.")
        new_datum = datum_for_rows(rows, zone, north) if datum is None else None
        datum = datum or new_datum
        points = points_from_rows(rows, datum)
    elif coordinates == "local":
        new_datum = None
        points = [GeoPoint(QVector3D(row["east"], row["north"], row["z"]),
                           name=row["name"], desc=row["desc"]) for row in rows]
    else:
        raise ValueError("Choose local metres or UTM coordinates.")
    vertices, triangles = points_terrain([point.position for point in points])
    group = terrain_group(vertices, triangles, name=Path(safe_name).stem or "Terrain")
    relief = max(p.z() for p in vertices) - min(p.z() for p in vertices)
    group.ext = {KEY: {"source": safe_name, "coordinates": coordinates,
                       "show_contours": True, "spacing": max(1.0, math.ceil(relief / 500)), "points": len(points),
                       "datum_alt": datum.alt if datum is not None else None}}
    return CompoundCommand([AddGeoPointsCommand(points, new_datum), InsertGroupCommand(group)])


class TerrainSettingsCommand(Command):
    keeps_paint = True
    keeps_groups = True

    def __init__(self, group, change):
        self.group = group
        self.change = change

    def do(self, scene):
        self.previous = self.group.ext
        self.group.ext = {**(self.previous or {}), KEY: {**(_entry(self.group) or {}), **self.change}}
        scene.version += 1

    def undo(self, scene):
        self.group.ext = self.previous
        scene.version += 1


def _group_for(scene, ident):
    group = _terrain_groups(scene).get(ident) if isinstance(ident, str) else None
    if group is None:
        raise ValueError("Choose a terrain surface in this document.")
    return group


def _route_for(scene, ident):
    route = next((path for path in scene.geo_paths if path.uid == ident), None) if ident else None
    if route is None:
        raise ValueError("Choose a longitudinal profile in this document.")
    return route


def _visible_triangles(scene, group):
    """Triangle soup in document coordinates, using the model's visible placements."""
    for root in scene.groups:
        if not scene.entity_visible(root):
            continue
        # The model may have nested or moved the terrain since it was tagged.
        visible = dict(visible_placements(scene, root))
        if group not in visible:
            continue
        for part, _ in iter_placements(group):
            if part not in visible:
                continue
            # The root-to-terrain matrix is already resolved by the viewport walk.
            matrix = visible[part]
            for face in part.mesh.faces:
                if not face.interior and scene.entity_visible(face):
                    for tri in export_triangles(face):
                        yield [p.toTuple() if matrix is None else matrix.map(p).toTuple() for p in tri]
        return


def _surface_data(doc, group):
    # Reuse a plan index while working with the same surface and contour
    # settings. Its version includes placement, history and visibility.
    scene = doc.scene
    version = scene.version
    if doc.terrain_cache[0] != version:
        doc.terrain_cache = version, {}
    data = doc.terrain_cache[1]
    if group.uid not in data:
        triangles = np.asarray(list(_visible_triangles(scene, group)), dtype=np.float64).reshape(-1, 3, 3)
        vertices = triangles.reshape(-1, 3)
        indices = np.arange(len(vertices), dtype=np.uint32).reshape(-1, 3)
        mesh = PhotoMesh(vertices, None, indices, [])
        altitude = _entry(group).get("datum_alt") or 0.0
        if type(altitude) not in (int, float) or not math.isfinite(altitude):
            altitude = 0.0
        sampler = PhotoMeshSampler(mesh, _AltitudeReference(altitude))
        data[group.uid] = triangles, sampler
    return data[group.uid]


class _AltitudeReference:
    """Survey TINs already cover their local geometry and fetch no tiles."""

    def __init__(self, altitude):
        self.alt = altitude

    def local_to_geodetic(self, point):
        return 0.0, 0.0, point.z() + self.alt


def contours(doc):
    scene = doc.scene
    groups = _terrain_groups(scene)
    result = []
    for group in groups.values():
        info = _entry(group)
        if not info.get("show_contours", True):
            continue
        triangles, _ = _surface_data(doc, group)
        if not len(triangles):
            continue
        low = float(triangles[:, :, 2].min())
        high = float(triangles[:, :, 2].max())
        spacing = _read_spacing(info)
        altitude = info.get("datum_alt") or 0.0
        if type(altitude) not in (int, float) or not math.isfinite(altitude):
            altitude = 0.0
        start = math.ceil((low + altitude) / spacing)
        end = math.floor((high + altitude) / spacing)
        for index in range(start, min(end + 1, start + 2001)):
            level = index * spacing - altitude
            if not low < level < high:
                continue
            _, (chords, _) = require().clip_section_triangles(triangles, [0., 0., 1., level], True)
            major = index % 5 == 0
            ink = [156, 147, 133] if major else [187, 178, 165]
            for chord in chords.tolist():
                if chord[0] != chord[1]:
                    result.append({"points": chord, "object": None, "ink": ink, "decorative": True})
    return result


def _next_name(scene, group):
    used = {path.name for path in scene.geo_paths if path.terrain_uid == group.uid}
    for index in range(26):
        symbol = chr(65 + index)
        name = f"{symbol}–{symbol}′"
        if name not in used:
            return name
    return f"Profile {len(used) + 1}"


def _sculpt(doc, args, point):
    """Resolve IDs in the active editing context, then run the Qt tool commands."""
    from types import SimpleNamespace
    from core.group import Group
    from core.mesh import Edge
    from core import terrain_mesh as tm
    from tools import terrain as tools

    def number(key, minimum=-1e6):
        n = args.get(key)
        if type(n) not in (int, float) or not minimum <= n <= 1e6:
            raise ValueError(f"Invalid terrain {key}.")
        return float(n)

    def build(data):
        vertices, triangles = data
        if not len(triangles):
            raise ValueError("Choose a non-degenerate terrain area.")
        group = terrain_group(vertices, triangles)
        extent = np.ptp([p.z() for p in vertices])
        group.ext = {KEY: {"source": "", "coordinates": "local", "points": len(vertices),
                           "show_contours": False, "spacing": max(1., math.ceil(extent / 500))}}
        return InsertGroupCommand(group)

    scene, op = doc.scene, args["op"]
    if op == "terrain_grid":
        return build(tm.grid_terrain(point(args.get("start"), "Start"), point(args.get("end"), "End"),
                                     number("cell", 0.001), number("relief", 0)))
    if op in {"terrain_drape", "terrain_points", "terrain_contours"}:
        ids = args.get("ids")
        chosen = doc._targets({"ids": ids})[0] if ids else []
        source = SimpleNamespace(selection=chosen, guides=scene.guides,
                                 entity_selectable=scene.entity_selectable)
        if op != "terrain_drape":
            tool = (tools.TerrainFromPointsTool() if op == "terrain_points"
                    else tools.TerrainFromContoursTool())
            tool.value = number("size", 0)
            items = tool.source(source)
            if not items:
                raise ValueError(tool.empty_hint())
            return build(tool.make(items))

    if op == "terrain_height":
        height = number("height")
        ident = args.get("id")
        for guide, key in doc.guide_ids.items():
            if (ident == key and tools._is_guide_point(guide) and scene.edit_group is None
                    and scene.entity_visible(guide) and scene.entity_selectable(guide)):
                return tm.SetGuideHeightCommand(guide, height)
        targets, _ = doc._targets({"id": ident})
        edge = targets[0]
        if not isinstance(edge, Edge) or edge.faces:
            raise ValueError("Choose a loose contour line or guide point.")
        return tm.SetHeightCommand(scene.mesh, tools.line_chain(scene.mesh, edge), height)

    target = doc._entity(args.get("target"))
    group = isinstance(target, Group)
    mesh, matrix = (target.mesh, target.xform) if group else (scene.mesh, None)
    if not mesh.faces:
        raise ValueError("Click the terrain itself, or enter its parent group first.")
    if op == "terrain_deform":
        return tm.DeformTerrainCommand(mesh, point(args.get("start"), "Brush center"),
                                       number("radius", 0.001), number("height"), matrix)
    if op == "terrain_stamp":
        footprint = doc._entity(args.get("footprint"))
        if not group or isinstance(footprint, Group):
            raise ValueError("Choose a loose footprint and a separate terrain group.")
        return tm.StampCommand(mesh, footprint.vertices, number("height"), number("slope", 0), matrix)
    segments = tools.TerrainDrapeTool.selected_segments(source, mesh)
    if not segments:
        raise ValueError("Select the edges to drape first.")
    return tm.DrapeCommand(mesh, segments, matrix)


def command(doc, args, point):
    scene = doc.scene
    op = args["op"]
    if op in SCULPT:
        return _sculpt(doc, args, point)
    if op == "terrain_profile_remove":
        return DeleteGeoPathsCommand([_route_for(scene, args.get("id"))])
    if op == "terrain_use_selection":
        from core.group import Group
        group = doc._entity(args.get("id"))
        if not isinstance(group, Group):
            raise ValueError("Select one group containing a terrain surface.")
        triangles = np.asarray(list(_visible_triangles(scene, group)))
        if not len(triangles):
            raise ValueError("The selected group has no visible terrain faces.")
        relief = float(np.ptp(triangles[:, :, 2]))
        return TerrainSettingsCommand(group, {"source": "", "coordinates": "local",
                                              "show_contours": True, "spacing": max(1.0, math.ceil(relief / 500))})
    group = _group_for(scene, args.get("terrain_id"))
    if op == "terrain_settings":
        change = {}
        if "spacing" in args:
            spacing = args["spacing"]
            if type(spacing) not in (int, float) or not 0.001 <= spacing <= 1e6:
                raise ValueError("Enter a contour interval between 0.001 m and 1,000,000 m.")
            triangles, _ = _surface_data(doc, group)
            if len(triangles) and float(np.ptp(triangles[:, :, 2])) / spacing > 2000:
                raise ValueError("Choose an interval that produces at most 2,000 contour levels.")
            change["spacing"] = spacing
        if "show_contours" in args:
            shown = args["show_contours"]
            if type(shown) is not bool:
                raise ValueError("Choose whether contours are shown.")
            change["show_contours"] = shown
        if not change:
            raise ValueError("Choose a contour setting.")
        return TerrainSettingsCommand(group, change)
    points = args.get("points")
    if not isinstance(points, list) or not 2 <= len(points) <= 100:
        raise ValueError("A profile needs at least two points on its route.")
    route = GeoPath([point(p, "Profile point") for p in points],
                    name=_next_name(scene, group), uid=uuid4().hex, terrain_uid=group.uid)
    profile, _ = _profile(doc, route, group)
    if not profile.elevations():
        raise ValueError("The profile route does not cross the visible terrain surface.")
    return AddGeoPathCommand(route)


def _profile(doc, route, group):
    _, sampler = _surface_data(doc, group)
    return sample_profile(route.profile_points(), sampler), sampler.datum.alt


def profile(doc, ident):
    route = _route_for(doc.scene, ident)
    group = _group_for(doc.scene, route.terrain_uid)
    profile, altitude = _profile(doc, route, group)
    return {"id": route.uid, "name": route.name, "length": profile.length,
            "complete": profile.complete, "survey": _entry(group).get("coordinates") == "utm",
            "samples": [{"station": sample.station, "elevation": sample.elevation,
                         "point": [sample.x, sample.y, sample.elevation - altitude]
                         if sample.elevation is not None else None}
                        for sample in profile.samples]}


def csv(doc, ident):
    route = _route_for(doc.scene, ident)
    group = _group_for(doc.scene, route.terrain_uid)
    profile, altitude = _profile(doc, route, group)
    survey = _entry(group).get("coordinates") == "utm"
    text = profile_to_csv(profile, "survey" if survey else "local", altitude if survey else None)
    return f"{route.name}.csv", text.encode("utf-8")
