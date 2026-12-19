# SPDX-License-Identifier: GPL-3.0-or-later
"""Project location, map selection and surveyed markup for the desktop workbench."""
from concurrent.futures import ThreadPoolExecutor
from functools import lru_cache
import math
from threading import Lock
from time import monotonic
from urllib.error import URLError
from urllib.request import Request, urlopen
from uuid import uuid4

from PySide6.QtCore import QByteArray, QBuffer, QIODevice, QPointF
from PySide6.QtGui import QColor, QImage, QPainter, QVector3D

from core.history import (AddGeoPathCommand, AddGeoPointsCommand, Command, CompoundCommand,
                          MoveGeoPathNodeCommand, SetLocationCommand)
from core.sun import DEFAULT_LAT, DEFAULT_LON, scene_north_deg
from core.version import USER_AGENT
from georef.datum import SceneDatum, utm_inverse
from georef.geocode import geocode_url, parse_places
from georef.geopath import GeoPath
from georef.points import GeoPoint
from georef.tiles import DEFAULT_SOURCE_ID, PRESETS, TileCache, TileLayer, default_cache_dir, deg2num


COMMANDS = {"site_location", "site_point", "site_path", "site_path_move"}
MAP_SIZE = (512, 320)
_TILE_CACHE_LOCK = Lock()
_SEARCH_LOCK = Lock()
_last_search = -math.inf


def _number(value, low, high, name):
    if type(value) not in (int, float) or not low <= value <= high:
        raise ValueError(f"{name} must be between {low:g} and {high:g}.")
    return float(value)


def _values(value, ranges):
    if not isinstance(value, list) or len(value) != len(ranges):
        raise ValueError("Enter complete site coordinates.")
    return [_number(val, *bounds) for val, bounds in zip(value, ranges)]


def _latlon(value):
    return _values(value, [(-85, 85, "Latitude"), (-180, 180, "Longitude")])


def _reference(lat, lon, alt=0, north=0):
    return SceneDatum(lat, lon, alt=alt, north=north)


def _coordinates(scene, spec):
    """Validate one survey input. Only previews need a new UTM anchor."""
    if not isinstance(spec, dict):
        raise ValueError("Enter site coordinates.")
    mode = spec.get("mode")
    values = spec.get("values")
    datum = scene.georef
    position = None
    altitude = None
    if mode == "local":
        position = QVector3D(*_values(values, [(-1e8, 1e8, "X"), (-1e8, 1e8, "Y"), (-1e8, 1e8, "Z")]))
        if datum is None:
            return position, None, None, None
        lat, lon, altitude = (datum.lat, datum.lon, datum.alt + position.z()) if not position.x() and not position.y() else datum.local_to_geodetic(position)
        lat, lon = _latlon([lat, lon])
    elif mode == "utm":
        if type(spec.get("zone")) is not int or type(spec.get("northern")) is not bool:
            raise ValueError("Choose a UTM zone and hemisphere.")
        zone = int(_number(spec["zone"], 1, 60, "UTM zone"))
        east, north = _values(values, [(100000, 900000, "Easting"), (0, 1e7, "Northing")])
        lat, lon = _latlon(list(utm_inverse(east, north, zone, spec["northern"])))
        if datum is not None and (zone, spec["northern"]) == (datum.zone, datum.northern):
            position = datum.utm_to_local(east, north, datum.alt if spec.get("altitude") is None
                                          else _number(spec["altitude"], -1e5, 1e5, "Altitude"))
    elif mode == "wgs84":
        lat, lon = _latlon(values)
    else:
        raise ValueError("Choose local metres, WGS 84 or UTM.")
    if altitude is None:
        altitude = (datum.alt if datum is not None else 0.0) if spec.get("altitude") is None else _number(spec["altitude"], -1e5, 1e5, "Altitude")
    if position is None and datum is not None:
        position = datum.geodetic_to_local(lat, lon, altitude)
    return position, lat, lon, altitude


def convert(scene, spec):
    position, lat, lon, altitude = _coordinates(scene, spec)
    if lat is None:
        return {"local": position.toTuple()}
    here = _reference(lat, lon, altitude)
    easting, northing, _ = here.local_to_utm(QVector3D())
    return {"lat": lat, "lon": lon, "altitude": altitude, "zone": here.zone, "northern": here.northern,
            "easting": easting, "northing": northing,
            "local": position.toTuple() if position is not None else None}


def snapshot(scene):
    datum, tile_layer = scene.georef, scene.tile_layer
    origin = None
    if datum is not None:
        east, north, altitude = datum.local_to_utm(QVector3D())
        origin = {"lat": datum.lat, "lon": datum.lon, "zone": datum.zone, "northern": datum.northern,
                  "easting": east, "northing": north, "altitude": altitude, "local": [0, 0, 0]}
    return {"default": [DEFAULT_LAT, DEFAULT_LON],
            "origin": origin,
            "capture": {"source": tile_layer.source.id, "zoom": tile_layer.zoom,
                        "patches": tile_layer.patches} if tile_layer else None,
            "points": len(scene.geo_points), "paths": sum(not path.terrain_uid for path in scene.geo_paths)}


def overlays(scene):
    from scripts.workbench_terrain import _entry, _terrain_groups
    elevations = {}
    for ident, group in _terrain_groups(scene).items():
        if scene.entity_visible(group):
            offset = _entry(group).get("datum_alt") or 0.0
            if type(offset) in (int, float) and math.isfinite(offset):
                elevations[ident] = offset
    return {"elevations": elevations,
            "points": [point.to_dict() for point in scene.geo_points if scene.entity_visible(point)],
            "paths": [{"points": [point.toTuple() for point in path.points], "closed": path.closed,
                       "name": path.name} for path in scene.geo_paths if path.terrain_uid is None]}


class CaptureMapCommand(Command):
    keeps_paint = True
    keeps_groups = True

    def __init__(self, layer):
        self.layer = layer

    def do(self, scene):
        self.before = scene.tile_layer
        scene.tile_layer = self.layer
        scene.version += 1

    def undo(self, scene):
        scene.tile_layer = self.before
        scene.version += 1


def _source(args):
    key = args.get("source", DEFAULT_SOURCE_ID)
    source = PRESETS.get(key) if isinstance(key, str) else None
    if source is None:
        raise ValueError("Choose a built-in map source.")
    return source


def _capture(args, datum):
    corners = args.get("bounds")
    if not isinstance(corners, list) or len(corners) != 2:
        raise ValueError("Draw a map rectangle before capturing it.")
    a, b = [_latlon(corner) for corner in corners]
    west, east = sorted([a[1], b[1]])
    south, north = sorted([a[0], b[0]])
    points = [datum.geodetic_to_local(lat, lon) for lat in (south, north) for lon in (west, east)]
    min_x, max_x = min(p.x() for p in points), max(p.x() for p in points)
    min_y, max_y = min(p.y() for p in points), max(p.y() for p in points)
    width, length = max_x - min_x, max_y - min_y
    if min(width, length) < 1.0 or max(width, length) > 100000:
        raise ValueError("Choose a capture area between 1 metre and 100 kilometres per side.")
    source = _source(args)
    zoom = int(_number(args.get("zoom", 16), 0, source.max_zoom, "Map zoom"))
    layer = TileLayer(source, zoom)
    layer.set_rectangle(width, length, (min_x + max_x) / 2.0, (min_y + max_y) / 2.0)
    layer.cap_detail(datum, max_tiles=500)
    return layer


def _enough_points(points, closed):
    # Count after conversion to local float32, including the Z component.
    required = 3 if closed else 2
    seen = set()
    for p in points:
        seen.add(p.toTuple())
        if len(seen) == required:
            return True
    return False


def command(doc, args):
    scene = doc.scene
    op = args["op"]
    if op == "site_path_move":
        # Match the order of site-overlays at this revision, including legacy
        # paths without a uid. Terrain profiles belong to a separate tool.
        paths = [path for path in scene.geo_paths if path.terrain_uid is None]
        index, node = args.get("path"), args.get("node")
        if type(index) is not int or not 0 <= index < len(paths):
            raise ValueError("Choose a geographic path.")
        path = paths[index]
        if type(node) is not int or not 0 <= node < len(path.points):
            raise ValueError("Choose a path node.")
        x, y = _values(args.get("xy"), [(-1e8, 1e8, "X"), (-1e8, 1e8, "Y")])
        target = QVector3D(x, y, path.points[node].z())
        if target != path.points[node]:
            points = (target if i == node else p for i, p in enumerate(path.points))
            if not _enough_points(points, path.closed):
                raise ValueError("Keep distinct path points.")
            doc._execute(MoveGeoPathNodeCommand(path, node, target))
        return
    if op == "site_location":
        result = convert(scene, args.get("position"))
        if "lat" not in result:
            raise ValueError("Choose WGS 84 or UTM to set the first project location.")
        lat, lon = result["lat"], result["lon"]
        old = scene.georef
        changed = old is None or abs(lat - old.lat) > 1e-8 or abs(lon - old.lon) > 1e-8
        if changed and old is not None and args.get("move_existing") is not True:
            raise ValueError("Confirm moving the project origin. Model coordinates stay unchanged.")
        commands = [SetLocationCommand(lat, lon)] if changed else []
        if args.get("capture") is not None:
            reference = _reference(lat, lon, old.alt if old else 0, scene_north_deg(scene))
            commands.append(CaptureMapCommand(_capture(args["capture"], reference)))
        if commands:
            doc._execute(CompoundCommand(commands))
        return
    specs = [args.get("position")] if op == "site_point" else args.get("points")
    if not isinstance(specs, list) or not 1 <= len(specs) <= 1000:
        raise ValueError("Enter surveyed coordinates.")
    points = [_coordinates(scene, spec)[0] for spec in specs]
    if any(position is None for position in points):
        raise ValueError("Set a project location before adding geographic points.")
    name = args.get("name", "")
    if not isinstance(name, str) or len(name) > 120:
        raise ValueError("Enter a name up to 120 characters.")
    if op == "site_point":
        doc._execute(AddGeoPointsCommand([GeoPoint(points[0], name.strip())]))
    else:
        closed = args.get("closed", False)
        if type(closed) is not bool or not _enough_points(points, closed):
            raise ValueError("Choose two distinct path points, or three for a closed boundary.")
        doc._execute(AddGeoPathCommand(GeoPath(points, closed=closed, name=name.strip(), uid=uuid4().hex)))


def _request(url, limit):
    try:
        with urlopen(Request(url, headers={"User-Agent": USER_AGENT}), timeout=5) as response:
            data = response.read(limit + 1)
    except (URLError, OSError) as error:
        raise ValueError("The map provider could not be reached.") from error
    if len(data) > limit:
        raise ValueError("The map provider returned an oversized response.")
    return data


@lru_cache(maxsize=128)
def _search(query):
    global _last_search
    with _SEARCH_LOCK:
        now = monotonic()
        if now - _last_search < 1:
            raise ValueError("Wait a moment before searching again.")
        _last_search = now
    return tuple(parse_places(_request(geocode_url(query), 512 * 1024)))


def search(args):
    query = args.get("query") if isinstance(args, dict) else None
    if not isinstance(query, str) or not 1 <= len(query.strip()) <= 150:
        raise ValueError("Enter a place name up to 150 characters.")
    return [{"name": place.name, "lat": place.lat, "lon": place.lon}
            for place in _search(query.strip()) if -85 <= place.lat <= 85 and -180 <= place.lon <= 180]


def _tile(cache, source, x, y, zoom):
    with _TILE_CACHE_LOCK:
        data = cache.get(source.id, x, y, zoom)
    image = QImage.fromData(data) if data else QImage()
    if image.isNull():
        try:
            data = _request(source.url(x, y, zoom), 2 * 1024 * 1024)
        except ValueError:
            return None
        image = QImage.fromData(data)
        if image.isNull():
            return None
        with _TILE_CACHE_LOCK:
            cache.put(source.id, x, y, zoom, data)
    return image


def preview(scene, args):
    if not isinstance(args, dict):
        raise ValueError("Choose a map location.")
    position = convert(scene, args.get("position"))
    if "lat" not in position:
        raise ValueError("Set a geographic location before previewing local coordinates.")
    source = _source(args)
    zoom = int(_number(args.get("zoom", 16), 0, source.max_zoom, "Map zoom"))
    tx, ty = deg2num(position["lat"], position["lon"], zoom)
    width, height = MAP_SIZE
    x0, y0 = tx - width / 512, ty - height / 512
    n = 1 << zoom
    cells = [(x, y) for x in range(math.floor(x0), math.ceil(x0 + width / 256))
             for y in range(math.floor(y0), math.ceil(y0 + height / 256)) if 0 <= y < n]
    cache = TileCache(default_cache_dir())
    with ThreadPoolExecutor(max_workers=4) as pool:
        images = list(pool.map(lambda cell: _tile(cache, source, cell[0] % n, cell[1], zoom), cells))
    image = QImage(width, height, QImage.Format.Format_RGB32)
    image.fill(QColor(230, 234, 235))
    painter = QPainter(image)
    for (x, y), tile in zip(cells, images):
        if tile is not None:
            painter.drawImage(QPointF((x - x0) * 256, (y - y0) * 256), tile)
    painter.end()
    output = QByteArray()
    buffer = QBuffer(output)
    if not buffer.open(QIODevice.OpenModeFlag.WriteOnly) or not image.save(buffer, "PNG"):
        raise ValueError("The map preview could not be encoded.")
    from base64 import b64encode
    return {"png": b64encode(bytes(output)).decode("ascii"), "tiles": [x0, y0, width / 256, height / 256],
            "zoom": zoom, "source": source.id, "attribution": source.attribution,
            "coordinate": position, "missing": sum(tile is None for tile in images)}
