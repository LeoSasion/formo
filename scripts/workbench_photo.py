# SPDX-License-Identifier: GPL-3.0-or-later
"""Workbench access to the same FORMO photo fit and SavedView commands as Qt."""
from __future__ import annotations

from functools import lru_cache
from pathlib import Path
import re
import struct
import tempfile
from uuid import uuid4

from PySide6.QtCore import QByteArray, QBuffer, QIODevice, QSize, Qt
from PySide6.QtGui import QImageReader

from core import photo_match, units
from core.camera import OrbitCamera
from core.history import AddSceneCommand
from core.saved_views import PhotoCalibrationCommand, SavedView

MAX_UPLOAD = 32 * 1024 * 1024
MAX_PIXELS = 54_000_000
VISIBLE_IMAGE_SIDE = 1920
PHOTO_SUFFIXES = {".jpeg", ".jpg", ".png", ".tif", ".tiff", ".bmp", ".webp"}
_CACHE_PREFIX = re.compile(r"^(?:[a-f0-9]{16}-)+")


def calibration_key(pm):
    """Only the numeric inputs to a saved photo's camera fit.

    Workbench snapshots may outlive in-place changes to individual control
    points. Preserve signs of zero. A user-defined numeric object or iterable
    must be read by the solver itself and cannot safely be memoized.
    """
    if (type(pm) is not photo_match.PhotoMatch or type(pm.width_px) is not int
            or type(pm.height_px) is not int or type(pm.use_exif_focal) is not bool):
        return None
    pair = (tuple, list)
    for lines in (pm.x_lines, pm.y_lines):
        if type(lines) not in pair or len(lines) != 2:
            return None
    lines = (*pm.x_lines, *pm.y_lines)
    for line in lines:
        if type(line) not in pair or len(line) != 2:
            return None
    points = (*lines[0], *lines[1], *lines[2], *lines[3], pm.origin, pm.scale_point)
    focal = pm.exif_focal_35 if pm.use_exif_focal and pm.exif_focal_35 is not None else 0.
    values = []
    for point in points:
        if type(point) not in pair or len(point) != 2:
            return None
        values.extend(point)
    values.extend((pm.scale_length, focal))
    numeric = (float, int)
    for value in values:
        if type(value) not in numeric:
            return None
    try:
        return pm.width_px, pm.height_px, struct.pack("=22d", *values)
    except (OverflowError, struct.error):
        return None


def photo_name(pm):
    path = pm.path
    if type(path) is str:
        return _photo_name(path)
    return _photo_name.__wrapped__(path)


@lru_cache(maxsize=256)
def _photo_name(path):
    return _CACHE_PREFIX.sub("", Path(path).name) or "Photo"


def info(pm):
    return dict(name=photo_name(pm), aspect=pm.aspect, show_model=pm.show_model,
                front=pm.photo_front, opacity=pm.photo_opacity)


def camera_state(pm, *, snap=False):
    camera = OrbitCamera()
    solved = photo_match.solve_match(pm, snap=snap)
    photo_match.apply_to_camera(solved, pm.aspect, camera,
                                max(pm.width_px, pm.aspect), max(pm.height_px, 1))
    fitted = {
        "target": list(camera.target.toTuple()), "distance": camera.distance,
        "yaw": camera.yaw, "pitch": camera.pitch, "fov_deg": camera.fov_deg,
        "perspective": True, "roll_deg": camera.roll_deg, "frame_aspect": pm.aspect,
    }
    return camera, fitted


def _point(raw):
    if (not isinstance(raw, list) or len(raw) != 2
            or any(type(coord) not in (int, float) or not -2 <= coord <= 3 for coord in raw)):
        raise ValueError("Choose a point on or near the photo.")
    return [float(v) for v in raw]


@lru_cache(maxsize=4)
def preview_png(path):
    reader = QImageReader(path)
    size = reader.size()
    if size.width() <= 0 or size.height() <= 0:
        raise ValueError("The embedded photo could not be read.")
    if max(size.width(), size.height()) > VISIBLE_IMAGE_SIDE:
        size.scale(QSize(VISIBLE_IMAGE_SIDE, VISIBLE_IMAGE_SIDE), Qt.AspectRatioMode.KeepAspectRatio)
        reader.setScaledSize(size)
    image = reader.read()
    if image.isNull():
        raise ValueError("The embedded photo could not be read.")
    data = QByteArray()
    buffer = QBuffer(data)
    buffer.open(QIODevice.OpenModeFlag.WriteOnly)
    if not image.save(buffer, "PNG"):
        raise ValueError("The photo preview could not be decoded.")
    return bytes(data)


class Photos:
    def __init__(self):
        self._draft = None

    def select(self, name, bytes_, scene):
        name = str(name).replace("\\", "/").rsplit("/", 1)[-1]
        ext = Path(name).suffix.lower()
        if ext not in PHOTO_SUFFIXES or len(name) > 220:
            raise ValueError("Choose a JPG, PNG, TIFF, BMP or WebP photo.")
        with tempfile.TemporaryDirectory(prefix="formo-photo-") as folder:
            source = Path(folder) / name
            source.write_bytes(bytes_)
            reader = QImageReader(str(source))
            size = reader.size()
            del reader  # Qt keeps the source file open until its reader dies on Windows.
            if size.width() <= 0 or size.height() <= 0 or size.width() * size.height() > MAX_PIXELS:
                raise ValueError("Could not read the photo or the photo is too large.")
            try:
                pm = photo_match.load_photo(str(source))
            except OSError as error:
                raise ValueError("Could not open that photo.") from error
        ident = uuid4().hex
        self._draft = (ident, pm)
        return _wire(pm.copy(), ident, None, scene, snap=True)

    def _find(self, doc, asset=None, view=None):
        if view is not None:
            found = doc._view(view)
            if found.photo is None:
                raise ValueError("Choose a scene with a matched photo.")
            return found.photo, found
        draft = self._draft
        if draft is None or draft[0] != asset:
            raise ValueError("Choose a photo first.")
        return draft[1], None

    def load(self, doc, asset=None, view=None):
        original, _ = self._find(doc, asset, view)
        return _wire(original.copy(), asset, view, doc.scene)

    def image(self, doc, asset=None, view=None):
        original, _ = self._find(doc, asset, view)
        return preview_png(original.path)

    def _settings(self, doc, data):
        if not isinstance(data, dict):
            raise ValueError("Expected photo calibration options.")
        original, view = self._find(doc, data.get("asset"), data.get("view"))
        pm = original.copy()
        patch = data.get("state")
        if not isinstance(patch, dict):
            raise ValueError("Expected photo reference lines.")
        for key in ("x_lines", "y_lines"):
            raw = patch.get(key)
            if not isinstance(raw, list) or len(raw) != 2 or any(
                    not isinstance(line, list) or len(line) != 2 for line in raw):
                raise ValueError("Two lines are required for each vanishing point.")
            setattr(pm, key, [[_point(point) for point in line] for line in raw])
        pm.origin = _point(patch.get("origin"))
        pm.scale_point = _point(patch.get("scale_point"))
        length = patch.get("scale_length")
        if type(length) not in (int, float) or not 0 < length <= 1e7:
            raise ValueError("Enter a positive reference length.")
        pm.scale_length = float(length)
        for key in ("photo_front", "show_model", "use_exif_focal"):
            value = patch.get(key)
            if not isinstance(value, bool):
                raise ValueError("Choose a valid photo display option.")
            setattr(pm, key, value)
        pm.use_exif_focal = bool(pm.use_exif_focal and pm.exif_focal_35)
        opacity = patch.get("photo_opacity")
        if type(opacity) not in (int, float) or not 0.05 <= opacity <= 1:
            raise ValueError("Choose a photo opacity between 5% and 100%.")
        pm.photo_opacity = float(opacity)
        preset = data.get("preset")
        if preset is not None:
            if not isinstance(preset, str) or preset not in photo_match.PRESETS:
                raise ValueError("Choose an existing reference-line preset.")
            pm.reset_lines(preset)
        ref_text = data.get("reference")
        if ref_text is not None:
            if not isinstance(ref_text, str) or len(ref_text) > 150:
                raise ValueError("Enter a reference length.")
            settings = units.model_units_of(doc.scene)
            measurement = units.parse(ref_text, "length", unit=settings["length"])
            if measurement.value is None or not 0 < measurement.value <= 1e7:
                raise ValueError("Enter a positive reference length.")
            pm.scale_length = measurement.value
        return pm, view

    def solve(self, doc, data):
        pm, _ = self._settings(doc, data)
        return _wire(pm, data.get("asset"), data.get("view"), doc.scene,
                     snap=data.get("snap") is True or data.get("preset") is not None)

    def save(self, doc, data):
        pm, existing = self._settings(doc, data)
        camera, _ = camera_state(pm)
        scene = doc.scene
        new_view = SavedView.capture(existing.name if existing is not None else photo_name(pm),
                                     scene, camera)
        if existing is not None:
            doc._execute(PhotoCalibrationCommand(existing, existing.photo.to_dict(), pm.to_dict(),
                                                 existing.camera_state(), new_view.camera_state()))
            doc.current_view = existing
            return
        taken = {view.name for view in scene.saved_views}
        base = Path(photo_name(pm)).stem or "Photo"
        name = next(n for n in (base, *(f"{base} {i}" for i in range(2, len(taken) + 2))) if n not in taken)
        new_view.name = name
        new_view.photo = pm
        doc._execute(AddSceneCommand(new_view))
        doc.current_view = new_view


def _wire(pm, asset, view, scene, *, snap=False):
    try:
        _, fitted = camera_state(pm, snap=snap)
    except photo_match.CalibrationError as problem:
        fitted = None
        error = {"key": problem.key, "message": str(problem)}
    else:
        error = None
    return {
        "asset": asset, "view": view, "photo": info(pm),
        "state": {
            "x_lines": pm.x_lines, "y_lines": pm.y_lines, "origin": pm.origin,
            "scale_point": pm.scale_point, "scale_length": pm.scale_length,
            "show_model": pm.show_model, "photo_front": pm.photo_front,
            "photo_opacity": pm.photo_opacity, "use_exif_focal": pm.use_exif_focal,
        },
        "reference": units.fmt_len_with(pm.scale_length, units.model_units_of(scene)),
        "exif_focal": pm.exif_focal_35, "camera": fitted, "error": error,
    }
