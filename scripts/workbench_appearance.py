# SPDX-License-Identifier: GPL-3.0-or-later
"""Canonical FORMO display settings for the shared workbench viewport."""
from base64 import b64decode, b64encode
from copy import copy
from dataclasses import replace
from datetime import date
from functools import lru_cache
from hashlib import sha256
from pathlib import Path

from PySide6.QtCore import QByteArray, QBuffer, QIODevice, QSettings, QSize, Qt
from PySide6.QtGui import QImageReader

from core.history import Command
from core.modeling_style import MODELING_COLORS, VISIBILITY, modeling_color, set_modeling_visibility
from core.style import (BUILTIN_STYLES, EDGE_EXTENSION_RANGE, EDGE_LENGTH_RANGE,
                        EDGE_WIDTH_RANGE, ENDPOINT_TYPES, FACE_MODES, FOG_DISTANCE_RANGE,
                        FOG_THICKNESS_RANGE, PROFILE_CAPS, XRAY_OPACITY_RANGE, Style,
                        base_face_mode, builtin_names, delete_user_style,
                        effective_back_color, ground_enabled, save_user_style,
                        style_by_name, user_styles, xray_enabled)
from core.style_mix import STYLE_CATEGORIES, mix_style_category
from core.sun import ShadowSettings, scene_sun_direction
from core.watermark import Watermark
from views.viewport._support import (effective_fog_color, fog_backdrop,
                                     fog_depth_range, fog_sky_colors)


_EDGE_FLAGS = ("edges", "profiles", "depth_cue", "extensions", "endpoints")
_EDGE_BOUNDS = {"profile_width": EDGE_WIDTH_RANGE, "depth_cue_width": EDGE_WIDTH_RANGE,
                "extension_length": EDGE_EXTENSION_RANGE, "endpoint_length": EDGE_LENGTH_RANGE,
                "endpoint_size": EDGE_LENGTH_RANGE}
_EDGE_CHOICES = {"profile_cap": PROFILE_CAPS, "endpoint_type": ENDPOINT_TYPES}
_EDGE_FIELDS = (*_EDGE_FLAGS, *_EDGE_BOUNDS, *_EDGE_CHOICES)
_STYLE_FLAGS = ("ground_grid", "sky", "ground", "xray", "material_transparency")
_STYLE_COLORS = ("background", "front_color", "back_color", "edge_color", "sky_color",
                 "horizon_color", "ground_color")
_FOG_FIELDS = {"enabled": "fog_enabled", "distance": "fog_distance",
               "thickness": "fog_thickness", "color": "fog_color",
               "use_background": "fog_use_background"}
_DEFAULT = Style()
_LEGACY = Style(background=(244 / 255, 244 / 255, 242 / 255),
                front_color=(0.94, 0.93, 0.90), edge_color=(0.39, 0.37, 0.34),
                ground_grid=True, sky=False, ground=False)
_DEFAULT_RAW = _DEFAULT.to_dict()
_VISIBLE_FIELDS = {"name", "face_mode", "xray_opacity", "modeling_visibility", *_EDGE_FIELDS,
                   *_STYLE_FLAGS, *_STYLE_COLORS,
                   "watermarks", "watermarks_visible", *_FOG_FIELDS.values()}
COMMANDS = {"style_apply", "style_mix", "appearance_set", "watermark_update",
            "watermark_delete", "watermark_move", "modeling_aids"}
MAX_WATERMARK_UPLOAD = 32 * 1024 * 1024
_MAX_WATERMARK_PIXELS = 54_000_000
_WATERMARK_RENDER_EDGE = 4096


def _drawable(style):
    raw = style.to_dict()
    return set(style.modeling_visibility) <= {"show_axes"} and all(raw.get(key) == _DEFAULT_RAW.get(key)
               for key in (raw.keys() | _DEFAULT_RAW.keys()) - _VISIBLE_FIELDS)


def catalog(settings):
    """The Qt defaults and existing saved styles with workbench-supported settings."""
    return [{"name": style.name, "collection": collection,
             **_style_values(style, style.modeling_visibility.get("show_axes")),
             **_watermark_values(style)}
            for collection, styles in (("builtin", BUILTIN_STYLES), ("user", user_styles(settings)))
            for style in styles if _drawable(style)]


def _style_values(style, axes, scene=None):
    values = {key: getattr(style, key) for key in (*_EDGE_FIELDS, *_STYLE_FLAGS, *_STYLE_COLORS)}
    values.update(face_mode=base_face_mode(style), xray=xray_enabled(style),
                  xray_opacity=style.xray_opacity, ground=ground_enabled(style),
                  back_color=effective_back_color(style, scene),
                  back_color_auto=style.back_color is None,
                  horizon_color_effective=style.horizon_color or style.background)
    if axes is not None:
        values["axes"] = axes
    return values


@lru_cache(maxsize=64)
def _image_key(embedded):
    return sha256(embedded.encode()).hexdigest()


def _watermark_values(style):
    entries = []
    for mark in style.watermarks:
        entry = mark.to_dict()
        entry["image_key"] = _image_key(entry.pop("image"))
        entry["create_mask"] = mark.create_mask
        entries.append(entry)
    return {"watermarks": entries, "watermarks_visible": style.watermarks_visible}


def _png(image):
    buffer = QBuffer()
    if (image.isNull() or not buffer.open(QIODevice.OpenModeFlag.WriteOnly)
            or not image.save(buffer, "PNG")):
        raise ValueError("The watermark image could not be read.")
    return bytes(buffer.data())


def _scaled_png(reader, maximum):
    size = reader.size()
    if size.isEmpty():
        raise ValueError("The watermark image could not be read.")
    if size.width() > maximum.width() or size.height() > maximum.height():
        size = size.scaled(maximum, Qt.AspectRatioMode.KeepAspectRatio)
        reader.setScaledSize(QSize(max(size.width(), 1), max(size.height(), 1)))
    return _png(reader.read())


def _image_device(data):
    device = QBuffer()
    device.setData(QByteArray(data))
    device.open(QIODevice.OpenModeFlag.ReadOnly)
    return device


@lru_cache(maxsize=24)
def _render_image(embedded):
    try:
        device = _image_device(b64decode(embedded, validate=True))
        reader = QImageReader(device, QByteArray(b"png"))
        size = reader.size()
        if size.isEmpty():
            return None
        if max(size.width(), size.height()) <= _WATERMARK_RENDER_EDGE:
            return embedded
        maximum = QSize(_WATERMARK_RENDER_EDGE, _WATERMARK_RENDER_EDGE)
        return b64encode(_scaled_png(reader, maximum)).decode("ascii")
    except ValueError:
        return None


def render_watermarks(style):
    """Active layers in stack order, with each image confined to the render payload."""
    if not style.watermarks_visible:
        return {}
    entries = [{**mark.to_dict(), "image": image}
               for mark in style.watermarks if mark.visible and mark.opacity > 0
               if (image := _render_image(mark.image)) is not None]
    return {"watermarks": entries, "watermark_background": style.background} if entries else {}


@lru_cache(maxsize=64)
def _thumbnail(embedded):
    device = _image_device(b64decode(embedded, validate=True))
    reader = QImageReader(device, QByteArray(b"png"))
    return _scaled_png(reader, QSize(72, 56))


def watermark_thumbnail(scene, ident, preset=None, settings=None):
    style = scene.display_style
    if preset is not None:
        try:
            style = _library_style({"name": preset, "collection": "user"}, settings)
        except ValueError as exc:
            raise KeyError("Watermark image not found.") from exc
    mark = next((mark for mark in style.watermarks if mark.id == ident), None)
    if mark is not None:
        try:
            return _thumbnail(mark.image)
        except ValueError as exc:
            raise KeyError("Watermark image not found.") from exc
    raise KeyError("Watermark image not found.")


def import_watermark(doc, name, data, slot=None):
    device = _image_device(data)
    reader = QImageReader(device)
    if bytes(reader.format()) not in {b"png", b"jpeg", b"jpg", b"bmp", b"webp"}:
        raise ValueError("Choose a PNG, JPEG, BMP or WebP watermark image.")
    size = reader.size()
    if size.isEmpty() or size.width() * size.height() > _MAX_WATERMARK_PIXELS:
        raise ValueError("The watermark image could not be read or is too large.")
    reader.setAutoTransform(True)
    embedded = b64encode(_png(reader.read())).decode("ascii")
    stem = Path(name.replace("\\", "/").rsplit("/", 1)[-1]).stem
    scene = scene_for_pane(doc.scene, doc.pane_styles.get(slot))
    style, axes = _display_state(scene)
    mark = Watermark.create(stem or "Watermark", embedded)
    styled = replace(style, watermarks=[mark, *style.watermarks])
    if slot is None:
        doc._execute(SetAppearance(styled, scene.shadows, axes))
    else:
        doc._execute(SetPaneAppearance(doc.pane_styles, slot, (styled, scene.shadows, axes)))


def _legacy_canvas(scene):
    return scene.display_style == _DEFAULT and not scene.shadows.enabled


def _display_state(scene):
    return (_LEGACY, False) if _legacy_canvas(scene) else (scene.display_style, scene.show_axes)


def edge_effects_enabled(style):
    """Only the styled edge pass needs silhouette and face-depth metadata."""
    return (style.depth_cue or style.extensions or style.endpoints
            or (style.profiles and (style.profile_width != 1
                                    or style.profile_cap != "butt" or not style.edges)))


def render(scene):
    """Send numeric rendering inputs, resolving the existing Qt render rules."""
    style, axes = _display_state(scene)
    back = effective_back_color(style, scene)
    if style is _LEGACY and back == effective_back_color(style):
        return None  # legacy workbench documents used the established canvas
    start, end = fog_depth_range(style.fog_distance, style.fog_thickness)
    background, sky = fog_backdrop(style)
    sky_color, horizon_color, ground_color = fog_sky_colors(style)
    return {"face_mode": base_face_mode(style), **{key: getattr(style, key) for key in _EDGE_FIELDS},
            "edge_color": style.edge_color, "front_color": style.front_color,
            "back_color": back, "background": background,
            "ground_grid": style.ground_grid, "axes": axes, "sky": sky,
            "sky_color": sky_color, "horizon_color": horizon_color,
            "ground": ground_enabled(style), "ground_color": ground_color,
            "xray": xray_enabled(style), "xray_opacity": style.xray_opacity,
            "material_transparency": style.material_transparency,
            "fog_enabled": style.fog_enabled, "fog_start": start, "fog_end": end,
            "fog_color": effective_fog_color(style),
            "shadow_vector": scene_sun_direction(scene), "shadow_darkness": scene.shadows.darkness}


def snapshot(scene, drawn):
    style, axes = _display_state(scene)
    return {"name": style.name,
            "style": _style_values(style, axes, scene),
            **_watermark_values(style),
            "fog": {key: getattr(style, attr) for key, attr in _FOG_FIELDS.items()},
            "shadow": {**scene.shadows.to_dict(),
                       "vector": drawn["shadow_vector"] if drawn else None}}


def matches_saved_appearance(scene, view):
    return ((view.style is None or Style.from_dict(view.style) == scene.display_style)
            and (view.shadows is None or ShadowSettings.from_dict(view.shadows) == scene.shadows))


def recall(scene, view):
    """Recall appearance for a live scene or isolated render without sharing mutable state."""
    if view.style is not None:
        scene.display_style = Style.from_dict(view.style)
        visibility = scene.display_style.modeling_visibility
        if "show_axes" in visibility:
            scene.show_axes = bool(visibility["show_axes"])
    if view.shadows is not None:
        scene.shadows = ShadowSettings.from_dict(view.shadows)


class SetAppearance(Command):
    keeps_paint = True
    keeps_groups = True

    def __init__(self, style, shadows, show_axes):
        self.after = style, shadows, show_axes

    @staticmethod
    def _put(scene, state):
        style, shadow, axes = state
        scene.display_style = style.copy()
        scene.shadows = replace(shadow)
        scene.show_axes = axes
        scene.version += 1

    def do(self, scene):
        self.before = (scene.display_style.copy(), replace(scene.shadows), scene.show_axes)
        self._put(scene, self.after)

    def undo(self, scene):
        self._put(scene, self.before)


class SetPaneAppearance(Command):
    keeps_paint = True
    keeps_groups = True

    def __init__(self, panes, ident, state):
        self.panes, self.ident, self.after = panes, ident, state

    def do(self, scene):
        self.before = self.panes.get(self.ident)
        self.panes[self.ident] = self.after
        scene.version += 1

    def undo(self, scene):
        if self.before is None:
            self.panes.pop(self.ident, None)
        else:
            self.panes[self.ident] = self.before
        scene.version += 1


def scene_for_pane(scene, state):
    if state is None:
        return scene
    pane = copy(scene)
    pane.display_style, pane.shadows, pane.show_axes = state
    return pane


def pane_snapshot(scene, panes):
    result = {}
    for ident, state in panes.items():
        pane = scene_for_pane(scene, state)
        drawn = render(pane)
        result[ident] = {"render": drawn, "document": snapshot(pane, drawn),
                         **render_watermarks(pane.display_style)}
    return result


def stored_panes(home):
    raw = home.get("pane_styles", {}) if isinstance(home, dict) else {}
    if not isinstance(raw, dict):
        return {}
    result = {}
    for key in ("0", "2", "3"):
        data = raw.get(key)
        if isinstance(data, dict) and isinstance(data.get("style"), dict):
            try:
                result[int(key)] = (Style.from_dict(data["style"]),
                                    ShadowSettings.from_dict(data.get("shadows")),
                                    data.get("axes") is True)
            except (TypeError, ValueError, AttributeError):
                continue
    return result


def store_panes(panes):
    return {str(key): {"style": style.to_dict(), "shadows": shadows.to_dict(), "axes": axes}
            for key, (style, shadows, axes) in panes.items()}


def _values(args, name):
    values = args.get(name, {})
    if not isinstance(values, dict):
        raise ValueError(f"Expected {name} settings.")
    return values


def _flag(value, key):
    if type(value) is not bool:
        raise ValueError(f"{key} must be on or off.")
    return value


def _number(value, bounds, key, *, integer=False):
    types = (int,) if integer else (int, float)
    if type(value) not in types or not bounds[0] <= value <= bounds[1]:
        raise ValueError(f"{key} must be between {bounds[0]} and {bounds[1]}.")
    return value


def _color(value, key):
    if not isinstance(value, list) or len(value) != 3:
        raise ValueError(f"{key} needs three color channels.")
    return tuple(_number(channel, (0.0, 1.0), key) for channel in value)


def modeling_aids(scene):
    style = scene.display_style
    return {**{key: modeling_color(style, key) for key in MODELING_COLORS},
            "selected_explicit": "selected" in style.modeling_colors,
            "section_cut_width": style.section_cut_width,
            "show_guides": style.show_guides, "color_by_layer": style.color_by_layer,
            **{key: bool(getattr(scene, key)) for key in VISIBILITY},
            "show_axes": _display_state(scene)[1]}


class SetModelingAids(Command):
    keeps_paint = True
    keeps_groups = True

    def __init__(self, style, visibility):
        self.after = style, visibility

    @staticmethod
    def _put(scene, state):
        style, visibility = state
        scene.display_style = style.copy()
        for key, value in visibility.items():
            set_modeling_visibility(scene, key, value, remember=False)
        if not style.show_guides:
            scene.selection.difference_update(scene.guides)
        scene.version += 1

    def do(self, scene):
        self.before = scene.display_style.copy(), {key: getattr(scene, key) for key in VISIBILITY}
        self._put(scene, self.after)

    def undo(self, scene):
        self._put(scene, self.before)


def _set_modeling_aids(doc, args):
    scene = doc.scene
    previous, displayed_axes = _display_state(scene)
    style = previous.copy()
    visibility = {key: getattr(scene, key) for key in VISIBILITY}
    visibility["show_axes"] = displayed_axes
    old_visibility = visibility.copy()
    values = _values(args, "aids")
    if not values:
        return
    for key, value in values.items():
        if key in MODELING_COLORS:
            style.modeling_colors[key] = _color(value, key)
        elif key in VISIBILITY:
            visibility[key] = _flag(value, key)
            style.modeling_visibility[key] = visibility[key]
        elif key == "section_cut_width":
            style.section_cut_width = _number(value, (1.0, 20.0), "Section cut width")
        elif key in ("show_guides", "color_by_layer"):
            setattr(style, key, _flag(value, key))
        else:
            raise ValueError("Choose a supported modeling aid.")
    if style != previous or visibility != old_visibility:
        doc._execute(SetModelingAids(style, visibility))


def _style_options(style, values):
    if ("sky" in values and values["sky"] != style.sky
            and "ground" not in values and style.ground is None):
        style.ground = ground_enabled(style)
    for key in (*_EDGE_FLAGS, *_STYLE_FLAGS):
        if key in values:
            setattr(style, key, _flag(values[key], key))
    for key, bounds in _EDGE_BOUNDS.items():
        if key in values:
            setattr(style, key, _number(values[key], bounds, key, integer=True))
    for key, choices in _EDGE_CHOICES.items():
        if key in values:
            if values[key] not in choices:
                raise ValueError(f"Choose a supported {key.replace('_', ' ')}.")
            setattr(style, key, values[key])
    for key in _STYLE_COLORS:
        if key in values:
            value = values[key]
            if value is not None or key not in ("back_color", "horizon_color"):
                value = _color(value, key)
            setattr(style, key, value)
    if "xray_opacity" in values:
        style.xray_opacity = _number(values["xray_opacity"], XRAY_OPACITY_RANGE,
                                     "X-ray opacity", integer=True)
    if "face_mode" in values:
        mode = values["face_mode"]
        if mode not in FACE_MODES:
            raise ValueError("Choose a supported face style.")
        style.face_mode = mode
    if "watermarks_visible" in values:
        style.watermarks_visible = _flag(values["watermarks_visible"], "Display watermarks")


def _fog_options(style, values):
    for key, attr in _FOG_FIELDS.items():
        if key not in values:
            continue
        value = values[key]
        if key == "color":
            value = _color(value, "Fog color")
        elif key == "distance":
            value = _number(value, FOG_DISTANCE_RANGE, "Fog distance")
        elif key == "thickness":
            value = _number(value, FOG_THICKNESS_RANGE, "Fog thickness")
        else:
            value = _flag(value, key)
        setattr(style, attr, value)


def _shadow_options(shadows, values):
    bounds = {"month": (1, 12), "day": (1, 31), "hour": (0, 23), "minute": (0, 59),
              "utc_offset": (-12, 14)}
    for key, interval in bounds.items():
        if key in values:
            value = values[key]
            if key != "utc_offset" or value is not None:
                value = _number(value, interval, key, integer=True)
            setattr(shadows, key, value)
    if "month" in values or "day" in values:
        try:
            date(date.today().year, shadows.month, shadows.day)
        except ValueError as exc:
            raise ValueError("Choose a valid date.") from exc
    if "enabled" in values:
        shadows.enabled = _flag(values["enabled"], "Shadows")
    if "darkness" in values:
        shadows.darkness = _number(values["darkness"], (0.0, 1.0), "Shadow brightness")


def _library_style(args, settings):
    name = args.get("name")
    collection = args.get("collection")
    if not isinstance(name, str):
        raise ValueError("Choose a supported style from the library.")
    if "collection" not in args:
        style = style_by_name(name, settings)
    elif collection == "builtin":
        style = next((preset.copy() for preset in BUILTIN_STYLES if preset.name == name), None)
    elif collection == "user":
        style = next((preset for preset in user_styles(settings) if preset.name == name), None)
    else:
        raise ValueError("Choose a supported style collection.")
    if style is None or not _drawable(style):
        raise ValueError("Choose a supported style from the library.")
    return style


def update_library(scene, args, settings):
    if not isinstance(args, dict):
        raise ValueError("Expected a style library command.")
    name = args.get("name")
    if not isinstance(name, str) or not name.strip():
        raise ValueError("Enter a style name.")
    if args.get("op") == "style_save":
        name = name.strip()
        if name in builtin_names() or any(style.name == name for style in user_styles(settings)):
            raise ValueError("A style with that name already exists.")
        style, axes = _display_state(scene)
        if not _drawable(style):
            raise ValueError("The current style uses settings unavailable in this workbench.")
        style = replace(style, name=name, modeling_visibility={**style.modeling_visibility,
                                                               "show_axes": axes})
        save_user_style(style, settings)
    elif args.get("op") == "style_delete":
        if args.get("collection") != "user" or name in builtin_names():
            raise ValueError("Only user styles can be deleted.")
        if not delete_user_style(name, settings):
            raise ValueError("Choose a saved style to delete.")
    else:
        raise ValueError("Choose a style library action.")
    if settings.status() != QSettings.Status.NoError:
        raise ValueError("Could not save the style library.")


def _watermark_index(stack, ident):
    for index, mark in enumerate(stack):
        if (mark is None and ident is None) or (mark is not None and mark.id == ident):
            return index
    raise ValueError("Choose a watermark layer.")


def _watermark_changes(values):
    changes = {}
    choices = {"layer": ("foreground", "background"), "placement": ("positioned", "stretched", "tiled")}
    bounds = {"anchor": (0, 8), "scale": (1, 200), "opacity": (0, 100)}
    for key, value in values.items():
        if key in ("visible", "keep_aspect", "create_mask"):
            value = _flag(value, key)
        elif key in bounds:
            value = _number(value, bounds[key], key, integer=True)
        elif not ((key == "name" and isinstance(value, str)) or value in choices.get(key, ())):
            raise ValueError(f"Invalid watermark setting: {key}.")
        changes[key] = value
    return changes


def _edit_watermarks(style, args):
    marks = style.watermarks
    if args["op"] == "watermark_move":
        delta = args.get("delta")
        if type(delta) is not int or delta not in (-1, 1) or "id" not in args:
            raise ValueError("Choose a watermark row and a move direction.")
        stack = ([mark for mark in marks if mark.layer == "foreground"] + [None]
                 + [mark for mark in marks if mark.layer == "background"])
        index = _watermark_index(stack, args["id"])
        other = index + delta
        if 0 <= other < len(stack):
            stack[index], stack[other] = stack[other], stack[index]
            model_index = stack.index(None)
            style.watermarks = [replace(mark, layer="foreground" if i < model_index else "background")
                                for i, mark in enumerate(stack) if mark is not None]
    else:
        index = _watermark_index(marks, args.get("id"))
        if args["op"] == "watermark_delete":
            marks.pop(index)
        else:
            marks[index] = replace(marks[index], **_watermark_changes(_values(args, "watermark")))


def command(doc, args, settings):
    if args["op"] == "modeling_aids":
        _set_modeling_aids(doc, args)
        return
    ident = doc.pane(args)
    scene = scene_for_pane(doc.scene, doc.pane_styles.get(ident))
    previous_style, axes = _display_state(scene)
    style, shadows = previous_style.copy(), replace(scene.shadows)
    previous = (previous_style, scene.shadows, axes)
    op = args["op"]
    if op == "style_apply":
        style = _library_style(args, settings)
        axes = style.modeling_visibility.get("show_axes", axes)
    elif op == "style_mix":
        category = args.get("category")
        if not isinstance(category, str) or category not in STYLE_CATEGORIES:
            raise ValueError("Choose a supported style category.")
        style = mix_style_category(style, _library_style(args, settings), category)
        if category == "modeling":
            axes = style.modeling_visibility.get("show_axes", axes)
    elif op != "appearance_set":
        _edit_watermarks(style, args)
    else:
        values = _values(args, "style")
        fog = _values(args, "fog")
        shadow = _values(args, "shadow")
        if not (values or fog or shadow):
            return
        _style_options(style, values)
        _fog_options(style, fog)
        _shadow_options(shadows, shadow)
        if "axes" in values:
            axes = _flag(values["axes"], "Axes")
            style.modeling_visibility = {**style.modeling_visibility, "show_axes": axes}
    if op != "style_apply" and (style, shadows, axes) == previous:
        return
    if style == _DEFAULT:
        style.ground = ground_enabled(style)  # make an explicit Default distinct from a legacy file
    if (style, shadows, axes) != (scene.display_style, scene.shadows, scene.show_axes):
        if ident is None:
            doc._execute(SetAppearance(style, shadows, axes))
        else:
            doc._execute(SetPaneAppearance(doc.pane_styles, ident, (style, shadows, axes)))
