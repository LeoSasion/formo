# SPDX-License-Identifier: GPL-3.0-or-later
"""Local document API for the Rust workbench. Run with FORMO's Python environment."""
from __future__ import annotations

import argparse
import json
import hashlib
import math
import mimetypes
import os
import shutil
import socket
import struct
import sys
import tempfile
from contextvars import ContextVar
from copy import copy, deepcopy
from dataclasses import asdict
from functools import partial
from http import HTTPStatus
from http.cookies import CookieError, SimpleCookie
from http.server import BaseHTTPRequestHandler, HTTPServer
from json.encoder import encode_basestring_ascii
from pathlib import Path
from time import monotonic
from types import BuiltinFunctionType, MethodType, SimpleNamespace
from urllib.parse import parse_qs, quote, unquote, urlsplit
from uuid import uuid4
from zipfile import BadZipFile

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from PySide6.QtCore import QSettings
from PySide6.QtGui import QGuiApplication, QMatrix4x4, QVector3D

from core import _native, lazy_mesh, units
from core.arrangement import coplanar_plane
from core.branding import APP_NAME, APP_ORGANIZATION
from core.edits import _cycle_touches_loop, _cycle_within_loop, build_add_edge, build_rectangle
from core import bevel_profiles
from core.camera import (LENS_DEFAULTS, MAX_SHIFT, SENSOR_RANGE_MM,
                         read_composition_guide, read_composition_turn)
from core.fillet import CORNERS, MEASURES, apply_fillet, plan_fillet
from core.group import iter_placements as _PLACEMENT_WALK
from core.group import (Group, _local_points, frame_axes, group_frame, iter_painted_placements,
                        placement_points, visible_placements)
from core.group_scale import group_scale, scale_command
from core.guide import Guide, GuideCircle
from core.history import (
    AddGuideCommand, AddSceneCommand, AssignLayerCommand, Command, CommandRejected,
    CompoundCommand, DeleteGroupCommand, DeleteGuidesCommand, DeleteScenesCommand,
    EraseSelectionCommand, ExplodeGroupCommand, GroupInContextCommand,
    GroupToComponentCommand, HardenEdgesAlongCommand, HideCommand, History, LockCommand,
    MakeComponentOfCommand, MakeGroupCommand, MakeNestedGroupCommand, MoveGroupCommand,
    MoveVerticesCommand, RenameGroupCommand, RotateGroupCommand,
    ReparentGroupsCommand, ReshareDefinitionCommand, ReshareInstanceCommand, SceneTreeCommand,
    RotateVerticesCommand, ScaleGroupCommand, ScaleVerticesCommand,
    SetLayersVisibleCommand, SnapshotImport, SnapshotMutation,
    UpdateSceneCommand,
)
from core import layers, materials, outliner, scene_folders, select_ops
from core.make_faces_extrude import MIN_HEIGHT, extrude_faces_to_groups
from core.mesh import DeferredMesh, Edge, Face, Mesh, Vertex, face_count, standard_edge_reads
from core.materials import back_is_default, effective_attrs
from core.outliner import editing_inside_component
from core.profile_edges import edge_normal_sign
from core.saved_views import RenameSceneCommand, SavedView
from core.scene import Scene
from core.scene_animation import (VIDEO_FPS, Pose, SceneAnimation,
                                  plan_pose_type, video_frame_count, video_seconds)
from core.style import DEFAULT_FACE_COLOR
from core.sun import scene_north_deg, wrap_north_deg
from core.texture import face_uv_axes
from core.topology import _point_in_face_solid
from core.vertex_bevel import plan_vertex_bevel
from core.triangulate import plane_axes
from formats import DOCUMENT_SUFFIX, DOCUMENT_SUFFIXES, gltf, igz
from formats.meshexport import export_triangles
from formats.meshexport import _MIN_TRI_AREA, triangles_by_face
from core.orient import _TRIANGULATE, _face_shape, triangulate_face_indices
from scripts import workbench_annotations, workbench_components, workbench_materials
from scripts import workbench_appearance, workbench_imports
from scripts import workbench_bim
from scripts import workbench_delivery
from scripts import workbench_drafting
from scripts import workbench_entities
from scripts import workbench_solid_inspector
from scripts import workbench_site
from scripts import workbench_preferences as document_preferences
from scripts import workbench_workspace
from scripts import workbench_sheets
from scripts import workbench_mcp, workbench_solids, workbench_vector
from scripts import workbench_mesh
from scripts import workbench_texture_position
from scripts import workbench_solid_text
from scripts import workbench_model_info, workbench_model_api
from scripts import workbench_about
from scripts import workbench_exchange
from scripts import workbench_blender
from scripts import workbench_photo
from scripts import workbench_terrain
from scripts.workbench_render_assets import texture_asset
from scripts.workbench_extensions import WorkbenchExtensions
from scripts.workbench_video import (MAX_VIDEO_FRAME, MAX_VIDEO_FRAMES, VideoError,
                                     VideoExports, video_available)
from tools.circle import CircleTool, PolygonTool, build_radial_surface, radial_points
from tools.paste import PasteTool
from views.viewport.clipboard import ClipboardMixin
from views.viewport.group_edit import GroupEditMixin

DEMO = ROOT / "qa" / "foldline" / "Courtyard Pavilion.igz"
MAX_UPLOAD = 64 * 1024 * 1024
MAX_COMMAND = 4 * 1024 * 1024
MAX_RADIAL_SIDES = 1024
WEB_SESSION_TTL = 24 * 60 * 60


def coordinates(value, count: int, label: str, *, units="metre coordinates") -> list[float]:
    if (not isinstance(value, list) or len(value) != count
            or any(type(v) not in (int, float) or not -1e7 <= v <= 1e7 for v in value)):
        raise ValueError(f"{label} must contain {count} finite {units}.")
    return [float(v) for v in value]


def point(value, label: str) -> QVector3D:
    if isinstance(value, list) and len(value) == 2:
        value = [*value, 0]
    return QVector3D(*coordinates(value, 3, label))


def direction(value, label: str) -> QVector3D:
    vector = QVector3D(*coordinates(value, 3, label, units="components"))
    if vector.length() < 1e-6:
        raise ValueError(f"{label} must be non-zero.")
    return vector.normalized()


def editable_edge(scene, edge) -> bool:
    return not edge.soft and not edge.hidden and scene.entity_display_state(edge)[1]


def _eraser_edges(scene, selected, mode):
    """Expand each hit curve once, at its first hit, in mesh edge order."""
    chains = {edge.curve: [] for edge in selected if edge.curve is not None}
    if not chains:
        return selected
    for edge in scene.mesh.edges:
        if edge.curve in chains:
            chains[edge.curve].append(edge)
    result = []
    for edge in selected:
        if edge.curve is None:
            result.append(edge)
        else:
            result.extend(chains.pop(edge.curve, ()))
    # A plain erasure removes the whole curve. Flag changes must respect
    # the visibility and locks of even the segments not hit by the stroke.
    if mode == "erase":
        return result
    checked = set(selected)
    return [edge for edge in result if edge in checked or scene.entity_display_state(edge)[1]]


def face_paint(attrs) -> dict:
    rgb = attrs.get("color") or DEFAULT_FACE_COLOR
    return _native.native.surface_paint((*rgb[:3], attrs.get("opacity", 1.0)))


def bounds(points):
    if not len(points):
        return None
    axes = list(zip(*points))
    return [[min(axis) for axis in axes], [max(axis) for axis in axes]]


_VECTOR_PLANE = (QVector3D.crossProduct, QVector3D.__sub__, QVector3D.__mul__)
_QT_HYPOT = _native.qt_hypot
_BOUNDS = bounds


def _edit_calibration(faces, flags):
    """Permit calibration on repeated edits to ordinary coordinate rows."""
    if len(faces) >= 4096:
        return True
    if flags is None:
        return False
    from core import triangulate
    from core.mesh import standard_plane_reads

    if (_native.qt_hypot is _QT_HYPOT and triangulate.plane_axes is plane_axes
            and standard_plane_reads()
            and QVector3D.crossProduct is _VECTOR_PLANE[0]
            and QVector3D.__sub__ is _VECTOR_PLANE[1] and QVector3D.__mul__ is _VECTOR_PLANE[2]):
        return None
    return False


def _placement_indices(shapes, *, calibrate, planarity=None, projection_cache=None,
                       outer_bounds=None):
    """Ordered export triangles after applying the mesh exporter's area threshold."""
    import numpy as np

    _, indices, offsets, _ = triangulate_face_indices(
        shapes, calibrate=calibrate, min_area=_MIN_TRI_AREA, offsets=True, planarity=planarity,
        projection_cache=projection_cache,
        **({"outer_bounds": outer_bounds} if outer_bounds is not None else {}))
    # Native usize offsets index a live array and fit in Py_ssize_t.
    return indices, offsets.view(np.intp)


def placement_triangles(faces, *, calibrate=True, nonplanar=None):
    """Keep Qt's vertex positions for placement and texture projection."""
    shapes = {face: _face_shape(face) for face in faces}
    return _triangles_from_shapes(shapes, calibrate=calibrate, nonplanar=nonplanar)


def _triangles_from_shapes(shapes, *, calibrate, nonplanar, projection_cache=None,
                           coordinates=False, face_bounds=None):
    import numpy as np

    if not shapes:
        return {}
    flags = np.empty(len(shapes), dtype=np.int8) if nonplanar is not None else None
    boxes = (np.empty((len(shapes), 2, 3), dtype=np.float32)
             if face_bounds is not None else None)
    if boxes is not None and (
            _placement_indices is not _PLACEMENT_INDICES
            or triangulate_face_indices is not _TRIANGULATE
            or type(_native.native.triangulate_faces) is not BuiltinFunctionType):
        boxes = None
    indices, ends = _placement_indices(shapes, calibrate=calibrate, planarity=flags,
                                       projection_cache=projection_cache,
                                       **({"outer_bounds": boxes} if boxes is not None else {}))
    if boxes is not None:
        face_bounds.update(zip(shapes, boxes.tolist(), strict=True))
    if flags is not None and not (flags == 1).all():
        for face, flag in zip(shapes, flags.tolist(), strict=True):
            if flag < 0:
                # Only tilted rings without a calibrated Qt vector formula.
                points = (v.position for ring in (face.loop, *face.hole_loops) for v in ring)
                flag = coplanar_plane(points) is not None
            if not flag:
                nonplanar.add(face)
    return triangles_by_face(shapes, indices, ends, coordinates=coordinates)


_TRIANGLE_ROWS = _triangles_from_shapes
_PLACEMENT_INDICES = _placement_indices


def _prepare_placement_mesh(mesh):
    if type(mesh) is not DeferredMesh:
        return
    data = mesh.__dict__
    source = data.get("_deferred_source")
    if not source:
        return
    # Binary blocks already have their own plan consumer, unless IGZ
    # removed non-finite records. Share the weld with the bounds query.
    if "sequential" not in source:
        if "_deferred_build_from_plan" in data:
            return lazy_mesh.drawing_plan(mesh)
        return
    # Legacy JSON edge paints and noncanonical loops need the IGZ walk.
    if source["meta"].get("edge_materials"):
        return
    plan = lazy_mesh.drawing_plan(mesh, simple_rings=True)
    if plan is None:
        return

    builder = data.get("_deferred_build_from_plan")
    if type(builder) is not igz._PlannedPlacement or builder.source is not source:
        data["_deferred_build_from_plan"] = igz._PlannedPlacement(source)
    return plan


def _plain_placement(mesh, *, calibrate, plan=None):
    """Ordered drawing points for a closed, unpainted placement.

    Topology and the eventual editable mesh share the same welded plan.
    Without a calibrated Qt projection we need the actual faces instead.
    """
    data = mesh.__dict__
    source = data.get("_deferred_source")
    if ("_deferred_build_from_plan" not in data
            or source["meta"].get("face_attrs")
            or source["meta"].get("edge_materials")):
        return None
    if plan is None:
        plan = lazy_mesh.drawing_plan(mesh)
    if (plan is None or any(plan.layer)
            or _native.native.drawing_marked(plan.soft, plan.hidden)):
        return None
    hypot = _native.qt_hypot(calibrate=calibrate)
    if hypot is None:
        return None
    return lazy_mesh.placement_snapshot(plan, hypot, _MIN_TRI_AREA)


class _DrawingRows(list):
    """Private reply buffer with logical offsets for group splices.

    The native encoder consumes active lines and whole placements. Nested
    revision conflicts go through the standard encoder, which needs plain
    rows. Expand only on Python access. Public snapshots return plain lists.
    """
    __slots__ = ("lines", "extra")

    def __init__(self, lines, rows=(), extra=None):
        super().__init__(rows)
        self.lines = lines
        self.extra = extra

    def placement(self, run, count):
        if count:
            self.append(run)
            self.extra = (self.extra or 0) + count - 1

    def __len__(self):
        return list.__len__(self) + (self.extra or 0)

    def _expand(self):
        if self.extra is None:
            return
        rows = []
        for entry in list.__iter__(self):
            if type(entry) is tuple:
                drawing, owner, styles = entry
                points = drawing.points()[self.lines]
                style = styles[self.lines]
                rows.extend({"points": row, **style, "object": owner} for row in points)
            elif self.lines and type(entry) is _native.native.ActiveEdges:
                rows.extend(entry.rows())
            else:
                rows.append(entry)
        self[:] = rows
        self.extra = None

    def __iter__(self):
        self._expand()
        return list.__iter__(self)

    def __getitem__(self, index):
        self._expand()
        return list.__getitem__(self, index)


CAMERA_LENS_FIELDS = {*LENS_DEFAULTS, "composition_guide", "composition_turn"}


def camera_home(raw):
    """The shared part of an IGZ pose, or use the client's fit-to-model."""
    if not isinstance(raw, dict):
        return None
    target = raw.get("target")
    keys = ("distance", "yaw", "pitch", "fov_deg")
    values = [raw.get(key) for key in keys]
    if not isinstance(target, list) or len(target) != 3:
        return None
    if any(type(v) not in (int, float) or not -3e38 < v < 3e38 for v in (*target, *values)):
        return None
    perspective = raw.get("perspective")
    if type(perspective) is not bool or values[0] <= 0 or not 0 < values[3] < 180:
        return None
    result = dict(zip(keys, values), target=target, perspective=perspective)
    if raw.get("two_point") is True:
        result["two_point"] = True
    nested = raw.get("lens")
    lens = {**(nested if isinstance(nested, dict) else {}), **raw}
    for key, low, high in (("roll_deg", -360, 360), ("frame_aspect", 0.001, 1000),
                           ("shift_x", -MAX_SHIFT, MAX_SHIFT), ("shift_y", -MAX_SHIFT, MAX_SHIFT),
                           ("pan_shift_x", -MAX_SHIFT, MAX_SHIFT), ("pan_shift_y", -MAX_SHIFT, MAX_SHIFT),
                           ("clip_near", 0.001, 1000000), ("clip_far", 0.01, 1000000)):
        value = lens.get(key)
        if type(value) in (int, float) and low <= value <= high and value != 0:
            result[key] = value
    sensor = lens.get("sensor")
    low, high = SENSOR_RANGE_MM
    if (isinstance(sensor, (list, tuple)) and len(sensor) == 2
            and all(type(v) in (int, float) and low <= v <= high for v in sensor)):
        result["sensor"] = list(sensor)
    if guide := read_composition_guide(lens.get("composition_guide")):
        result["composition_guide"] = guide
    if turn := read_composition_turn(lens.get("composition_turn")):
        result["composition_turn"] = turn
    return result


def camera_document(pose):
    """Store the lens under the same IGZ key as the Qt camera."""
    result = {key: value for key, value in pose.items() if key not in CAMERA_LENS_FIELDS}
    lens = {key: value for key, value in pose.items() if key in CAMERA_LENS_FIELDS}
    if lens:
        result["lens"] = lens
    return result


KEEP_VIEWS = object()
VIEW_LAYOUTS = {"single", "two", "two_stacked", "two_wide", "three", "three_mirror", "four"}


def checked_views_home(home):
    if home is None:
        return None
    if (not isinstance(home, dict) or not isinstance(home.get("layout"), str)
            or home["layout"] not in VIEW_LAYOUTS):
        raise ValueError("Choose a valid view layout.")
    rows, columns = home.get("rows"), home.get("columns")
    if not isinstance(rows, list) or len(rows) != 2 or not all(
            type(value) in (int, float) and 0 < value < 1 for value in (*rows, columns)):
        raise ValueError("Choose valid view divider positions.")
    result = {"layout": home["layout"], "columns": columns, "rows": rows}
    if (panes := home.get("panes")) is not None:
        if not isinstance(panes, list) or len(panes) != 4:
            raise ValueError("Expected four camera slots.")
        result["panes"] = []
        for pane in panes:
            if pane is None:
                result["panes"].append(None)
            else:
                pose = camera_home(pane.get("camera")) if isinstance(pane, dict) else None
                if pose is None:
                    raise ValueError("Choose a valid pane camera.")
                result["panes"].append({"camera": camera_document(pose), "locked": pane.get("locked") is True})
    return result


def views_wire(home):
    if not isinstance(home, dict) or not isinstance(home.get("panes"), list):
        return home
    return {**home, "panes": [({**pane, "camera": camera_home(pane.get("camera"))}
                               if isinstance(pane, dict) else None) for pane in home["panes"]]}


def document_name(value):
    if not isinstance(value, str) or not (name := value.strip()) or len(name) > 240:
        raise ValueError("Enter a name between 1 and 240 characters.")
    return name


def saved_view_pose(view, *, photo_states=None):
    if view.photo is not None:
        pm = view.photo
        try:
            key = workbench_photo.calibration_key(pm) if photo_states is not None else None
            if key is None:
                return camera_home(workbench_photo.camera_state(pm)[1])
            previous, current = photo_states
            state = current.get(key) or previous.get(key)
            if state is None:
                state = camera_home(workbench_photo.camera_state(pm)[1])
                if state is None:
                    return None
            current[key] = state
            return {**state, "target": state["target"].copy()}
        except workbench_photo.photo_match.CalibrationError:
            pass
    return camera_home({**vars(view), **(view.lens or {}), "target": list(view.target)})


class SetAnimationCommand(Command):
    """Replace the animation settings of this document as one edit."""

    keeps_paint = True
    keeps_groups = True

    def __init__(self, settings):
        self.settings = settings

    def do(self, scene):
        self.before = scene.animation
        scene.animation = self.settings
        scene.version += 1

    def undo(self, scene):
        scene.animation = self.before
        scene.version += 1


_PUBLIC_SETTINGS = ContextVar("formo_public_settings", default=None)
_PUBLIC_COOKIE = "__Host-formo-workbench"


def workbench_preferences():
    if (store := _PUBLIC_SETTINGS.get()) is not None:
        return store
    return QSettings(APP_ORGANIZATION, APP_NAME)


NAVIGATION_KEYS = ("invert_wheel", "invert_orbit_y", "middle_drag_pans")
SELECTION_OUTLINES = ("through_geometry", "visible_contours")
INTERFACE_THEMES = ("light", "dark", "system")
INTERFACE_ACCENTS = ("orange", "blue", "green", "red", "purple", "yellow", "white", "light_grey", "system")


def valid_window_temperature(value):
    return type(value) is int and 3500 <= value <= 8500


def navigation_preferences(store):
    values = {key: str(store.value("nav/" + key, "0")).lower() in ("1", "true")
              for key in NAVIGATION_KEYS}
    values["chinese"] = str(store.value("workbench/language", store.value("language", ""))).lower().startswith("zh")
    values["sidebar_labels"] = str(store.value("workbench/sidebar_labels", "0")).lower() in ("1", "true")
    theme = store.value("workbench/interface_theme")
    if theme in INTERFACE_THEMES:
        values["interface_theme"] = theme
    # Keep the Qt desktop's General/ appearance settings independent.
    accent = store.value("workbench/accent")
    if accent in INTERFACE_ACCENTS:
        values["accent"] = accent
    temperature = store.value("workbench/window_temperature_kelvin")
    # QSettings INI stores can read back integer values as strings.
    if isinstance(temperature, str) and len(temperature) == 4 and temperature.isdecimal():
        temperature = int(temperature)
    if valid_window_temperature(temperature):
        values["window_temperature_kelvin"] = temperature
    outline = store.value("workbench/selection_outline")
    values["selection_outline"] = outline if outline in SELECTION_OUTLINES else None
    return values


def checked_units(raw):
    if not isinstance(raw, dict) or raw.get("length") not in units.UNIT_CHOICES:
        raise ValueError("Choose a supported length unit.")
    for key in ("precision", "area_precision", "volume_precision", "angle_precision"):
        value = raw.get(key)
        if value is not None and (type(value) is not int or not 0 <= value <= 6):
            raise ValueError("Precision must be between zero and six places.")
    for key, choices in (("area", ("auto", *units.AREA_CHOICES)),
                         ("volume", ("auto", *units.VOLUME_CHOICES)),
                         ("angle", units.ANGLE_CHOICES), ("decimal", (".", ","))):
        if key in raw and raw[key] not in choices:
            raise ValueError(f"Choose a supported {key} setting.")
    return units.model_units_of({"units": raw})


def unit_catalog():
    return {"length": units.UNIT_CHOICES, "area": units.AREA_CHOICES,
            "volume": units.VOLUME_CHOICES, "angle": units.ANGLE_CHOICES,
            "fractions": units.FRACTION_LABELS,
            "symbols": {code: unit.symbol for code, unit in units.UNITS.items()}}


def unit_preview(args):
    if not isinstance(args, dict):
        raise ValueError("Expected unit settings and measured values.")
    settings = checked_units(args.get("settings"))
    formatted = []
    for key, formatter in (("length", units.fmt_len_with), ("area", units.fmt_area_with)):
        value = args.get(key)
        if value is not None:
            if type(value) not in (int, float) or not 0 <= value <= 1e18:
                raise ValueError("Expected a finite preview measurement.")
            formatted.append(formatter(value, settings))
    return {"text": "  ·  ".join(formatted)}


class SetUnitsCommand(Command):
    keeps_paint = True
    keeps_groups = True

    def __init__(self, settings):
        self.settings = settings

    def do(self, scene):
        self.before = scene.units.copy()
        self.dimension_style = scene.dimension_style.copy()
        units.apply_units(scene, self.settings)
        scene.version += 1

    def undo(self, scene):
        scene.units = self.before
        scene.dimension_style = self.dimension_style
        scene.version += 1


def same_pose(a, b):
    return (a is not None and b is not None and a["perspective"] == b["perspective"]
            and all(math.isclose(a[key], b[key], abs_tol=1e-4, rel_tol=1e-5)
                    for key in ("distance", "yaw", "pitch", "fov_deg"))
            and all(math.isclose(a.get(key, 0), b.get(key, 0), abs_tol=1e-4, rel_tol=1e-5)
                    for key in ("roll_deg", "frame_aspect"))
            and all(math.isclose(x, y, abs_tol=1e-4, rel_tol=1e-5)
                    for x, y in zip(a["target"], b["target"])))


class EditLayerCommand(Command):
    """Keep layer names and assignments consistent with the edit history."""

    keeps_paint = True
    edits_layer_settings = True

    def __init__(self, op, name, new_name=None, locked=None, color=None):
        self.op, self.name, self.new_name, self.locked = op, name, new_name, locked
        self.color = color
        self.created = layers.Layer(name) if op == "layer_add" else None

    def do(self, scene):
        self.before = layers.layer_state(scene)
        if self.op == "layer_add":
            scene.layers.append(self.created)
        elif self.op == "layer_rename":
            if not layers.rename_layer(scene, self.name, self.new_name):
                raise CommandRejected("That layer name is unavailable.")
        elif self.op == "layer_lock":
            layers.set_locked(scene, [self.name], self.locked)
        elif self.op == "layer_color":
            layer = scene.layer(self.name)
            self.previous_color = layer.color
            layer.color = self.color
        else:
            layers.set_active(scene, self.name)
        scene.version += 1

    def undo(self, scene):
        if self.op == "layer_add":
            scene.layers.remove(self.created)
        elif self.op == "layer_rename":
            layers.rename_layer(scene, self.new_name, self.name)
        elif self.op == "layer_color":
            scene.layer(self.name).color = self.previous_color
        else:
            layers.apply_layer_state(scene, self.before)
        scene.version += 1


_DOCUMENT_NAME = document_name
_GROUP_FIELDS = {key: vars(Group)[key] for key in
                 ("name", "locked", "hidden", "owner", "children", "layer")}


def _plain_groups():
    """An extension can replace the name slot with a property that draws."""
    return (Group.__getattribute__ is object.__getattribute__
            and Group.__setattr__ is object.__setattr__
            and "attrs" not in vars(Group) and "__getattr__" not in vars(Group)
            and all(vars(Group).get(key) is field for key, field in _GROUP_FIELDS.items()))


_POSITION_ID = id
_EDITABLE_EDGE = editable_edge
_NEW_ID = uuid4
_EDGE_SLOTS = {key: vars(Edge)[key] for key in ("hidden", "soft", "layer")}


def _active_default(scene):
    """Resolve only ordinary enclosing groups. A plugin may replace a reader."""
    from core.scene import standard_mesh_access

    if not standard_mesh_access(scene) or not _plain_groups():
        return None
    for level in reversed(scene._edit_stack):
        if type(level) is not dict or any(type(k) is not str for k in level):
            return None
        group = level.get("group")
        if type(group) is not Group:
            return None
        tag = getattr(group, "layer", None)
        if tag is not None:
            if type(tag) is not str:
                return None
            if tag:
                return tag
    return ""


def _mesh_flags(scene, items, rows, inherited):
    if inherited:
        # A tool can replace individual entities without changing the
        # mesh version. Respect the same membership as _open_group_layer.
        memo = getattr(scene, "_open_mesh_ids", None)
        key = (id(scene.mesh), scene.version, len(scene.mesh.faces), len(scene.mesh.edges))
        if (memo is not None and memo[0] == key
                and any(id(item) not in memo[1] for item in items)):
            return None
    layers_read = [(layer.name, layer.visible, layer.locked) for layer in scene.layers]
    return _native.native.mesh_display_flags(layers_read, rows, layers.DEFAULT_LAYER, inherited)


_FACE_SLOTS = {key: vars(Face)[key] for key in ("attrs", "interior")}


def _active_face_flags(scene, faces):
    from core.mesh import plain_face_rows

    # For small edits, collecting and verifying all readers costs more
    # than looking up the layer as each entity is visited.
    if (type(faces) is not list or len(faces) < 128
            or {"__getattr__", "children", "owner", "hidden"}.intersection(vars(Face))
            or any(vars(Face).get(k) is not d for k, d in _FACE_SLOTS.items())):
        return None
    inherited = _active_default(scene)
    if inherited is None or not plain_face_rows(faces):
        return None
    rows = []
    for face in faces:
        if type(getattr(face, "interior", None)) is not bool:
            return None
        omitted = face.interior or face.attrs.get("hidden", False)
        rows.append((face.attrs.get("layer") or "", omitted, False))
    return _mesh_flags(scene, faces, rows, inherited)


def _active_edge_flags(scene, edges, ids):
    if (type(edges) is not list or len(edges) < 256 or type(ids) is not dict
            or editable_edge is not _EDITABLE_EDGE or uuid4 is not _NEW_ID
            or Edge.__getattribute__ is not object.__getattribute__
            or Edge.__hash__ is not object.__hash__ or Edge.__eq__ is not object.__eq__
            or {"__getattr__", "attrs", "children", "owner"}.intersection(vars(Edge))
            or any(vars(Edge).get(k) is not d for k, d in _EDGE_SLOTS.items())):
        return None
    inherited = _active_default(scene)
    if inherited is None or any(type(k) is not Edge or type(v) is not str for k, v in ids.items()):
        return None
    rows = []
    for edge in edges:
        if (type(edge) is not Edge or type(getattr(edge, "soft", None)) is not bool
                or type(getattr(edge, "hidden", None)) is not bool):
            return None
        name = getattr(edge, "layer", None)
        if name is not None and type(name) is not str:
            return None
        rows.append((name or "", False, edge.soft or edge.hidden))
    return _mesh_flags(scene, edges, rows, inherited)


def _plain_snapshot_tables(doc):
    fields = {"__getattribute__", "__getattr__", "__setattr__",
              "face_ids", "edge_ids", "restore_edge_ids"}
    return type(doc) is Document and not any(
        fields.intersection(vars(cls)) for cls in Document.__mro__[:-1])


def _can_bound_faces(doc, shapes):
    # A custom ID lookup can replace a point reader between two faces.
    # Its double-precision values must not be rounded via the draw buffer.
    return (len(shapes) >= 512 and _plain_snapshot_tables(doc)
            and type(doc.face_ids) is dict and all(type(f) is Face for f in doc.face_ids)
            and standard_edge_reads() and id is _POSITION_ID and bounds is _BOUNDS
            and _triangles_from_shapes is _TRIANGLE_ROWS)


class WorkbenchHistory(History):
    """Identify undo positions even after branching or trimming the stack."""

    _layer_editor = EditLayerCommand
    _display_controls = (workbench_appearance.SetAppearance,
                         workbench_appearance.SetPaneAppearance,
                         workbench_appearance.SetModelingAids)

    _capture_mesh = Mesh.capture_state
    _capture_fields = Mesh._capture_state
    _rename_do = RenameGroupCommand.do
    _batch_do = CompoundCommand.do

    def _renames_only(self, cmd):
        """A rename writes a group name and the scene counter, even on redo."""
        scene = self.scene
        if (type(scene) is not Scene or Scene.__getattribute__ is not object.__getattribute__
                or "mesh" in vars(Scene) or vars(Scene).get("active_layer") is not None):
            return False
        mesh = scene.mesh
        if (type(mesh) is not Mesh or Mesh.__getattribute__ is not object.__getattribute__
                or type(mesh.vertices) is not list or type(mesh.faces) is not list
                or type(mesh.edges) is not list):
            return False
        # With no geometry and no active layer keep the normal transaction.
        # In particular, don't inspect plugin or incomplete commands here.
        if (not mesh.faces and not mesh.edges and not mesh.vertices
                and scene.active_layer is None):
            return False
        if type(cmd) is CompoundCommand:
            if (CompoundCommand.do is not WorkbenchHistory._batch_do
                    or CompoundCommand.__getattribute__ is not object.__getattribute__
                    or "commands" in vars(CompoundCommand)):
                return False
            parts = vars(cmd).get("commands")
            if (type(parts) is not list or not parts or type(parts[0]) is not RenameGroupCommand
                    or "do" in vars(cmd) or "undo" in vars(cmd)
                    or "uses_rollback_snapshot" in vars(cmd) or getattr(cmd, "_followers", None)):
                return False
        else:
            parts = (cmd,)
        if (Scene.__setattr__ is not object.__setattr__
                or type(vars(Scene).get("version")) is not int or type(scene.version) is not int
                or not _plain_groups() or RenameGroupCommand.do is not WorkbenchHistory._rename_do
                or RenameGroupCommand.__setattr__ is not object.__setattr__
                or RenameGroupCommand.__getattribute__ is not object.__getattribute__
                or {"group", "name", "old"}.intersection(vars(RenameGroupCommand))
                or Mesh.capture_state is not WorkbenchHistory._capture_mesh
                or Mesh._capture_state is not WorkbenchHistory._capture_fields
                or "capture_state" in vars(mesh) or "_capture_state" in vars(mesh)):
            return False
        for part in parts:
            if type(part) is not RenameGroupCommand:
                return False
            # Incomplete commands must fail inside execute(), where the
            # transaction can restore earlier names and report last_error.
            fields = vars(part)
            group = fields.get("group")
            if (type(group) is not Group or type(fields.get("name")) is not str
                    or type(getattr(group, "name", None)) is not str
                    or "do" in fields or "undo" in fields
                    or "uses_rollback_snapshot" in fields or getattr(part, "_followers", None)):
                return False
        # A foreign mesh can provide its own capture or read callbacks.
        from core.mesh import plain_mesh_rows
        if not plain_mesh_rows(mesh):
            return False
        loose = scene.loose_mesh
        return loose is mesh or (type(loose) is Mesh and plain_mesh_rows(loose))

    def _display_only(self, cmd):
        """Only the workbench's built-ins are known to leave geometry alone."""
        # The Rust plan owns its layer assignments and transaction snapshot.
        # It can restamp loose paint but cannot modify loose topology.
        if isinstance(cmd, workbench_model_api.ModelBatch):
            return True
        if type(cmd) is RenameGroupCommand or type(cmd) is CompoundCommand:
            return self._renames_only(cmd)
        if type(cmd) not in self._display_controls or getattr(cmd, "_followers", None):
            return False
        if any(name in vars(cmd) for name in ("do", "undo", "_put", "uses_rollback_snapshot")):
            return False
        if type(cmd) is workbench_appearance.SetPaneAppearance:
            return type(cmd.panes) is dict and type(cmd.ident) is int
        if type(getattr(cmd, "after", None)) is not tuple or not cmd.after:
            return False
        for style in (self.scene.display_style, cmd.after[0]):
            if type(style) is not workbench_appearance.Style:
                return False
            if "copy" in vars(style) or "to_dict" in vars(style):
                return False
        return True

    def _objects_before(self, cmd=None):
        # Recheck on redo. The command, its members or followers may
        # have changed since it was first put on the history stack.
        if self._display_only(cmd):
            return None
        return super()._objects_before(cmd)

    def __init__(self, scene):
        super().__init__(scene)
        self._base_state = self._last_state = 0

    @property
    def state(self):
        if self.undo_stack:
            return self.undo_stack[-1]._workbench_state
        return self._base_state

    def execute(self, command):
        before = self.state
        if not super().execute(command):
            return False
        if isinstance(command, (ReshareDefinitionCommand, ReshareInstanceCommand)) and command.inner:
            # Closing a component coalesces commands without adding a new
            # document state. Keep the two endpoints of the coalesced edit.
            command._workbench_parent = command.inner[0]._workbench_parent
            command._workbench_state = command.inner[-1]._workbench_state
        else:
            self._last_state += 1
            command._workbench_parent = before
            command._workbench_state = self._last_state
        self._base_state = self.undo_stack[0]._workbench_parent
        return True

    def clear(self):
        super().clear()
        self._last_state += 1
        self._base_state = self._last_state

    def set_limit(self, cap):
        self.max_steps = cap
        self._trim_undo()
        if self.undo_stack:
            self._base_state = self.undo_stack[0]._workbench_parent

    def _trim_undo(self):
        # Component edits are one pending command. Keep every inner step
        # and its stack index until the outermost definition is settled.
        if not any(level["share"] is not None for level in self.scene._edit_stack):
            super()._trim_undo()

    def redo(self):
        restored = super().redo()
        if restored:
            self.set_limit(self.max_steps)
        return restored


class Document(GroupEditMixin):
    """A FORMO scene and its existing edit history, independent of Qt widgets."""

    def __init__(self, path: Path | None = None, name: str = f"Untitled{DOCUMENT_SUFFIX}", *,
                 embedded_only=False):
        self.scene = Scene()
        self.history = WorkbenchHistory(self.scene)
        self.name = name
        self.api_generation = 0
        self.observer_scope = 0
        self.model_journal = _native.require().ModelJournal()
        self._loose_projection = {}
        self._translation_shape = None
        self._saved_view_pending = False
        self.outliner_selection = None
        self.group_sizes = {}
        self.reference_image_groups = set()
        self.instance_placements = {}
        self.loose_sizes = (0, 0)
        self.render_textures = set()
        self.has_texture_references = False
        self.face_ids = {}
        self.edge_ids = {}
        self._faces_by_id = self._edges_by_id = None
        self.restore_edge_ids = {}
        self.guide_ids = {}
        self.annotation_ids = {}
        self.view_ids = {}
        self._photo_states = {}
        self.current_view = None
        self.pane_views = {}
        self.clipboard = None
        self.material_assets = workbench_materials.MaterialAssets()
        self.photos = workbench_photo.Photos()
        self.bim_memo = {}
        self.sheets = workbench_sheets.Sheets()
        self.terrain_cache = None, {}
        self.pending_import = None
        self.pending_text = None
        if path is None:
            units.apply_units(self.scene, units.new_document_units(workbench_preferences()))
        else:
            igz.load_into(self.scene, path, embedded_only=embedded_only)
            pose = camera_home(self.scene.camera_home)
            hidden = {layer.name for layer in self.scene.layers if not layer.visible}
            hidden_objects = (
                {uid for uid, group in self.scene.groups_by_uid().items() if group.hidden}
                if any(view.hidden_objects is not None for view in self.scene.saved_views) else set()
            )
            self.current_view = next((view for view in self.scene.saved_views
                                      if set(view.hidden_layers) == hidden
                                      and (view.hidden_objects is None
                                           or set(view.hidden_objects) == hidden_objects)
                                      and workbench_annotations.matches_section(self.scene, view.section)
                                      and same_pose(pose, saved_view_pose(view))
                                      and workbench_appearance.matches_saved_appearance(self.scene, view)), None)
        self.pane_styles = workbench_appearance.stored_panes(self.scene.views_home)
        store = workbench_preferences()
        self.apply_document_preferences(document_preferences.saving(store), document_preferences.group_edit(store))

    def apply_document_preferences(self, save, edit):
        self.history.set_limit(save["undo_steps"])
        self.edit_preferences = edit
        self.scene.hide_similar_components = edit["hide_similar"]

    def close(self):
        self.sheets.raster.close()
        self.close_import()
        self.close_delivery()

    def close_import(self):
        if self.pending_import is not None:
            self.pending_import.close()
            self.pending_import = None

    delivery_job = None

    def close_delivery(self):
        if self.delivery_job is not None:
            self.delivery_job.close()
            self.delivery_job = None

    @staticmethod
    def pane(args):
        slot = args.get("pane")
        return slot if type(slot) is int and slot in (0, 2, 3) else None

    # The same context transitions as Qt, without viewport notifications.
    def begin_group_edit(self, group):
        previous = self.scene.edit_group
        try:
            super().begin_group_edit(group)
        finally:
            # Invalidate waits even if the client misses the entire edit session.
            if previous is None and self.scene.edit_group is not None:
                self.observer_scope += 1

    def _leave_group_edit(self, todos, notify=True):
        super()._leave_group_edit(todos, notify)
        # Leaving an unchanged component does not execute a reshare command.
        self.history.set_limit(self.history.max_steps)

    def flash_status(self, *_args):
        pass

    def update(self):
        pass

    def notify_scene_changed(self):
        pass

    @property
    def context_groups(self):
        group = self.scene.edit_group
        return self.scene.groups if group is None else group.children

    def parse_values(self, args):
        if not isinstance(args, dict):
            raise ValueError("Expected measurement values.")
        kind = args.get("kind")
        fields = args.get("values")
        if (kind not in ("length", "angle") or not isinstance(fields, list)
                or not 1 <= len(fields) <= 3
                or any(not isinstance(text, str) or len(text) > 150 for text in fields)):
            raise ValueError("Expected one to three length or angle values.")
        choice = units.model_units_of(self.scene)
        unit = choice["length"] if kind == "length" else units.unit_setting("angle", choice)
        result = [units.parse(text, kind, unit=unit) for text in fields]
        return {"values": [field.value if field.ok else None for field in result]}

    @property
    def revision(self):
        return f"{self.scene.document_id}-{self.api_generation}"

    def _metadata(self, session, appearance, *, include_panes, terrain_groups=None):
        scene = self.scene
        unit_settings = units.model_units_of(scene)
        annotations = workbench_annotations.snapshot(self, unit_settings)
        site = workbench_site.snapshot(scene)
        if site["paths"] and scene.edit_group is None:
            # Match the site overlay order, including legacy paths without a
            # UID. Never use a mutable list index as a destructive command ID.
            site["eraser_ids"] = [
                workbench_annotations._id(self, path, "geopath")
                if scene.entity_visible(path) and scene.entity_selectable(path) else None
                for path in scene.geo_paths if path.terrain_uid is None
            ]
        selected = [obj.uid if isinstance(obj, Group) else self.face_ids.get(obj)
                    or self.edge_ids.get(obj) for obj in scene.selection]
        selected = [ident for ident in selected if ident is not None]
        views = []
        # Keep numeric fits for one generation of saved views, never image
        # bytes or references to a mutable photo or view.
        photo_states = self._photo_states, {}
        for view in scene.saved_views:
            if view not in self.view_ids:
                self.view_ids[view] = uuid4().hex
            row = {"id": self.view_ids[view], "name": view.name, "folder": view.folder,
                   "camera": saved_view_pose(view, photo_states=photo_states)}
            if view.photo is not None:
                row["photo"] = workbench_photo.info(view.photo)
            views.append(row)
        self._photo_states = photo_states[1]
        return {
            "session": session, "name": self.name, "selected": next(iter(selected), None),
            "selection": selected, "can_paste": self.clipboard is not None,
            "history_state": self.history.state,
            "north_deg": scene_north_deg(scene),
            "outliner_selection": self.outliner_selection,
            "can_group": not editing_inside_component(scene),
            "solid_tools_available": workbench_solids.available(),
            "layers": workbench_drafting.layer_snapshots(scene),
            "drafting": workbench_drafting.library(scene),
            "active_layer": layers.active_layer(scene), "views": views,
            "scene_folders": [
                {"name": folder, "parent": parent}
                for folder, parent in scene_folders.relationships(scene).items()
            ],
            "annotations": annotations,
            "animation": asdict(scene.animation),
            "appearance": workbench_appearance.snapshot(scene, appearance),
            "sheets": self.sheets.summary(scene, self.view_ids),
            "terrain": workbench_terrain.snapshot(self, groups=terrain_groups),
            "site": site,
            "units": {"settings": unit_settings, "length": units.length_format(unit_settings),
                      "angle_hint": units.fmt_angle_with(math.pi / 4, unit_settings)},
            "current_view": (self.view_ids.get(self.current_view)
                             if self.current_view in scene.saved_views else None),
            "views_home": views_wire(scene.views_home),
            **({"pane_appearance": workbench_appearance.pane_snapshot(scene, self.pane_styles)}
               if include_panes else {}),
            "pane_views": {slot: self.view_ids[view] for slot, view in self.pane_views.items()
                           if view in self.view_ids and view in scene.saved_views},
            "edit_path": [level["group"].name for level in scene._edit_stack],
            "edit_ids": [level["group"].uid for level in scene._edit_stack],
            "materials": [self.material_assets.row(mat)
                          for mat in scene.materials.values()],
            "can_undo": bool(self.history.undo_stack), "can_redo": bool(self.history.redo_stack),
        }

    def _instance_placement(self, group, *, editable=None):
        if self.scene.edit_group is not None or group.xform is None:
            return None
        if editable is None:
            editable = self.scene.entity_display_state(group)[1]
        if not editable:
            return None
        # A singular child does not switch winding with a mirrored parent.
        # Keep such trees on the authoritative primitive path.
        for _, matrix in visible_placements(self.scene, group):
            if (not matrix.isAffine() or not matrix.inverted()[1]
                    or not all(map(math.isfinite, matrix.data()))):
                return None
        return group.xform.data()  # column-major, like glam::Mat4::from_cols_array

    def _calibrate_placements(self, changed_groups, prototypes=()):
        if _native.qt_hypot(calibrate=False) is not None:
            return True
        # On a cold process the full Qt calibration costs about as much as
        # projecting 4,000 ordinary faces directly. Count unique mesh faces
        # in the requested placements without opening deferred geometry.
        seen = set()
        total = 0
        for group in self.context_groups:
            # These visible placements have no children. A previous occurrence
            # of the same mesh already contributed every face it can add.
            if prototypes and group in prototypes and group.mesh in seen:
                continue
            if ((changed_groups is None or group.uid in changed_groups)
                    and self.scene.entity_visible(group)):
                # The root is already visible. Walk the tree only for nested groups.
                parts = ((part for part, _ in visible_placements(self.scene, group))
                         if group.children else (group,))
                for part in parts:
                    if part.mesh not in seen:
                        seen.add(part.mesh)
                        total += face_count(part.mesh)
                        if total >= 4096:
                            return True
        return False

    def transformed_groups(self, command, *, placements_only=False):
        # Opening cutters can also edit their host mesh. Section caps and terrain
        # contours depend on the surrounding model and cannot be spliced by group.
        if (command is None or getattr(command, "_followers", None)
                or self.scene.edit_group is not None
                or getattr(command, "_history_mesh", None) is not self.scene.mesh
                or workbench_annotations.cut_planes(self.scene)):
            return None
        if isinstance(command, workbench_model_api.ModelBatch):
            if not command.moved:
                return None
            groups = command.moved
        else:
            steps = command.commands if isinstance(command, CompoundCommand) else [command]
            if not steps or not all(isinstance(step, (MoveGroupCommand, RotateGroupCommand,
                                                      ScaleGroupCommand)) for step in steps):
                return None
            groups = [step.group for step in steps]
        ids = {group.uid for group in groups}
        # Image corners are world coordinates, outside the spliced mesh buffers.
        if (not ids.issubset(self.group_sizes) or not ids.isdisjoint(self.reference_image_groups)
                or workbench_terrain._terrain_groups(self.scene)):
            return None
        if placements_only:
            # Both the previously emitted placement and its replacement must
            # be usable. Moving even the sole instance keeps its prototype.
            return ids if ids.issubset(self.instance_placements) and all(
                self._instance_placement(group) is not None for group in groups) else None
        # With no surviving primitives or image assets, a splice costs more
        # than the ordinary complete mesh at both ends of the connection.
        if (self.loose_sizes == (0, 0) and not self.render_textures
                and not self.scene.display_style.watermarks
                and not any(state[0].watermarks for state in self.pane_styles.values())
                and all(ident in ids or sizes == (0, 0) for ident, sizes in self.group_sizes.items())):
            return None
        return ids

    def translation_groups(self, args):
        """Flat independent groups whose world vertices MoveGroupCommand translates directly."""
        ids = args.get("ids")
        scene = self.scene
        groups = scene.groups
        if (self._saved_view_pending or args.get("copy", False)
                or not isinstance(ids, list) or len(ids) != len(groups)
                or len(groups) < 2 or not all(isinstance(key, str) for key in ids)
                or set(ids) != self.group_sizes.keys() or scene.edit_group is not None
                or scene.mesh.vertices or scene.guides or scene.dimensions or scene.text_labels
                or scene.section_planes or scene.section_boxes or self.has_texture_references
                or scene.display_style.watermarks
                or any(style.watermarks for style, _, _ in self.pane_styles.values())
                or workbench_terrain._terrain_groups(scene)):
            return None
        if (len({group.mesh for group in groups}) != len(groups)
                or any(group.xform is not None or group.children or group.images
                       or (group.axes is not None and not group.axes.isAffine())
                       or not scene.entity_selectable(group) or not scene.entity_visible(group)
                       for group in groups)):
            return None
        return groups

    def translation_shape(self, groups):
        # f32 addition can collapse a sliver or change a polygon's diagonal.
        # Compare the exporter's retained corner indices and edge normals. The
        # preceding confirmed result is already the next move's starting shape.
        import numpy as np
        styles = (self.scene.display_style, *(v[0] for v in self.pane_styles.values()))
        edge_effects = any(map(workbench_appearance.edge_effects_enabled, styles))
        key = (self.api_generation, self.scene.version, edge_effects)
        if self._translation_shape is not None and self._translation_shape[0] == key:
            return self._translation_shape[1]
        faces = [face for group in groups for face in group.mesh.faces]
        # At the root a Face can be hidden by its tag or by Hide on the face.
        # Section boxes and edit context are excluded by translation_groups.
        layers_visible = all(layer.visible for layer in self.scene.layers)
        from itertools import chain
        visible = [face for face in faces
                   if not face.interior and (not self.scene._face_hidden(face) if layers_visible
                                             else self.scene.entity_visible(face))]
        # Incident polygon loops reuse the same Qt vertices. Read only vertices
        # of exported surfaces. The shape helper still handles hole loops.
        corners = dict.fromkeys(chain.from_iterable(face.loop for face in visible))
        for vertex in corners:
            corners[vertex] = vertex.position.toTuple()
        coordinates = corners.__getitem__
        shapes = {face: _face_shape(face, tuple(map(coordinates, face.loop))) for face in visible}
        digest = hashlib.sha256()
        if shapes:
            kept, offsets = _placement_indices(shapes, calibrate=self._calibrate_placements(None))
            digest.update(offsets)
            digest.update(kept)
        if edge_effects:
            # edge_normal_sign also uses each hole's winding relative to the outer loop.
            normals = [f.normal().toTuple() for f in faces]
            normals.extend(Face(h).normal().toTuple() for f in faces for h in f.hole_loops)
            digest.update(np.asarray(normals, dtype=np.float32))
        signature = digest.digest()
        self._translation_shape = key, signature
        return signature

    def _prototype_candidates(self):
        """Map eligible placements to finite, translation-only matrices."""
        axes = (1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0)
        members = {}
        poses = {}
        for group in self.scene.groups:
            if (not group.is_component() or group.children or group.material
                    or group.images or group.billboard or workbench_terrain._entry(group) is not None
                    or not self.scene.entity_display_state(group)[1]):
                continue
            pose = group.xform.data()
            if (tuple(pose[:12]) != axes or pose[15] != 1
                    or not all(map(math.isfinite, pose[12:15]))):
                continue
            poses[group] = pose
            members[group.mesh] = members.get(group.mesh, 0) + 1
        return {group: pose for group, pose in poses.items() if members[group.mesh] > 1}

    def snapshot(self, session: str, *, metadata_only=False, changed_groups=None,
                 placement_only=False, prototypes=False, _wire=False) -> dict:
        scene = self.scene
        appearance = workbench_appearance.render(scene)
        aids = workbench_appearance.modeling_aids(scene)
        by_layer = layers.layer_paint(scene) if aids["color_by_layer"] else None
        if metadata_only:
            return self._metadata(session, appearance, include_panes=False)
        full = changed_groups is None
        if full:
            self.reference_image_groups.clear()
            self.instance_placements = {}
            self._faces_by_id = self._edges_by_id = None
            self.face_ids = {face: (self.face_ids.get(face) or f"face-{uuid4().hex}")
                             for face in scene.mesh.faces}
            active_edges = scene.mesh.edges
            edge_flags = _active_edge_flags(scene, active_edges, self.edge_ids)
            self.edge_ids = {edge: (self.edge_ids.get(edge) or f"edge-{uuid4().hex}")
                             for i, edge in enumerate(active_edges)
                             if (editable_edge(scene, edge) if edge_flags is None else edge_flags[i] & 2)}
            self.guide_ids = {guide: (self.guide_ids.get(guide) or f"guide-{uuid4().hex}")
                              for guide in scene.guides if scene.entity_selectable(guide)}
        objects, triangles, edges = [], [], []
        textures = {}
        surface_assets = {}
        planar_axes = {}
        groups = []
        instance_groups = []
        face_outlines = []
        unoutlined_faces = set()
        edge_effects = (workbench_appearance.edge_effects_enabled(scene.display_style)
                        or any(workbench_appearance.edge_effects_enabled(state[0])
                               for state in self.pane_styles.values()))
        face_normals, windings = {}, {}
        paints_by_color = {}
        prototype_candidates = (self._prototype_candidates()
                                if prototypes and full and not placement_only and by_layer is None
                                and scene.edit_group is None
                                and not edge_effects and not workbench_annotations.cut_planes(scene)
                                else {})
        prototype_rows = []
        prototype_placements = []
        prototype_indices = {}
        prototype_bounds = {}

        def paint_for(attrs):
            rgb = attrs.get("color") or DEFAULT_FACE_COLOR
            key = (*rgb[:3], attrs.get("opacity", 1.0))
            if key not in paints_by_color:
                paints_by_color[key] = face_paint(attrs)
            return paints_by_color[key]

        def local_normal(face):
            if face not in face_normals:
                face_normals[face] = face.normal()
            return face_normals[face]

        def placed_normals(matrix):
            if not edge_effects or matrix is None:
                return local_normal
            normal_matrix = matrix.inverted()[0].transposed()
            normals = {}

            def placement_normal(face):
                if face not in normals:
                    normals[face] = normal_matrix.mapVector(local_normal(face))
                return normals[face]

            return placement_normal

        def object_state(entity, visible, editable):
            # An invisible object can also be on a disabled layer. Only an
            # explicit Hide is exported in the object's own hidden field.
            return {"layer": layers.layer_of(entity),
                    "hidden": not visible and scene.entity_hidden(entity),
                    "locked": bool(getattr(entity, "locked", False)),
                    "editable": editable}

        layer_fills = workbench_annotations.uses_layer_fills(scene)
        plain_styles = by_layer is None and not layer_fills and not edge_effects
        indexed = _wire and full and bool(scene.groups) and not placement_only and plain_styles
        batch_edges = (_wire and full and edge_flags is not None
                       and len(active_edges) >= 1024 and not edge_effects)
        if indexed:
            triangles, edges = _DrawingRows(False), _DrawingRows(True)
        elif batch_edges:
            edges = _DrawingRows(True)
        edit_mode = self.edit_preferences["mode"]
        edit_fade = self.edit_preferences["fade_strength"] / 100.0 if edit_mode == "fade" else 0.0

        def faded_paint(paint):
            return {"color": [round(v * (1.0 - edit_fade) + 235 * edit_fade)
                              for v in paint["color"][:3]] + [255]}

        def texture_axes(surface, face):
            if surface.get("uvw"):
                return face_uv_axes(surface, None)
            normal = local_normal(face)
            sw, sh = surface.get("sw", 1.0), surface.get("sh", 1.0)
            rot = surface.get("rot", 0.0)
            if (type(sw) not in (int, float) or type(sh) not in (int, float)
                    or type(rot) not in (int, float)):
                return face_uv_axes(surface, normal)
            # A signed zero in the normal can change the projected zero.
            # Every other field in the planar map uses a nonzero default.
            key = (struct.pack("=3f", *normal.toTuple()), sw, sh, rot)
            if key not in planar_axes:
                planar_axes[key] = face_uv_axes(surface, normal)
            return planar_axes[key]

        def face_texture(surface, face):
            texture_id, axes = None, None
            if surface and (path := surface.get("path")):
                if path not in surface_assets:
                    surface_assets[path] = texture_asset(path)
                if (asset := surface_assets[path]) is not None:
                    try:
                        axes = texture_axes(surface, face)
                    except (IndexError, TypeError, ValueError, ZeroDivisionError):
                        axes = None
                    if axes:
                        texture_id, data = asset
                        textures[texture_id] = data
                        gu, cu, gv, cv = axes
                        mode = _native.qt_hypot(calibrate=len(loose_faces) >= 1024)
                        if mode is not None:
                            gu, gv = gu.toTuple(), gv.toTuple()
                        axes = (gu, cu, gv, cv, mode)
            return texture_id, axes

        def apply_texture(wire, tri, points, mapping):
            texture_id, (gu, cu, gv, cv, mode) = mapping
            if mode is None:
                dot = QVector3D.dotProduct
                uv = _native.native.texture_triangle_dots(
                    [(dot(gu, p), dot(gv, p)) for p in tri], cu, cv)
            else:
                uv = _native.native.texture_triangle(points, gu, cu, gv, cv, mode)
            if uv is not None:
                wire["texture"], wire["uv"] = texture_id, uv

        def add_face(face, ident, paint, matrix=None, *, outside=False, layer=None, tris=None,
                     rows=triangles, point_tuple=QVector3D.toTuple):
            if by_layer is not None and not outside:
                palette = by_layer["by_layer"]
                paint = {**by_layer, "color": palette.get(layer, by_layer["color"])}
            attrs = effective_attrs(face.attrs, paint) or {}
            front_paint = paint_for(attrs)
            washed = outside and edit_fade > 0
            mapping = face_texture(attrs.get("texture") if not washed else None, face)
            back = attrs.get("back")
            separate_back = isinstance(back, dict) and bool(back) and not washed
            if separate_back:
                back_mapping = face_texture(back.get("texture"), face)
                back_paint = paint_for(back)
            shared_back = washed or not back_is_default(attrs)
            mirrored = matrix is not None and matrix.determinant() < 0
            if washed:
                front_paint = faded_paint(front_paint)
            if tris is None:
                tris = export_triangles(face, local_normal(face) if edge_effects else None)
            for tri in tris:
                if mirrored:
                    tri = (tri[0], tri[2], tri[1])
                if point_tuple is None:
                    points = list(tri)
                else:
                    points = [point_tuple(p) if matrix is None else matrix.map(p).toTuple() for p in tri]
                wire = {"points": points, **front_paint, "object": ident,
                        **({"outside": True} if outside else {})}
                if mapping[1] is not None or (separate_back and back_mapping[1] is not None):
                    # Placement points in the wire have already moved, while
                    # both texture maps refer to the prototype coordinates.
                    local = points if matrix is None else [p.toTuple() for p in tri]
                    if mapping[1] is not None:
                        apply_texture(wire, tri, local, mapping)
                if separate_back:
                    wire["back"] = dict(back_paint)
                    if back_mapping[1] is not None:
                        apply_texture(wire["back"], tri, local, back_mapping)
                elif shared_back:
                    wire["back"] = True
                if layer_fills:
                    face_layer = layers.layer_of(face)
                    wire["_section_layer"] = ((layer or face_layer)
                                              if face_layer == layers.DEFAULT_LAYER else face_layer)
                rows.append(wire)

        def add_edge(edge, ident, matrix=None, *, normal_at=local_normal, outside=False,
                     copy_faces=(), rows=edges, edge_identity=True, locked_owner=None,
                     point_tuple=QVector3D.toTuple):
            if edge.hidden or (edge.soft and not edge_effects):
                if scene.show_hidden_geometry and not outside:
                    points = [point_tuple(p) if matrix is None else matrix.map(p).toTuple()
                              for p in (edge.a, edge.b)]
                    rows.append({"points": points, "object": None, "ink": [144, 144, 144],
                                 "decorative": True})
                return
            points = [point_tuple(p) if matrix is None else matrix.map(p).toTuple()
                      for p in (edge.a, edge.b)]
            wire = {"points": points, "object": ident}
            if locked_owner is not None:
                wire["locked_owner"] = locked_owner
            if copy_faces:
                wire["copy_faces"] = copy_faces
            if edge_effects:
                faces = edge.faces
                if len(faces) != 2:
                    wire["boundary"] = True
                if faces:
                    first = normal_at(faces[0])
                    second = normal_at(faces[1]) if len(faces) > 1 else first
                    wire["normals"] = (first.toTuple(), (second * edge_normal_sign(edge, windings)).toTuple())
                if edge.soft:
                    wire["soft"] = True
            if outside:
                wire["outside"] = True
                wire["outside_fade"] = round(edit_fade * 255)
            if (edge_identity and not outside and matrix is None
                    and (edge_id := self.edge_ids.get(edge)) is not None):
                wire["id"] = edge_id
                if edge.curve is not None:
                    wire["curve"] = str(edge.curve)
            rows.append(wire)

        editing = scene.edit_group
        active_paint = next((level["group"].material for level in reversed(scene._edit_stack)
                             if level["group"].material), None)
        # The active mesh owns these QVector3D positions throughout this
        # snapshot. Share immutable coordinates across its triangle, outline
        # and edge rows. Transformed placements have their own coordinates.
        coordinates = {}

        def mesh_point(p):
            key = id(p)
            if key not in coordinates:
                coordinates[key] = p.toTuple()
            return coordinates[key]

        loose_faces = scene.mesh.faces if full else ()
        nonplanar = set()
        # Use the same Rust triangulation and export area filter as placements.
        # Membership, including an empty triangle list, records visibility.
        # Reuse these rings for bounds and the editable wire. A shared vertex
        # crosses the Qt/Python boundary just once for the active mesh.
        loose_shapes = {}
        editable_faces = {}
        face_flags = _active_face_flags(scene, loose_faces)
        for index, face in enumerate(loose_faces):
            if face.interior:
                continue
            if face_flags is None:
                visible, editable = scene.entity_display_state(face)
            else:
                visible, editable = face_flags[index] & 1, face_flags[index] & 2
            if visible:
                loose_shapes[face] = ([mesh_point(v.position) for v in face.loop],
                                      [[mesh_point(v.position) for v in ring] for ring in face.hole_loops])
                if editable:
                    editable_faces[face] = self.face_ids[face]
        # The calibrated texture path consumes coordinates too. Keep Qt
        # points for live readers and for dot products on other builds.
        captured = (face_flags is not None and _native.qt_hypot is _QT_HYPOT
                    and _native.qt_hypot(calibrate=False) is not None)
        # Ordinary QVector3D positions are already float32. For the private
        # reply, reuse the outer rings that triangulation has just packed.
        face_bounds = ({} if _wire and face_flags is not None and _can_bound_faces(self, loose_shapes)
                       else None)
        loose_triangles = _triangles_from_shapes(
            loose_shapes, calibrate=_edit_calibration(loose_faces, face_flags), nonplanar=nonplanar,
            projection_cache=self._loose_projection, coordinates=captured,
            **({"face_bounds": face_bounds} if face_bounds is not None else {}))
        for i, face in enumerate(loose_faces, 1):
            if face.interior:
                continue
            ident = self.face_ids[face]
            tris = loose_triangles.get(face)
            if tris is None:
                outer = [mesh_point(v.position) for v in face.loop]
            else:
                outer, holes = loose_shapes[face]
            state = object_state(face, tris is not None, face in editable_faces)
            objects.append({"id": ident, "name": f"Face {i}", "kind": "face",
                            "material": face.attrs.get("mat"),
                            **({"texture_sides": texture_sides}
                               if any(texture_sides := workbench_texture_position.sides(face)) else {}),
                            "bounds": (face_bounds[face] if face_bounds and tris is not None
                                       and bounds is _BOUNDS else bounds(outer)), **state})
            if tris is None:
                continue
            add_face(face, ident if state["editable"] else None, active_paint, tris=tris,
                     point_tuple=None if captured else mesh_point)
            if state["editable"]:
                if face not in nonplanar:
                    face_outlines.append({"object": ident, "loops": [outer, *holes]})
                else:
                    unoutlined_faces.add(ident)
        cuts = workbench_annotations.cut_planes(scene) if full and scene.mesh.edges else ()
        clipped_loose = bool(cuts)
        circle_centers, chains, seeds = [], {}, {}
        restore_edges, restore_ids = [], {}
        # Ordinary lines need only immutable points, the first editable
        # radial owner and the edge ID. Keep custom reads in visit order.
        wire_edges = scene.mesh.edges if full else ()
        packed = None
        if (batch_edges and face_flags is not None and not clipped_loose and not unoutlined_faces
                and wire_edges is active_edges and _plain_snapshot_tables(self)
                and type(self.restore_edge_ids) is dict and not self.restore_edge_ids
                and type(self.edge_ids) is dict and len(self.edge_ids) == len(active_edges)
                and id is _POSITION_ID and standard_edge_reads()):
            try:
                packed = _native.native.ActiveEdges.capture(
                    active_edges, self.edge_ids, editable_faces, coordinates, (Edge, Vertex, Face))
            except AttributeError:
                # Missing slots must fail at their original position.
                pass
            if packed is not None:
                edges.placement(packed, len(active_edges))
        for edge in wire_edges if packed is None else ():
            # Fit the full chain, starting at its first visible edge in mesh order.
            if edge.curve is not None:
                chains.setdefault(edge.curve, []).append(edge)
            # Keep the identity of a hardened seam for Undo. Only publish
            # currently restorable seams, and drop edges no longer in the mesh.
            if edge in self.restore_edge_ids:
                restore_ids[edge] = self.restore_edge_ids[edge]
            # IDs are only assigned to visible, selectable edges above.
            if edge in self.edge_ids or scene.entity_visible(edge):
                if edge.curve is not None:
                    seeds.setdefault(edge.curve, edge)
                # The Ctrl+Shift eraser alone can pick hidden and softened seams.
                if (edge.soft or edge.hidden) and scene.entity_selectable(edge):
                    key = restore_ids[edge] = restore_ids.get(edge) or f"seam-{uuid4().hex}"
                    restore_edges.append({"points": [mesh_point(edge.a), mesh_point(edge.b)], "id": key,
                                          **({"curve": str(edge.curve)} if edge.curve is not None else {})})
                ident = next((editable_faces[f] for f in edge.faces if f in editable_faces), None)
                # A second selectable owner normally supplies its own outline.
                # After section clipping, its original loop no longer matches the visible edge.
                others = ()
                if len(edge.faces) > 1 and (unoutlined_faces or clipped_loose):
                    others = [other for f in edge.faces
                              if (other := editable_faces.get(f)) is not None
                              and other != ident and (other in unoutlined_faces or clipped_loose)]
                add_edge(edge, ident, copy_faces=others, point_tuple=mesh_point)

        if seeds:
            from core.curve_segments import curve_center
            for key, edge in seeds.items():
                center = curve_center(scene.mesh, edge, chain=chains[key])
                if center is not None and all(plane.side(center) <= 1e-6 for plane in cuts):
                    circle_centers.append(center.toTuple())
        if full:
            self.restore_edge_ids = restore_ids
            if clipped_loose and restore_edges:
                _, restore_edges = workbench_annotations.clip(scene, [], restore_edges)
        shared_triangles = {}
        calibrate = not placement_only and self._calibrate_placements(changed_groups, prototype_candidates)

        def plain_mesh(mesh, ident, paint, matrix, outside, prepared):
            # A closed, unpainted group has no individual element handles.
            if (type(mesh) is DeferredMesh and matrix is None and not paint
                    and plain_styles
                    and (outside or (prepared is not None and ident is not None and editing is None))):
                return _plain_placement(mesh, calibrate=calibrate, plan=prepared)

        def plain_style(ident, outside):
            color = paint_for({})
            washed = outside and edit_fade > 0
            surface = dict(faded_paint(color) if washed else color, object=ident)
            stroke = {"object": ident}
            if outside:
                surface["outside"] = True
                stroke.update(outside=True, outside_fade=round(edit_fade * 255))
            if washed:
                surface["back"] = True
            return surface, stroke

        # All unpainted placements in a reply share at most two styles.
        # Re-evaluate them on the next reply, including changed edit fades.
        wire_styles = {}
        translated = {}

        def write_drawing(plain, ident, outside):
            if indexed:
                styles = wire_styles.get(outside)
                if styles is None:
                    styles = wire_styles[outside] = plain_style(None, outside)
                run = (plain, ident, styles)
                triangles.placement(run, plain.triangle_count)
                edges.placement(run, plain.edge_count)
            else:
                surface, stroke = plain_style(ident, outside)
                tris, lines = plain.points()
                triangles.extend({"points": row, **surface} for row in tris)
                edges.extend({"points": row, **stroke} for row in lines)

        translate_visible = plain_styles and type(scene) is Scene and "entity_visible" not in vars(scene)

        def visible_template(mesh, faces):
            # One visibility pass per shared mesh and response, outside
            # the active edit. No individual edge IDs or special effects.
            if (all(type(f) is Face and not f.attrs for f in faces)
                    and all(type(e) is Edge for e in mesh.edges)):
                point = QVector3D.toTuple
                tris = [[point(p) for p in tri] for rows in faces.values() for tri in rows]
                lines = [(point(e.a), point(e.b)) for e in mesh.edges
                         if scene.entity_visible(e) and not e.hidden and not e.soft]
                return _native.native.TranslatedDrawing.from_rows(tris, lines)

        def add_mesh(mesh, ident, paint, matrix, *, outside=False, layer=None, shared=False,
                     locked_owner=None, prepared=None, plain=None,
                     face_writer=add_face, edge_writer=add_edge):
            if plain is not None:
                default = scene.layer(layers.DEFAULT_LAYER)
                if default is None or default.visible:
                    write_drawing(plain, ident, outside)
                return
            normal_at = placed_normals(matrix) if edge_effects else local_normal
            faces = shared_triangles.get(mesh)
            if faces is None:
                if full and prepared is None:
                    _prepare_placement_mesh(mesh)
                faces = placement_triangles((face for face in mesh.faces
                                             if not face.interior and scene.entity_visible(face)),
                                            calibrate=calibrate)
                if shared:
                    shared_triangles[mesh] = faces
            elif (outside and shared and translate_visible and not paint
                  and type(matrix) is QMatrix4x4 and not vars(matrix) and type(mesh) is Mesh):
                if mesh not in translated:
                    translated[mesh] = visible_template(mesh, faces)
                template = translated[mesh]
                if template is not None and (drawing := template.at(matrix.data())) is not None:
                    write_drawing(drawing, ident, outside)
                    return
            for face, tris in faces.items():
                face_writer(face, ident, paint, matrix, outside=outside, layer=layer, tris=tris)
            for edge in mesh.edges:
                if scene.entity_visible(edge):
                    edge_writer(edge, ident, matrix, normal_at=normal_at, outside=outside,
                                locked_owner=locked_owner)

        # Reference photos are independent of mesh topology, clipping and selection.
        images = []

        def add_reference(image, matrix=None, owner=None):
            # A pathless placeholder affects group bounds but cannot supply a texture.
            if not image.path or not scene.entity_visible(image):
                return
            if image.path not in surface_assets:
                surface_assets[image.path] = texture_asset(image.path)
            if asset := surface_assets[image.path]:
                key, data = asset
                textures[key] = data
                corners = [(matrix.map(p) if matrix is not None else p).toTuple()
                           for p in image.corners()]
                images.append({"texture": key, "corners": corners, "opacity": image.opacity,
                               "snap": not image.locked and scene.entity_selectable(owner or image)})

        if full:
            if editing is None or edit_mode != "hide":
                for image in scene.image_planes:
                    add_reference(image)
            if editing is not None:
                for image in editing.images:
                    add_reference(image)

        def add_placement(group, ident, *, outside=False, skip=(), locked_owner=None,
                          prepared=None):
            if outside and group.xform is not None and not group.children and not group.images:
                # The caller has already checked root visibility. Neither
                # paint nor a transform is inherited above a top-level group.
                if group not in skip:
                    add_mesh(group.mesh, ident, group.material or None, group.xform,
                             outside=True, layer=layers.layer_of(group) if layer_fills else None,
                             shared=True)
                return
            paints = {part: paint for part, _, paint in
                      iter_painted_placements(group, paint=None if outside else active_paint)}
            siblings = None
            candidate = None
            pending = None
            walk = visible_placements
            for part, matrix, layer in walk(scene, group, with_layer=True):
                if part not in skip:
                    if siblings is not None and (drawing := siblings.at(matrix.data())) is not None:
                        write_drawing(drawing, ident, False)
                        continue
                    if full and part.images:
                        self.reference_image_groups.add(group.uid)
                        for image in part.images:
                            add_reference(image, matrix, group)
                    plan = prepared if part is group else None
                    plain = plain_mesh(part.mesh, ident, paints[part], matrix, outside, plan)
                    add_mesh(part.mesh, ident, paints[part], matrix, outside=outside, layer=layer,
                             locked_owner=locked_owner, prepared=plan, plain=plain,
                             shared=part.xform is not None)
                    if (part is group and indexed and not outside and walk is _CHILD_WALK
                            and type(ident) is str and locked_owner is None):
                        # Never scan an unrelated child tree after a callback
                        # has replaced the one the iterator is walking.
                        try:
                            candidate = _sibling_mesh(scene, group, paints, matrix)
                            if type(candidate) is DeferredMesh:
                                pending = group.children, matrix
                        except AttributeError:
                            # Incomplete hidden children need not be visited.
                            candidate = None
                    elif candidate is not None:
                        # The first visible sibling used the ordinary path.
                        # The remaining rows have the same style and owner.
                        if pending is None or _loaded_siblings(scene, group, paints, part, candidate, pending):
                            faces = shared_triangles.get(candidate)
                            # A deferred reader can remove a face while its
                            # first triangles are being collected. Reuse only
                            # faces covered by the post-load slot checks.
                            if (faces is not None and (pending is None or
                                    set(map(_POSITION_ID, faces)).issubset(map(_POSITION_ID, candidate.faces)))):
                                siblings = visible_template(candidate, faces)
                        candidate = None

        def bounds_at(mesh, pose):
            # The first old placement asks while DeferredMesh is still lazy. A later
            # placement observes its materialized vertices, so recompute at most once.
            cached = prototype_bounds.get(mesh)
            if cached is None or cached[0] is not type(mesh):
                points = _local_points(mesh)
                local_bounds = _native.native.placement_bounds(points) if points is not None else None
                cached = type(mesh), local_bounds
                prototype_bounds[mesh] = cached
            if cached[1] is None:
                return None
            dx, dy, dz = pose[12:15]
            return [[x + dx, y + dy, z + dz] for x, y, z in cached[1]]

        def add_prototype(mesh, ident):
            item = prototype_indices.get(mesh)
            if item is None:
                local_triangles, local_edges = [], []
                add_mesh(mesh, None, None, None, shared=True,
                         face_writer=partial(add_face, rows=local_triangles),
                         edge_writer=partial(add_edge, rows=local_edges, edge_identity=False))
                counts = len(local_triangles), len(local_edges)
                index = None
                if any(counts):
                    index = len(prototype_rows)
                    for row in local_triangles:
                        del row["object"]
                    for row in local_edges:
                        del row["object"]
                    prototype_rows.append({"triangles": local_triangles, "edges": local_edges})
                item = index, counts
                prototype_indices[mesh] = item
            index, counts = item
            if index is not None:
                prototype_placements.append({"object": ident, "prototype": index,
                                             "triangles_at": len(triangles), "edges_at": len(edges)})
            return counts

        spans = []
        if full:
            self.loose_sizes = len(triangles), len(edges)
        old_tri, old_edge = self.loose_sizes
        sizes = {} if full else self.group_sizes.copy()
        world_axes = tuple(v.toTuple() for v in frame_axes(None)[1:])
        for group in self.context_groups:
            ident = group.uid
            if not full:
                old_tri_count, old_edge_count = self.group_sizes[ident]
                tri_start, edge_start = old_tri, old_edge
                old_tri += old_tri_count
                old_edge += old_edge_count
                if ident not in changed_groups:
                    continue
            begin_tri, begin_edge = len(triangles), len(edges)
            prototype_pose = prototype_candidates.get(group)
            # Prototype eligibility was tested in this same full snapshot.
            visible, editable = ((True, True) if prototype_pose is not None
                                 else scene.entity_display_state(group))
            state = object_state(group, visible, editable)
            flat = group.xform is None and not group.children
            preplanned = (full and not placement_only and visible and flat
                          and type(group.mesh) is DeferredMesh)
            # Use the validated plan for this snapshot only. It already has
            # the ordered, welded f64 positions needed for bounds.
            prepared = _prepare_placement_mesh(group.mesh) if preplanned else None
            plain = None
            if prepared is not None and not group.images and state["editable"]:
                plain = plain_mesh(group.mesh, ident, group.material or active_paint, None, False, prepared)
            if prototype_pose is not None:
                group_bounds = bounds_at(group.mesh, prototype_pose)
            elif plain is not None:
                group_bounds = plain.bounds()
            elif flat and not group.images:
                points = prepared.pos if prepared is not None else _local_points(group.mesh)
                group_bounds = _native.native.placement_bounds(points) if points is not None else None
            else:
                group_bounds = _sibling_bounds(group) if indexed and not flat else None
                if group_bounds is None:
                    group_bounds = _native.native.placement_bounds(placement_points(group))
            # The prototype test already proved the placement is a translation.
            # Component-local axes can still carry a rotation or a scale.
            frame = (None if prototype_pose is not None and group.axes is None
                     else group_frame(group))
            objects.append({"id": ident, "name": group.name, "kind": "group",
                            "material": (group.material or {}).get("mat"),
                            "bounds": group_bounds,
                            "axes": (list(world_axes) if frame is None else
                                     [v.toTuple() for v in frame_axes(frame)[1:]]),
                            "scale": (1.0, 1.0, 1.0) if frame is None else group_scale(group),
                            **state})
            if visible:
                if state["editable"]:
                    groups.append(ident)
                    if group.xform is not None:
                        instance_groups.append(ident)
                if not placement_only and prototype_pose is None:
                    owner, locked = (ident, None) if state["editable"] else (None, ident)
                    if prepared is not None and not group.images:
                        # A prepared root has no transform or children. Its
                        # paint and layer need no second tree walk.
                        add_mesh(group.mesh, owner, group.material or active_paint, None,
                                 layer=state["layer"], locked_owner=locked, prepared=prepared, plain=plain)
                    else:
                        add_placement(group, owner, locked_owner=locked, prepared=prepared)
            if (placement := prototype_pose if prototype_pose is not None
                             else self._instance_placement(group, editable=editable)) is not None:
                self.instance_placements[ident] = placement
            else:
                self.instance_placements.pop(ident, None)
            if placement_only:
                continue  # The confirmed primitive ranges and texture set are unchanged.
            # Group splices index the client-expanded arrays, even after a compact full reply.
            tri_count, edge_count = (add_prototype(group.mesh, ident) if prototype_pose is not None
                                     else (len(triangles) - begin_tri, len(edges) - begin_edge))
            sizes[ident] = (tri_count, edge_count)
            if not full:
                spans.append({"triangles": [tri_start, old_tri_count, tri_count],
                              "edges": [edge_start, old_edge_count, edge_count]})
        self.group_sizes = sizes
        if editing is not None and edit_mode != "hide":
            for face in scene.loose_mesh.faces:
                if not face.interior and scene.entity_visible(face):
                    add_face(face, None, None, outside=True)
            for edge in scene.loose_mesh.edges:
                if scene.entity_visible(edge):
                    add_edge(edge, None, outside=True)
            inside = {part for part, _, _ in iter_painted_placements(editing)}
            for group in scene.groups:
                if scene.entity_visible(group):
                    add_placement(group, None, outside=True, skip=inside)
        guides = []
        for guide in scene.guides if editing is None else ():
            if not scene.entity_visible(guide) or not guide.is_finite():
                continue
            circle = getattr(guide, "is_circle", False)
            wire = {"kind": "circle" if circle else ("line" if guide.is_line else "point"),
                    "position": guide.point.toTuple()}
            if (guide_id := self.guide_ids.get(guide)) is not None:
                wire["id"] = guide_id
            if guide.direction is not None:
                wire["direction"] = guide.direction.toTuple()
            if guide.origin is not None:
                wire["origin"] = guide.origin.toTuple()
            if circle:
                wire["radius"] = guide.radius
            guides.append(wire)
        # The inspector and the contours need the same tree, including hidden
        # terrain. Share only this walk. Scripts may change a group in place.
        terrain_groups = workbench_terrain._terrain_groups(scene) if full else None
        meta = self._metadata(session, appearance, include_panes=full, terrain_groups=terrain_groups)
        annotations = meta["annotations"]
        # A missing image can appear between moves and change the emitted UVs.
        # Keep references even when image decoding or mapping did not succeed.
        if full or surface_assets:
            self.has_texture_references = bool(surface_assets)
        if full:
            edges.extend(workbench_terrain.contours(self, groups=terrain_groups))
            triangles, edges = workbench_annotations.clip(scene, triangles, edges)
            meta["editable_edges"] = list(self.edge_ids.values())
            meta["outliner_groups"] = [
                {"id": group.uid, "name": group.name, "parent": parent.uid if parent else None,
                 "depth": depth, "hidden": group.hidden, "locked": group.locked,
                 "component": group.is_component(), "painted": bool(group.material),
                 "billboard": bool(group.billboard), "solid_text": workbench_solid_text.can_edit(group),
                 "layer": layers.layer_of(group), "material": (group.material or {}).get("mat")}
                for group, parent, depth in outliner.walk(scene.groups)
            ]
            self.render_textures = set(textures)
        elif placement_only:
            meta["placement_only"] = True
        else:
            meta["group_splices"] = spans
            # Stable content hashes identify assets already held by this revision's client.
            needed = {key: asset for key, asset in textures.items() if key not in self.render_textures}
            self.render_textures = self.render_textures.union(textures)
            textures = needed
        return {
            **meta,
            "objects": objects, "mesh": {"triangles": triangles, "edges": edges, "groups": groups,
                                         **({"instance_groups": instance_groups} if instance_groups else {}),
                                         **({"geometry_prototypes": prototype_rows,
                                             "prototype_placements": prototype_placements}
                                            if prototype_placements else {}),
                                         "appearance": appearance,
                                         "textures": textures,
                                         **({"reference_images": images} if full and images else {}),
                                         **({"restore_edges": restore_edges} if restore_edges else {}),
                                         **(workbench_appearance.render_watermarks(scene.display_style)
                                            if full else {}),
                                         "guides": guides, "face_outlines": face_outlines,
                                         "modeling_aids": aids,
                                         "dimensions": [{key: dim[key] for key in ("anchors", "line", "label", "id", "editable")}
                                                        for dim in annotations["dimensions"] if dim["visible"]],
                                         "text_labels": [{key: label[key] for key in ("anchor", "position", "text", "id", "editable")}
                                                         for label in annotations["labels"] if label["visible"]],
                                         "section_frames": [plane for plane in annotations["sections"] if plane["frame"]],
                                         "section_boxes": [box for box in annotations["boxes"] if box["frame"]],
                                         "circle_centers": circle_centers,
                                         "dimension_ends": annotations["style"]["ends"],
                                         "dimension_ink": {key: annotations["style"][key]
                                                           for key in ("font_size", "color")},
                                         "frames": {obj["id"]: obj["axes"] for obj in objects
                                                    if "axes" in obj},
                                         "drawing_frame": ([v.toTuple() for v in frame_axes(scene.drawing_frame)]
                                                           if editing is not None else None),
                                         "camera_home": camera_home(scene.camera_home)},
        }

    def _execute(self, command):
        if not self.history.execute(command):
            raise ValueError(self.history.last_rejected or self.history.last_error
                             or "The modeling command could not be applied.")

    def _bevel_plan(self, args):
        mesh = self.scene.mesh
        key = mesh, mesh._mut_serial, args
        if (cached := getattr(self, "_bevel_cache", None)) is not None and cached[0] == key:
            return cached[1]
        targets = args.get("targets")
        affect, measure, corners = (args.get(key) for key in ("affect", "measure", "corners"))
        segments, profile, shape = (args.get(key) for key in ("segments", "profile", "shape"))
        if (affect not in ("edges", "vertices") or measure not in MEASURES
                or corners not in CORNERS or type(segments) is not int or not 1 <= segments <= 64
                or type(profile) not in (int, float) or not 0 < profile < 1
                or not isinstance(targets, list) or len(targets) > 4096):
            raise ValueError("Choose valid bevel settings and targets.")
        if isinstance(shape, list):
            if len(shape) > 64 or not bevel_profiles.valid(shape):
                raise ValueError("Draw a profile between the two face endpoints.")
            shape = tuple(tuple(control) for control in shape)
        elif shape is not None and shape not in bevel_profiles.PRESETS:
            raise ValueError("Choose a bevel profile.")
        if shape is None:
            exponent = math.log(profile) / math.log(0.5)
            outline = [[math.cos(t) ** exponent, math.sin(t) ** exponent]
                       for t in (math.pi * i / 96 for i in range(49))]
        else:
            outline = bevel_profiles.sample(shape, max(segments, 32))
        size = self.parse_values({"kind": "length", "values": [args.get("amount")]})["values"][0]
        if size is None or not 0 < size < math.inf:
            return None, outline, "Enter a positive bevel size."
        if not targets:
            return None, outline, None
        if any(not isinstance(target, dict) or not isinstance(target.get("id"), str)
               or (target.get("end") is not None
                   and (type(target["end"]) is not int or target["end"] not in (0, 1)))
               for target in targets):
            raise ValueError("Choose an editable edge or corner.")
        entities, groups = self._targets({"ids": [target["id"] for target in targets]})
        by_id = dict(zip(dict.fromkeys(target["id"] for target in targets), entities))
        if groups:
            raise ValueError("Open the group for editing before bevelling it.")
        if affect == "vertices":
            vertices = []
            for target in targets:
                entity, end = by_id[target["id"]], target.get("end")
                if isinstance(entity, Edge):
                    endpoints = (entity.v0, entity.v1)
                    vertices.extend(endpoints if end is None else endpoints[end:end + 1])
                else:
                    vertices.extend(entity.loop)
            plan = plan_vertex_bevel(mesh, list(dict.fromkeys(vertices)), size, segments, profile)
        else:
            if any(not isinstance(entity, Edge) for entity in entities):
                raise ValueError("Choose one or more editable edges.")
            plan = plan_fillet(mesh, entities, size, segments, profile, measure, corners, shape)
        result = (None, outline, plan) if isinstance(plan, str) else (plan, outline, None)
        self._bevel_cache = key, result
        return result

    def bevel_preview(self, args):
        if not isinstance(args, dict):
            raise ValueError("Expected bevel settings.")
        plan, outline, error = self._bevel_plan(args)
        def wire(loops):
            return [[point.toTuple() for point in loop] for loop in loops]
        return {"section": outline, "error": error,
                "loops": wire(plan.new_faces) if plan is not None else [],
                "curves": wire(plan.curves) if plan is not None else []}

    def _mesh_target(self, ident):
        # Only a full response publishes a new set of mesh identifiers.
        # Retain the reverse mapping through metadata and placement replies,
        # never the permission to edit a particular object.
        if ident.startswith("face-"):
            if self._faces_by_id is None:
                self._faces_by_id = dict(zip(self.face_ids.values(), self.face_ids))
            return self._faces_by_id.get(ident)
        if ident.startswith("edge-"):
            if self._edges_by_id is None:
                self._edges_by_id = dict(zip(self.edge_ids.values(), self.edge_ids))
            return self._edges_by_id.get(ident)
        return None

    def _entity(self, ident):
        entity = next((g for g in self.context_groups if g.uid == ident), None)
        if entity is None and isinstance(ident, str):
            entity = self._mesh_target(ident)
        if entity is None or isinstance(entity, Edge) or not self.scene.entity_display_state(entity)[1]:
            raise ValueError("Choose an editable object.")
        return entity

    @staticmethod
    def _requested_ids(args):
        ids = args.get("ids", [args.get("id")])
        if not isinstance(ids, list) or not ids or any(not isinstance(key, str) for key in ids):
            raise ValueError("Choose one or more editable objects.")
        return dict.fromkeys(ids)

    def _targets(self, args, *, allow_hidden=False, allow_locked=False, group_index=None):
        requested = self._requested_ids(args)
        scene = self.scene
        if group_index is None:
            for group in self.context_groups:
                if group.uid in requested:
                    requested[group.uid] = group
        else:
            for uid in requested:
                requested[uid] = group_index.get(uid)
            # A mesh key may also be a group ID. Keep normal resolution
            # order for those, nested contexts and exceptional permissions.
            if (scene.edit_group is None and not allow_hidden and not allow_locked
                    and len(group_index) == len(scene.groups)
                    and all(g is not None and not uid.startswith(("face-", "edge-"))
                            for uid, g in requested.items())):
                groups = list(requested.values())
                workbench_model_api.check_root_groups(self, groups)
                return groups, groups
        if len(requested) >= 256 and allow_hidden is False and allow_locked is False:
            batch = _editable_mesh_targets(self, scene, requested)
            if batch is not None:
                return batch, []
        for key in requested:
            obj = self._mesh_target(key)
            if obj is not None and (not isinstance(obj, Edge) or editable_edge(scene, obj)):
                requested[key] = obj
        targets = list(requested.values())

        def allowed(obj):
            if obj is None:
                return False
            # An edge has already passed editable_edge above, even for
            # operations allowed to unhide faces or unlock groups.
            if isinstance(obj, Edge) or scene.entity_display_state(obj)[1]:
                return True
            layer = scene.layer(layers.layer_of(obj))
            return ((allow_hidden and scene.entity_hidden(obj))
                    or (allow_locked and isinstance(obj, Group) and obj.locked)
                    or ((allow_hidden or allow_locked) and layer is not None
                        and (not layer.visible or layer.locked)))
        if not all(map(allowed, targets)):
            raise ValueError("Choose an editable object.")
        return targets, [obj for obj in targets if isinstance(obj, Group)]

    @staticmethod
    def _vertices(targets):
        # A selected face and its selected edges refer to the very same
        # vertices. Snapshot each position once. Keep distinct vertices
        # even when their positions share a rounded cell.
        vertices = {}
        for obj in targets:
            if isinstance(obj, Edge):
                vertices[obj.v0] = vertices[obj.v1] = None
            elif not isinstance(obj, Group):
                for ring in (obj.loop, *obj.hole_loops):
                    for v in ring:
                        vertices[v] = None
        return [v.position for v in vertices]

    def _contour_face(self, before, contour, center, normal):
        """Find the new region under the center after a plane rebuild."""
        tol = 1e-4
        candidates = []
        for face in self.scene.mesh.faces:
            if (face in before or face.interior or not self.scene.entity_visible(face)
                    or not self.scene.entity_selectable(face)):
                continue
            vertices = face.vertices
            if (abs(QVector3D.dotProduct(normal, face.normal())) < 0.9999
                    or abs(QVector3D.dotProduct(center - vertices[0], normal)) > tol):
                continue
            # A rebuild can replace neighboring faces too. The region must
            # contain the drawn center and share its outline without extending
            # beyond it, including for a contour on an inclined plane.
            if (_point_in_face_solid(face, center)
                    and _cycle_within_loop(face, contour, vertices)
                    and _cycle_touches_loop(face, contour, vertices)):
                candidates.append(face)
        return min(candidates, key=lambda face: face.net_area(), default=None)

    def _rectangle(self, args):
        start = point(args.get("start"), "Start point")
        end = point(args.get("end"), "End point")
        normal = direction(args.get("normal", [0, 0, 1]), "Plane normal")
        u, v = plane_axes(normal)
        delta = end - start
        x0, x1 = sorted((0, QVector3D.dotProduct(delta, u)))
        y0, y1 = sorted((0, QVector3D.dotProduct(delta, v)))
        if min(x1 - x0, y1 - y0) < MIN_HEIGHT:
            raise ValueError("Both rectangle dimensions must be at least 0.1 mm.")
        corners = [start + u * x + v * y for x, y in
                   ((x0, y0), (x1, y0), (x1, y1), (x0, y1))]
        self._add_rectangle(corners, normal)

    def _rotated_rectangle(self, args):
        values = args.get("points")
        if not isinstance(values, list) or len(values) != 4:
            raise ValueError("Choose four corners for the rotated rectangle.")
        corners = [point(value, "Rectangle corner") for value in values]
        a, b, c, d = corners
        u, v = b - a, d - a
        width, height = u.length(), v.length()
        if (min(width, height) < MIN_HEIGHT
                or abs(QVector3D.dotProduct(u, v)) > width * height * 1e-4
                or (c - a - u - v).length() > max(width, height) * 1e-4):
            raise ValueError("Choose a non-degenerate rectangular contour.")
        self._add_rectangle(corners, QVector3D.crossProduct(u, v).normalized())

    def _add_rectangle(self, corners, normal):
        command, face = build_rectangle(self.scene, corners)
        before = set(self.scene.mesh.faces)
        self._execute(command)
        selected = face.face
        if selected not in self.scene.mesh.faces:
            center = (corners[0] + corners[2]) * 0.5
            selected = self._contour_face(before, corners, center, normal)
        self.scene.select([] if selected is None else [selected])

    def _line(self, args):
        start = point(args.get("start"), "Start point")
        end = point(args.get("end"), "End point")
        if (end - start).length() < 1e-9:
            raise ValueError("Choose two different points for the line.")
        eye = (point(args["eye"], "Camera position")
               if args.get("eye") is not None else None)
        mesh = self.scene.mesh
        before = set(mesh.faces)
        command = build_add_edge(self.scene, start, end, eye=eye)
        if any(edge.soft for edge in mesh.edges):
            command = CompoundCommand([command, HardenEdgesAlongCommand(start, end)])
        self._execute(command)
        face = (next((face for face in mesh.faces if face not in before and not face.interior
                      and self.scene.entity_selectable(face)), None)
                if len(mesh.faces) > len(before) else None)
        self.scene.select([] if face is None else [face])

    def _radial(self, args, default_sides):
        center = point(args.get("center"), "Center point")
        rim = point(args.get("rim"), "Rim point")
        normal = direction(args.get("normal", [0, 0, 1]), "Plane normal")
        if args.get("op") == "guide_circle":
            # CircleTool._commit_guide projects a snapped rim onto the work plane.
            u, v = plane_axes(normal)
            d = rim - center
            radius = math.hypot(QVector3D.dotProduct(d, u), QVector3D.dotProduct(d, v))
            guide = GuideCircle(center, normal, radius)
            if radius < 1e-9 or not guide.is_finite():
                raise ValueError("The radius must be positive.")
            self._execute(AddGuideCommand(guide))
            return
        sides = args.get("sides", default_sides)
        if type(sides) is not int or not 3 <= sides <= MAX_RADIAL_SIDES:
            raise ValueError(f"The number of sides must be an integer from 3 to {MAX_RADIAL_SIDES}.")
        points = radial_points(center, rim, plane_axes(normal), sides)
        if not points:
            raise ValueError("The radius must be positive.")
        before = set(self.scene.mesh.faces)
        self._execute(build_radial_surface(self.scene, points))
        selected = self._contour_face(before, points, center, normal)
        self.scene.select([] if selected is None else [selected])

    def _arc(self, args):
        from tools.arc import build_arc_edit, three_point_arc_points
        start = point(args.get("start"), "Start point")
        through = point(args.get("through"), "Point on the arc")
        end = point(args.get("end"), "End point")
        segments = args.get("segments", 16)
        if type(segments) is not int or not 2 <= segments <= MAX_RADIAL_SIDES:
            raise ValueError(f"The number of segments must be an integer from 2 to {MAX_RADIAL_SIDES}.")
        points = three_point_arc_points(start, through, end, segments)
        if len(points) < 2:
            raise ValueError("Choose three different points for the arc.")
        self._execute(build_arc_edit(self.scene, points))

    def _draw_curve(self, args):
        from tools.arc import build_arc_edit
        values = args.get("points")
        if not isinstance(values, list) or not 2 <= len(values) <= MAX_RADIAL_SIDES + 1:
            raise ValueError("Choose between 2 and 721 points for the curve.")
        points = [point(value, "Curve point") for value in values]
        if any((a - b).length() < 1e-9 for a, b in zip(points, points[1:])):
            raise ValueError("Consecutive curve points must be different.")
        center = point(args["center"], "Pie center") if args.get("center") is not None else None
        if center is not None and any((endpoint - center).length() < 1e-9
                                      for endpoint in (points[0], points[-1])):
            raise ValueError("Choose a positive radius for the pie.")
        self._execute(build_arc_edit(self.scene, points, close_to=center))

    def _change_axes(self, args):
        from core.axes import frame_matrix
        from core.history import ChangeAxesCommand
        group = self._entity(args.get("id"))
        if not isinstance(group, Group):
            raise ValueError("Select one group or component to change its axes.")
        origin = point(args.get("origin"), "Axes origin")
        red = point(args.get("red"), "Red direction") - origin
        green = point(args.get("green"), "Green direction") - origin
        if red.length() < 1e-6:
            raise ValueError("Choose a different point for the red axis.")
        red.normalize()
        green -= red * QVector3D.dotProduct(green, red)
        if green.length() < 1e-6:
            raise ValueError("Choose a point off the red axis for the green direction.")
        green.normalize()
        blue = QVector3D.crossProduct(red, green).normalized()
        self._execute(ChangeAxesCommand(group, frame_matrix(origin, red, green, blue)))

    def _offset(self, args):
        from tools.offset import build_face_offset
        face = self._entity(args.get("id"))
        if isinstance(face, Group):
            raise ValueError("Choose a loose face to offset.")
        distance, = coordinates([args.get("distance")], 1, "Offset")
        if abs(distance) < 1e-6:
            raise ValueError("The offset distance must be non-zero.")
        if coplanar_plane(point for loop in [face.vertices, *face.holes] for point in loop) is None:
            raise ValueError("Choose a planar face to offset.")
        command = build_face_offset(self.scene, face, list(face.vertices), face.normal(), distance)
        if command is None:
            raise ValueError("The offset closes this face. Choose a smaller distance.")
        self._execute(command)

    def _eraser_hits(self, ids, restore):
        """Resolve only published edge IDs, checking current flags and locks."""
        hits = dict.fromkeys(ids)
        if not restore and self._edges_by_id is not None:
            candidates = ((self._edges_by_id.get(key), key) for key in hits)
        else:
            # Most strokes read published IDs just once, before the next
            # full snapshot. Stop at the last hit without indexing the mesh.
            source = self.restore_edge_ids if restore else self.edge_ids
            candidates = ((edge, key) for edge, key in source.items() if key in hits)
        missing = len(hits)
        for edge, key in candidates:
            if (edge is not None and (edge.hidden or edge.soft) == restore
                    and self.scene.entity_display_state(edge)[1]):
                hits[key] = edge
                missing -= 1
                if not missing:
                    break
        return hits

    def _erase(self, args):
        from core.history import (DeleteDimensionsCommand, DeleteGeoPathsCommand, DeleteTextLabelsCommand,
                                  HideEdgesCommand, SoftenEdgesCommand, make_edges_visible_command)

        mode = args.get("mode", "erase")
        if mode not in ("erase", "hide", "soften", "restore"):
            raise ValueError("Unknown eraser mode.")
        ids = args.get("ids")
        if not isinstance(ids, list) or not ids or any(not isinstance(key, str) for key in ids):
            raise ValueError("The eraser needs one or more target IDs.")
        scene = self.scene
        hits = self._eraser_hits(ids, mode == "restore")
        # Edge IDs take precedence over other kinds, including imported
        # groups whose UID happens to equal a published edge ID.
        valid_groups, valid_guides = {}, {}
        valid_dimensions, valid_labels, valid_paths = {}, {}, {}
        if None in hits.values():
            remaining = {key for key, edge in hits.items() if edge is None}
            if mode in ("erase", "hide"):
                valid_groups = {g.uid: g for g in self.context_groups
                                if g.uid in remaining and scene.entity_display_state(g)[1]}
            if mode == "erase":
                valid_guides = {key: guide for guide, key in self.guide_ids.items()
                                if key in remaining and scene.entity_display_state(guide)[1]}

                def editable_annotations(items):
                    return {key: item for item in items if (key := self.annotation_ids.get(item)) in remaining
                            and scene.entity_display_state(item)[1]}

                valid_dimensions = editable_annotations(scene.dimensions)
                valid_labels = editable_annotations(scene.text_labels)
                if scene.edit_group is None:
                    valid_paths = editable_annotations(path for path in scene.geo_paths if path.terrain_uid is None)
        picked, groups, guides, dimensions, labels, paths = [], [], [], [], [], []
        for key, edge in hits.items():
            if edge is not None:
                picked.append(edge)
            elif key in valid_groups:
                groups.append(valid_groups[key])
            elif key in valid_guides:
                guides.append(valid_guides[key])
            elif key in valid_dimensions:
                dimensions.append(valid_dimensions[key])
            elif key in valid_labels:
                labels.append(valid_labels[key])
            elif key in valid_paths:
                paths.append(valid_paths[key])
            else:
                raise ValueError("Choose an editable target for this eraser mode.")
        edges = _eraser_edges(scene, picked, mode)
        if mode != "erase":
            if mode == "restore":
                command = make_edges_visible_command(edges)
                if command:
                    self._execute(command)
            elif mode == "soften":
                plain = [edge for edge in edges if not edge.soft]
                if plain:
                    self._execute(SoftenEdgesCommand(plain))
            else:
                commands = [HideEdgesCommand(edges)] if edges else []
                if groups:
                    commands.append(HideCommand(groups))
                if commands:
                    self._execute(commands[0] if len(commands) == 1 else CompoundCommand(commands))
            return
        commands = [EraseSelectionCommand(edges)] if edges else []
        commands.extend(DeleteGroupCommand(group) for group in groups)
        if guides:
            commands.append(DeleteGuidesCommand(guides))
        if dimensions:
            commands.append(DeleteDimensionsCommand(dimensions))
        if paths:
            commands.append(DeleteGeoPathsCommand(paths))
        if labels:
            commands.append(DeleteTextLabelsCommand(labels))
        self._execute(commands[0] if len(commands) == 1 else CompoundCommand(commands))

    def _guide_point(self, args):
        location = point(args.get("point"), "Guide point")
        origin = (point(args["origin"], "Guide origin")
                  if args.get("origin") is not None else None)
        if origin is not None and (location - origin).length() < 1e-9:
            origin = None
        self._execute(AddGuideCommand(Guide(location, origin=origin)))

    def _guide_line(self, args):
        start = point(args.get("start"), "Reference start")
        end = point(args.get("end"), "Reference end")
        location = point(args.get("point"), "Guide position")
        axis = end - start
        if axis.length() < 1e-9:
            raise ValueError("Choose two different points on the reference line.")
        axis.normalize()
        delta = location - start
        perpendicular = delta - axis * QVector3D.dotProduct(delta, axis)
        self._execute(AddGuideCommand(Guide(start + perpendicular, axis)))

    def _extrude(self, args):
        face = self._entity(args.get("id"))
        if isinstance(face, Group):
            raise ValueError("Select a loose face to extrude.")
        height, = coordinates([args.get("height")], 1, "Height")
        if abs(height) < MIN_HEIGHT:
            raise ValueError("Extrusion height must be at least 0.1 mm.")

        def apply(scene):
            groups = extrude_faces_to_groups(scene.mesh, [face], height)
            scene.groups.extend(groups)
            scene.select(groups)

        self._execute(SnapshotImport(apply))

    def _push_pull(self, args):
        from tools.pushpull import PushPullTool, _MIN_EXTRUDE
        face = self._entity(args.get("id"))
        if isinstance(face, Group):
            raise ValueError("Choose a loose face to push or pull.")
        distance, = coordinates([args.get("height")], 1, "Distance")
        keep_base = args.get("keep_base", False)
        if type(keep_base) is not bool:
            raise ValueError("The preserve-base option must be true or false.")

        # Prepare the Qt tool's geometric state without a widget or live preview.
        tool = PushPullTool()
        tool.base_face = face
        tool.extrusion = distance
        tool._keep_base = keep_base
        tool._anchor = face.centroid()
        tool._normal = tool._outward_normal(face, self.scene.mesh)
        tool._attached, tool._prism_cap = tool._classify_base(self.scene)
        tool._cap_positions = tool._cap_loop_positions(face)
        # This command has its final signed distance. Inward limits only
        # clamp negative distances; the commit still checks the solid.
        if distance < 0:
            tool._compute_inward_limit(self.scene)
            tool._clamp_extrusion()
        if abs(tool.extrusion) < _MIN_EXTRUDE:
            raise ValueError("The face needs a push or pull distance of at least 0.2 mm.")

        def apply(scene, before):
            tool._mutate_or_top_out(scene, before=before)
            if tool._refused:
                raise CommandRejected("The push or pull would break the solid.")

        self._execute(SnapshotMutation(apply, pass_before=True))

    def _apply_transform(self, targets, commands):
        self._execute(commands[0] if len(commands) == 1 else CompoundCommand(commands))
        # A weld or fold may have replaced some targets. Intersect with
        # each ordered collection once, then select in request order.
        faces, edges = set(), set()
        for obj in targets:
            if isinstance(obj, Edge):
                edges.add(obj)
            elif not isinstance(obj, Group):
                faces.add(obj)
        if faces:
            faces.intersection_update(self.scene.mesh.faces)
        if edges:
            edges.intersection_update(self.scene.mesh.edges)
        self.scene.select(obj for obj in targets if isinstance(obj, Group)
                          or obj in faces or obj in edges)

    def _move(self, args):
        index = ({g.uid: g for g in self.scene.groups}
                 if self.scene.edit_group is None and not args.get("copy") else None)
        targets, groups = self._targets(args, group_index=index)
        delta = QVector3D(*coordinates(args.get("delta"), 3, "Translation"))
        if delta.length() <= 1e-9:
            raise ValueError("The translation must be non-zero.")
        copy = args.get("copy", False)
        if type(copy) is not bool:
            raise ValueError("The copy option must be true or false.")
        if copy:
            from tools.move import MoveTool
            tool = MoveTool()
            tool._groups = groups
            tool._sel_faces = [obj for obj in targets if not isinstance(obj, (Group, Edge))]
            picked = set(targets)
            tool._sel_edges = [edge for edge in self.scene.mesh.edges
                               if edge in picked or any(face in picked for face in edge.faces)]
            self._execute(tool._make_copy_builder(self.scene)([delta]))
            return
        if (len(groups) == len(targets)
                and workbench_model_api.move_selected_groups(self, groups, delta, index)):
            self.scene.select(targets)
            return
        commands = [MoveGroupCommand(group, delta) for group in groups]
        if vertices := self._vertices(targets):
            commands.append(MoveVerticesCommand(vertices, delta, carry_textures=True))
        self._apply_transform(targets, commands)

    def _rotate(self, args):
        index = ({g.uid: g for g in self.scene.groups}
                 if self.scene.edit_group is None and not args.get("copy") else None)
        targets, groups = self._targets(args, group_index=index)
        center = QVector3D(*coordinates(args.get("center"), 3, "Rotation center"))
        axis = direction(args.get("axis"), "Rotation axis")
        angle, = coordinates([args.get("angle_deg")], 1, "Rotation angle", units="values in degrees")
        if abs(angle) <= 1e-9:
            raise ValueError("The rotation angle must be non-zero.")
        copy = args.get("copy", False)
        if type(copy) is not bool:
            raise ValueError("The copy option must be true or false.")
        if copy:
            # Use the same atomic command as the Qt polar-copy gesture. This
            # preserves component instances, attributes, holes and curve IDs.
            from tools.rotate import RotateTool
            tool = RotateTool()
            tool.start_point = center
            tool._custom_axis = axis
            tool._copy = True
            tool._groups = groups
            tool._sel_faces = [obj for obj in targets if not isinstance(obj, (Group, Edge))]
            tool._sel_edges = [obj for obj in targets if isinstance(obj, Edge)]
            self._execute(tool._make_builder()([angle]))
            return
        if (len(groups) == len(targets)
                and workbench_model_api.rotate_selected_groups(self, groups, center, axis, angle, index)):
            self.scene.select(targets)
            return
        commands = [RotateGroupCommand(group, center, axis, angle) for group in groups]
        if vertices := self._vertices(targets):
            commands.append(RotateVerticesCommand(vertices, center, axis, angle, carry_textures=True))
        self._apply_transform(targets, commands)

    def _scale(self, args):
        targets, groups = self._targets(args)
        center = QVector3D(*coordinates(args.get("center"), 3, "Scale anchor"))
        raw = args.get("factor")
        if isinstance(raw, list):
            factors = tuple(coordinates(raw, 3, "Scale factors", units="numbers"))
            factor = factors[0] if factors[0] == factors[1] == factors[2] else factors
        else:
            factor, = coordinates([raw], 1, "Scale factor", units="numbers")
            factors = (factor,)
        if any(abs(value) < 1e-4 for value in factors):
            raise ValueError("Each scale factor must be at least 0.0001 in magnitude.")
        if all(abs(value - 1) <= 1e-9 for value in factors):
            raise ValueError("The scale factor must change the selection's size.")
        axes = None
        if (frame := args.get("axes")) is not None:
            if not isinstance(frame, list) or len(frame) != 3:
                raise ValueError("The scale axes need three perpendicular directions.")
            axes = tuple(direction(vector, "Scale axis") for vector in frame)
            if any(abs(QVector3D.dotProduct(axes[i], axes[j])) > 1e-4
                   for i, j in ((0, 1), (0, 2), (1, 2))):
                raise ValueError("The scale axes need three perpendicular directions.")
        commands = [ScaleGroupCommand(group, center, factor, axes) for group in groups]
        if vertices := self._vertices(targets):
            commands.append(ScaleVerticesCommand(vertices, center, factor, axes))
        self._apply_transform(targets, commands)

    def _scale_exact(self, args):
        targets, groups = self._targets(args)
        if len(targets) != 1 or len(groups) != 1:
            raise ValueError("Choose one editable group or component.")
        target = coordinates(args.get("factor"), 3, "Axis factors", units="numbers")
        if min(target) <= 1e-9:
            raise ValueError("Scale factors must be greater than zero.")
        center = point(args["pivot"], "Scale pivot") if args.get("pivot") is not None else None
        if (command := scale_command(groups[0], target, center)) is not None:
            self._apply_transform(targets, [command])

    def _flip(self, args):
        from tools.flip import flip_command
        targets, _ = self._targets(args)
        axis = args.get("axis")
        if axis not in ("X", "Y", "Z"):
            raise ValueError("Choose an X, Y, or Z reflection plane.")
        copy = args.get("copy", False)
        if type(copy) is not bool:
            raise ValueError("The copy option must be true or false.")
        normal = frame_axes(self.scene.drawing_frame)[1 + "XYZ".index(axis)]
        command = flip_command(targets, normal, copy=copy)
        if command is None:
            raise ValueError("Select geometry with a reflection plane.")
        self._apply_transform(targets, [command])

    def _group(self, op, args):
        scene = self.scene
        if editing_inside_component(scene):
            raise ValueError("Group structure cannot be edited inside a component.")
        targets, groups = self._targets(args)
        context = scene.edit_group

        def in_context(cmd):
            return GroupInContextCommand(cmd, context) if context is not None else cmd

        if op == "explode":
            if len(groups) != len(targets):
                raise ValueError("Select groups to explode.")
            commands = [in_context(ExplodeGroupCommand(group)) for group in groups]
            self._execute(commands[0] if len(commands) == 1 else CompoundCommand(commands))
            return
        edges = [obj for obj in targets if isinstance(obj, Edge)]
        faces = [obj for obj in targets if not isinstance(obj, (Edge, Group))]
        if op == "component_make":
            name = document_name(args.get("name"))
            if any(group.billboard for group in groups):
                raise ValueError("Choose model geometry for the component.")
            if len(groups) == 1 and len(targets) == 1:
                group = groups[0]
                if group.is_component():
                    raise ValueError("This is already a component.")
                if context is None and workbench_model_api.promote_group(self, group, name):
                    scene.select([group])
                    return
                inner = GroupToComponentCommand(group, name)
            elif groups:
                inner = MakeComponentOfCommand(faces, edges, groups, name=name)
            else:
                inner = MakeGroupCommand(faces, edges, component=True, name=name)
            self._execute(in_context(inner))
            scene.select([getattr(inner, "container", None) or inner.group])
            return
        if len(groups) == 1 and len(targets) == 1:
            raise ValueError("Select another object to create a parent group.")
        inner = (MakeNestedGroupCommand(faces, edges, groups) if groups
                 else MakeGroupCommand(faces, edges))
        cmd = in_context(inner)
        self._execute(cmd)
        scene.select([getattr(inner, "container", None) or inner.group])

    def _object_attributes(self, op, args):
        if op in {"object_hide", "object_show", "object_lock", "object_unlock"}:
            visibility = op in {"object_hide", "object_show"}
            if workbench_model_api.edit_group_state(
                    self, self._requested_ids(args), hidden=op == "object_hide" if visibility else None,
                    locked=op == "object_lock" if not visibility else None):
                return
            targets, groups = self._targets(args, allow_hidden=op == "object_show",
                                            allow_locked=op == "object_unlock")
            if not visibility and len(groups) != len(targets):
                raise ValueError("Choose groups to lock or unlock.")
            self._execute(HideCommand(targets, op == "object_hide") if visibility else
                          LockCommand(groups, op == "object_lock"))
        elif op == "object_rename":
            group = self._entity(args.get("id"))
            if not isinstance(group, Group):
                raise ValueError("Choose a group to rename.")
            name = document_name(args.get("name"))
            if not workbench_model_api.edit_selected_groups(self, [group], names=[name]):
                self._execute(RenameGroupCommand(group, name))
        else:
            targets, groups = self._targets(args)
            layer = self.scene.layer(args.get("layer"))
            if layer is None:
                raise ValueError("Choose a layer to assign.")
            if len(groups) == len(targets) and workbench_model_api.edit_selected_groups(self, groups, layer=layer):
                return
            self._execute(AssignLayerCommand(targets, layer.name))

    def _rename_permissions(self, groups, names):
        """One layer lookup per ordinary group at the root of the model."""
        from core.scene import standard_group_access

        scene = self.scene
        if (type(names) is not dict or document_name is not _DOCUMENT_NAME
                or not _plain_groups()
                or not standard_group_access(scene)
                or any(type(uid) is not str for uid in groups)):
            return None
        rows = []
        for uid, value in names.items():
            if type(uid) is not str or type(value) is not str:
                return None
            group = groups.get(uid)
            if (type(group) is not Group or not hasattr(group, "children")
                    or type(getattr(group, "name", None)) is not str
                    or type(getattr(group, "locked", None)) is not bool
                    or type(getattr(group, "hidden", None)) is not bool):
                return None
            owner = getattr(group, "owner", None)
            if owner is not None and (type(owner) is not Group or not hasattr(owner, "children")
                                      or type(getattr(owner, "locked", None)) is not bool):
                return None
            tag = getattr(group, "layer", None)
            if tag is not None and type(tag) is not str:
                return None
            rows.append((tag or layers.DEFAULT_LAYER, group.locked,
                         owner is not None and owner.locked, group.hidden))
        states = [(layer.name, layer.visible, layer.locked) for layer in scene.layers]
        return _native.native.rename_permissions(states, rows)

    def _rename_selection(self, args):
        names = args.get("names")
        if not isinstance(names, dict) or len(names) < 2:
            raise ValueError("Choose two or more groups to rename.")
        scene = self.scene
        groups = {group.uid: group for group in self.context_groups}
        # A few live lookups cost less than checking all context IDs
        # and building the complete layer table.
        permissions = (self._rename_permissions(groups, names)
                       if type(names) is dict and len(names) >= 16 else None)
        changed, labels = [], []
        for i, (uid, value) in enumerate(names.items()):
            group = groups.get(uid)
            # Interleave errors with name validation in request order.
            # Live predicates and nested context checks run at this point.
            if permissions is None:
                allowed = (group is not None and not scene.entity_locked(group)
                           and not scene._layer_state(group)[1]
                           and (scene.entity_visible(group) or scene.entity_hidden(group)))
            else:
                allowed = permissions[i]
            if not allowed:
                raise ValueError("Choose groups in the current edit context.")
            if value == group.name:
                continue
            new_name = document_name(value)
            if new_name != group.name:
                changed.append(group)
                labels.append(new_name)
        if changed and not workbench_model_api.edit_selected_groups(self, changed, names=labels, index=groups):
            self._execute(CompoundCommand([RenameGroupCommand(group, name)
                                           for group, name in zip(changed, labels, strict=True)]))

    def _expand_selection(self, args):
        seeds, _ = self._targets(args)
        mode = args.get("mode")
        scene = self.scene
        if mode == "connected":
            found = select_ops.all_connected(seeds)
        elif mode == "bounds":
            found = select_ops.bounding_edges(seeds)
        elif mode == "material":
            found = select_ops.same_material(scene, seeds)
        elif mode == "layer":
            found = select_ops.same_layer(scene, seeds)
        elif mode == "definition":
            found = select_ops.same_definition(scene, seeds)
        else:
            raise ValueError("Choose a selection rule.")
        scene.select(obj for obj in found if (
            editable_edge(scene, obj) if isinstance(obj, Edge)
            else scene.entity_display_state(obj)[1]))

    def _reparent_groups(self, args):
        scene = self.scene
        available = scene.groups_by_uid()
        ids, parent = args.get("ids"), args.get("parent")
        if (not isinstance(ids, list) or not ids
                or any(not isinstance(uid, str) or uid not in available for uid in ids)
                or parent is not None and (not isinstance(parent, str) or parent not in available)):
            raise ValueError("Choose existing groups and a destination.")
        target = available[parent] if parent is not None else None
        moving = outliner.needs_moving(scene.groups, [available[uid] for uid in ids], target)
        if not moving:
            return
        problem = outliner.reparent_problem(scene.groups, moving, target)
        if problem is not None:
            raise ValueError({
                "cycle": "A group cannot go inside itself or a group it holds.",
                "component": "Make the component unique before changing its contents.",
                "locked": "Unlock the groups before moving them.",
            }[problem])
        for group in moving:
            path = [*outliner.path_to(scene.groups, group), group]
            if any(scene.entity_locked(item) or scene._layer_state(item)[1] for item in path):
                raise ValueError("Unlock the source groups and their layers before moving them.")
        if target is not None:
            path = [*outliner.path_to(scene.groups, target), target]
            if any(not scene.entity_visible(item) or not scene.entity_selectable(item) for item in path):
                raise ValueError("Show and unlock the destination groups and their layers first.")
        self.end_group_edit()
        command = ReparentGroupsCommand(moving, target)
        self._execute(command)
        self._focus_reparent(command)

    def _focus_reparent(self, command):
        from views.outliner import open_to

        scene = self.scene
        path = outliner.path_to(scene.groups, command.groups[0])
        if path is None or not open_to(self, path):
            return
        context = set(self.context_groups)
        focused = [group for group in command.groups if group in context]
        scene.select(group for group in focused if scene.entity_selectable(group))
        self.outliner_selection = [group.uid for group in focused]

    def _step_history(self, *, redo):
        stack = self.history.redo_stack if redo else self.history.undo_stack
        step = self.history.redo if redo else self.history.undo
        if stack and isinstance(stack[-1], ReparentGroupsCommand):
            # Open containers may have temporarily changed their own and their
            # children's placement matrices. Replay in the saved model frame.
            self.end_group_edit()
        command = stack[-1] if stack else None
        if isinstance(command, workbench_model_api.ModelBatch) and self.scene.edit_group is None:
            workbench_model_api.replay(self, redo)
            return
        if step():
            if isinstance(command, ReparentGroupsCommand):
                self._focus_reparent(command)
            elif isinstance(command, workbench_solids.SolidOperationCommand):
                self.outliner_selection = [obj.uid for obj in self.scene.selection
                                           if isinstance(obj, Group)]

    def _pick_outliner_group(self, uid):
        from views.outliner import open_to

        scene = self.scene
        group = scene.groups_by_uid().get(uid) if isinstance(uid, str) else None
        path = outliner.path_to(scene.groups, group)
        if (path is None or any(not scene.entity_selectable(item) for item in [*path, group])
                or not open_to(self, path)):
            raise ValueError("Show and unlock the groups and their layers before selecting inside.")
        scene.select([group])

    def _edit_layers(self, op, args):
        name = args.get("layer")
        if op == "layer_add":
            name = document_name(args.get("name"))
            if self.scene.layer(name) is not None:
                raise ValueError("That layer name already exists.")
            if workbench_model_api.edit_layer(self, name):
                return
        elif not isinstance(name, str) or (target := self.scene.layer(name)) is None:
            raise ValueError("Choose a layer.")
        elif op == "layer_active" and workbench_model_api.edit_layer(self, name, target):
            return
        elif op == "layer_lock" and workbench_model_api.edit_layer(self, name, locked=args.get("locked") is True):
            return
        elif op == "layer_visible" and workbench_model_api.edit_layer(self, name, visible=args["visible"] is True):
            return
        if op == "layer_visible":
            self._execute(SetLayersVisibleCommand([name], args["visible"] is True))
        elif op == "layer_color":
            raw = args.get("rgba")
            if raw is not None and (not isinstance(raw, list) or len(raw) != 4
                                    or any(type(c) is not int or not 0 <= c <= 255 for c in raw)):
                raise ValueError("Choose a valid layer color and opacity.")
            color = tuple(c / 255 for c in (raw[:3] if raw[3] == 255 else raw)) if raw is not None else None
            if self.scene.layer(name).color != color:
                self._execute(EditLayerCommand(op, name, color=color))
        else:
            new_name = document_name(args.get("name")) if op == "layer_rename" else None
            self._execute(EditLayerCommand(op, name, new_name, args.get("locked") is True))

    def _view(self, ident):
        view = next((view for view in self.scene.saved_views
                     if isinstance(ident, str) and self.view_ids.get(view) == ident), None)
        if view is None:
            raise ValueError("Choose a saved scene.")
        return view

    def render_scene(self, session, ident):
        rendered, camera = self._rendered_view(ident)
        return {"mesh": rendered.snapshot(session)["mesh"], "camera": camera}

    def _rendered_view(self, ident):
        view = self._view(ident)
        camera = saved_view_pose(view)
        if camera is None:
            raise ValueError("This scene does not have a usable camera.")
        # Use the current model, including edits to an open group, without
        # recalling the scene into the document or closing any edit context.
        rendered = copy(self)
        rendered.view_ids = self.view_ids.copy()
        rendered.annotation_ids = self.annotation_ids.copy()
        rendered.terrain_cache = None, {}
        rendered.scene = copy(self.scene)
        rendered.scene.mesh = self.scene.loose_mesh
        rendered.scene._edit_stack = []
        rendered.scene.edit_group = None
        rendered.scene.layers = [copy(ly) for ly in self.scene.layers]
        if view.hidden_objects is not None:
            rendered.scene.groups = [workbench_components.copy_placements(group)
                                     for group in self.scene.groups]
            view.apply_hidden_objects(rendered.scene)
        hidden = set(view.hidden_layers)
        for layer in rendered.scene.layers:
            layer.visible = layer.name not in hidden
        workbench_annotations.apply_section_state(rendered.scene, view.section, detached=True)
        workbench_appearance.recall(rendered.scene, view)
        return rendered, camera

    def component_preview(self, session, source, ident):
        rendered = copy(self)
        rendered.scene = Scene()
        rendered.scene.groups = [workbench_components.preview(self.scene, source, ident)]
        return rendered.snapshot(session)["mesh"]

    def animation_plan(self, args):
        if not isinstance(args, dict):
            raise ValueError("Expected animation options.")
        fps = args.get("fps", 30)
        if type(fps) is not int or fps not in VIDEO_FPS:
            raise ValueError("Choose a supported frame rate (24, 25, 30 or 60 fps).")
        animation = self.scene.animation
        transition = animation.glide_seconds()
        if "view" in args:
            view = self._view(args["view"])
            start = camera_home(args.get("camera"))
            destination = saved_view_pose(view)
            if start is None or destination is None:
                raise ValueError("Both scenes need a usable camera.")
            first = Pose(**{key: value for key, value in start.items()
                            if key not in CAMERA_LENS_FIELDS})
            last = Pose.of_view(view)
            count = video_frame_count(2, transition, 0.0, fps)
            frames = _native.native.camera_frames(
                [first, last], [start, destination], None, args, transition, 0., fps, count,
                plan_pose_type(), Pose)
            return {"fps": fps, "frames": frames}

        views = []
        cameras = []
        for view in self.scene.saved_views:
            camera = saved_view_pose(view)
            if camera is not None:
                views.append(view)
                cameras.append(camera)
        if not views:
            raise ValueError("Save a scene before playing or exporting animation.")
        if "start_view" in args:
            selected = self._view(args["start_view"])
            if selected not in views:
                raise ValueError("This scene does not have a usable camera.")
            index = views.index(selected)
            views = views[index:] + views[:index]
            cameras = cameras[index:] + cameras[:index]
        repeat = args.get("loop") is True and len(views) > 1
        if repeat:
            views.append(views[0])
            # Preserve an independent lens list when returning to the first scene.
            cameras.append(saved_view_pose(views[0]))
        poses = [Pose.of_view(view) for view in views]
        pause = animation.pause
        duration = video_seconds(len(views), transition, pause)
        if repeat:
            duration -= pause
        count = max(1, int(round(duration * fps)) + 1)
        if count > MAX_VIDEO_FRAMES:
            raise ValueError(f"Choose a shorter animation (up to {MAX_VIDEO_FRAMES} frames).")
        frames = _native.native.camera_frames(
            poses, cameras, views, self, transition, max(0., pause), fps, count,
            plan_pose_type(), Pose)
        return {"fps": fps, "frames": frames}

    def _change_scene_tree(self, change):
        def apply(scene):
            before = scene_folders.signature(scene)
            change(scene)
            return scene_folders.signature(scene) != before
        self._execute(SceneTreeCommand(apply))

    def _edit_scene_tree(self, op, args):
        scene = self.scene
        known = scene_folders.folders_of(scene)
        parent = args.get("parent")
        if parent is not None and parent not in known:
            raise ValueError("Choose an existing scene folder.")
        if op == "scene_folder_add":
            name = document_name(args.get("name"))
            if name in known:
                raise ValueError("That scene folder name already exists.")
            self._change_scene_tree(lambda s: scene_folders.add_folder(s, name, parent))
            return
        folder = args.get("folder")
        if op != "scene_tree_move" or folder is not None:
            if folder not in known:
                raise ValueError("Choose an existing scene folder.")
            if op == "scene_folder_rename":
                name = document_name(args.get("name"))
                if name in known and name != folder:
                    raise ValueError("That scene folder name already exists.")
                self._change_scene_tree(lambda s: scene_folders.rename_folder(s, folder, name))
            elif op == "scene_folder_delete":
                self._change_scene_tree(lambda s: scene_folders.delete_folder(s, folder))
            elif op == "scene_tree_move":
                if parent == folder or parent in scene_folders.subfolders(scene, folder, deep=True):
                    raise ValueError("A folder cannot contain itself or an ancestor.")
                self._change_scene_tree(lambda s: scene_folders.move_rows(s, [], [folder], parent))
            return
        view = self._view(args.get("id"))
        before = self._view(args["before"]) if args.get("before") is not None else None
        if before is view or before is not None and scene_folders.folder_of(scene, before) != parent:
            raise ValueError("Choose a scene position in the destination folder.")
        self._change_scene_tree(lambda s: scene_folders.move_rows(s, [view], [], parent, before))

    def _edit_views(self, op, args) -> bool:
        scene = self.scene
        slot = self.pane(args)
        state = self.pane_styles.get(slot)

        def current(view):
            if slot is None:
                self.current_view = view
            else:
                self.pane_views[slot] = view

        if op == "scene_add":
            base = document_name(args.get("name"))
            if any(view.name == base for view in scene.saved_views):
                raise ValueError("That scene name already exists.")
            folder = args.get("folder")
            if folder is not None and folder not in scene_folders.folders_of(scene):
                raise ValueError("Choose an existing scene folder.")
        else:
            view = self._view(args.get("id"))
        if op in {"scene_add", "scene_update"}:
            pose = camera_home(args.get("camera"))
            if pose is None:
                raise ValueError("There is no camera view to capture.")
            pose["target"] = QVector3D(*pose["target"])
            lens = {key: value for key, value in pose.items() if key in CAMERA_LENS_FIELDS}
            camera = SimpleNamespace(**pose, lens_dict=lambda: lens)
            if op == "scene_add":
                view = SavedView.capture(base, workbench_appearance.scene_for_pane(scene, state), camera)
                view.folder = folder
                self._execute(AddSceneCommand(view))
            else:
                self._execute(UpdateSceneCommand(view, camera, state[0] if state else None,
                                                 state[1] if state else None))
            current(view)
        elif op == "scene_show":
            hidden = set(view.hidden_layers)
            layers_changed = any(ly.visible != (ly.name not in hidden) for ly in scene.layers)
            if slot is None:
                workbench_appearance.recall(scene, view)
            elif view.style is not None or view.shadows is not None:
                pane = copy(scene) if state is None else workbench_appearance.scene_for_pane(scene, state)
                workbench_appearance.recall(pane, view)
                self.pane_styles[slot] = pane.display_style, pane.shadows, pane.show_axes
            layers.set_visible(scene, [ly.name for ly in scene.layers if ly.name in hidden], False)
            layers.set_visible(scene, [ly.name for ly in scene.layers if ly.name not in hidden], True)
            workbench_annotations.apply_section_state(scene, view.section)
            hidden_objects_changed = view.apply_hidden_objects(scene)
            if layers_changed or hidden_objects_changed:
                scene.version += 1
            current(view)
            return hidden_objects_changed
        elif op == "scene_rename":
            self._execute(RenameSceneCommand(view, document_name(args.get("name"))))
        elif op == "scene_move":
            index = args.get("index")
            if type(index) is not int or not 0 <= index < len(scene.saved_views):
                raise ValueError("Choose a valid scene position.")
            rest = [other for other in scene.saved_views if other is not view]
            before = rest[index] if index < len(rest) else None
            towards = before if before is not None else rest[-1] if rest else None
            folder = scene_folders.folder_of(scene, towards) if towards is not None else None
            self._change_scene_tree(lambda s: scene_folders.move_rows(s, [view], [], folder, before))
        elif op == "scene_delete":
            self._execute(DeleteScenesCommand([view]))
        return False

    def command(self, args: dict) -> bool:
        op = args.get("op")
        self.outliner_selection = None
        if op != "bevel":
            self._bevel_cache = None
        if op == "enter_group":
            group = self._entity(args.get("id"))
            if not isinstance(group, Group):
                raise ValueError("Choose a group to edit.")
            self.begin_group_edit(group)
        elif op == "leave_group":
            self.end_one_group_edit()
        elif op == "leave_all_groups":
            self.end_group_edit()
        elif op == "outliner_pick_group":
            self._pick_outliner_group(args.get("id"))
        elif op == "selection_expand":
            self._expand_selection(args)
        elif op == "rectangle":
            self._rectangle(args)
        elif op == "rotated_rectangle":
            self._rotated_rectangle(args)
        elif op == "line":
            self._line(args)
        elif op in ("circle", "guide_circle"):
            self._radial(args, CircleTool.sides)
        elif op == "polygon":
            self._radial(args, PolygonTool.sides)
        elif op == "arc3":
            self._arc(args)
        elif op == "draw_curve":
            self._draw_curve(args)
        elif op == "change_axes":
            self._change_axes(args)
        elif op == "set_north":
            from core.history import SetNorthCommand
            angle = args.get("degrees")
            if type(angle) not in (int, float) or not math.isfinite(angle):
                raise ValueError("Enter a finite north angle in degrees.")
            angle = wrap_north_deg(angle)
            if abs(wrap_north_deg(angle - scene_north_deg(self.scene))) > 1e-9:
                self._execute(SetNorthCommand(angle))
        elif op == "follow_me":
            from scripts.workbench_followme import commit
            commit(self, args)
        elif op == "offset":
            self._offset(args)
        elif op == "bevel":
            plan, _, error = self._bevel_plan({key: value for key, value in args.items() if key != "op"})
            if plan is None:
                raise ValueError(error or "Choose an edge or corner to bevel.")
            self._execute(SnapshotMutation(lambda scene: apply_fillet(scene.mesh, plan),
                                           mesh=self.scene.mesh))
            self.scene.clear_selection()
            self._bevel_cache = None
        elif op == "erase":
            self._erase(args)
        elif op == "guide_point":
            self._guide_point(args)
        elif op == "guide_line":
            self._guide_line(args)
        elif op == "extrude":
            self._extrude(args)
        elif op == "push_pull":
            self._push_pull(args)
        elif op == "rotate":
            self._rotate(args)
        elif op == "scale":
            self._scale(args)
        elif op == "scale_exact":
            self._scale_exact(args)
        elif op == "flip":
            self._flip(args)
        elif op == "solid_operation":
            workbench_solids.apply(self, args)
        elif op == "place_image":
            from core.history import AddImagePlaneCommand
            from core.image_plane import ImagePlane
            path, aspect = self.material_assets.reference_image(args.get("texture"))
            origin = point(args.get("origin"), "Image corner")
            u = point(args.get("u"), "Image width")
            v = point(args.get("v"), "Image height")
            if (min(u.length(), v.length()) < 1e-4
                    or abs(QVector3D.dotProduct(u.normalized(), v.normalized())) > 1e-4):
                raise ValueError("Choose a non-empty rectangular image frame.")
            name = args.get("name", "")
            if not isinstance(name, str) or len(name) > 256:
                raise ValueError("Choose a valid image name.")
            self._execute(AddImagePlaneCommand(ImagePlane(
                path, origin, u, v, aspect=aspect, name=name)))
        elif op == "texture_position":
            workbench_texture_position.apply(self, args)
        elif op == "join_segments":
            workbench_mesh.join(self, args)
        elif op == "move":
            self._move(args)
        elif op == "delete":
            targets, groups = self._targets(args)
            edges = [obj for obj in targets if isinstance(obj, Edge)]
            faces = [obj for obj in targets if not isinstance(obj, (Group, Edge))]
            commands = [DeleteGroupCommand(group) for group in groups]
            if edges or faces:
                commands.append(EraseSelectionCommand(edges, faces))
            self._execute(commands[0] if len(commands) == 1 else CompoundCommand(commands))
            self.scene.selection.difference_update(targets)
        elif op == "apply_material":
            workbench_materials.apply_material(self, args)
        elif op == "material_edit":
            workbench_materials.edit_material(self, args)
        elif op in {"bim_tag", "bim_untag", "bim_select"}:
            workbench_bim.command(self, args)
        elif op in workbench_delivery.COMMANDS:
            workbench_delivery.command(self, args)
        elif op in workbench_appearance.COMMANDS:
            workbench_appearance.command(self, args, workbench_preferences())
        elif op == "component_place":
            target = point(args.get("point"), "Component location")
            self._execute(workbench_components.place(
                self.scene, args.get("source"), args.get("id"), target))
        elif op in workbench_components.EDIT_COMMANDS:
            workbench_components.command(self, op, args)
        elif op in workbench_solid_text.COMMANDS:
            workbench_solid_text.command(self, op, args, point, direction)
        elif op in workbench_terrain.COMMANDS:
            workbench_terrain.execute(self, args, point)
        elif op in workbench_annotations.COMMANDS:
            self._execute(workbench_annotations.command(self, args, point, direction, document_name))
        elif op in {"make_group", "explode", "component_make"}:
            self._group(op, args)
        elif op == "group_reparent":
            self._reparent_groups(args)
        elif op == "object_batch_rename":
            self._rename_selection(args)
        elif op in {"object_hide", "object_show", "object_lock", "object_unlock",
                    "object_rename", "object_layer"}:
            self._object_attributes(op, args)
        elif op in {"layer_add", "layer_rename", "layer_visible", "layer_lock", "layer_active", "layer_color"}:
            self._edit_layers(op, args)
        elif op == "layer_drafting":
            if (edit := workbench_drafting.layer_command(self.scene, args)) is not None:
                self._execute(edit)
        elif op in {"curve_segments", "edge_soften", "cut_opening"}:
            workbench_entities.command(self, args)
        elif op == "solid_inspector_repair":
            workbench_solid_inspector.repair(self, args)
        elif op in workbench_site.COMMANDS:
            workbench_site.command(self, args)
        elif op == "model_info_clear_location":
            workbench_model_info.clear_location(self)
        elif op == "blender_lighting":
            workbench_blender.set_lighting(self, args)
        elif op in {"scene_add", "scene_update", "scene_show", "scene_rename",
                    "scene_move", "scene_delete"}:
            return self._edit_views(op, args)
        elif op in {"scene_folder_add", "scene_folder_rename", "scene_folder_delete", "scene_tree_move"}:
            self._edit_scene_tree(op, args)
        elif op == "animation_settings":
            if type(args.get("enabled")) is not bool:
                raise ValueError("Enable or disable scene transitions.")
            if any(type(args.get(key)) not in (int, float)
                   or not -math.inf < args[key] < math.inf
                   for key in ("transition", "pause")):
                raise ValueError("Enter finite transition and hold times.")
            settings = SceneAnimation.from_dict(args)
            if settings != self.scene.animation:
                self._execute(SetAnimationCommand(settings))
        elif op == "units_set":
            settings = checked_units(args.get("settings"))
            if settings != units.model_units_of(self.scene):
                self._execute(SetUnitsCommand(settings))
        elif op == "photo_save":
            self.photos.save(self, args)
        elif op in ("copy", "cut"):
            targets, _ = self._targets(args)
            previous, clipboard = self.scene.selection, self.clipboard
            self.scene.selection = set(targets)
            try:
                # Text previews may have started an offscreen Qt application.
                # It has no clipboard consumer or event loop to flush ClipMime.
                app = QGuiApplication.instance()
                publish = app is not None and app.platformName() != "offscreen"
                if not ClipboardMixin.copy_selection(self, publish=publish):
                    raise ValueError("There is no geometry to copy.")
                if op == "cut":
                    self._execute(ClipboardMixin.cut_command(targets))
            except Exception:
                self.scene.selection = previous
                self.clipboard = clipboard
                raise
        elif op in ("paste", "paste_in_place"):
            if not self.clipboard:
                raise ValueError("Copy geometry before pasting.")
            if op == "paste_in_place":
                pasted = PasteTool.in_place(self)
            else:
                target = point(args.get("point"), "Paste location")
                tool = PasteTool()
                tool.on_activate(self)
                pasted = tool.stamp(self, target - self.clipboard["ref"])
            if not pasted:
                raise ValueError(self.history.last_error or self.history.last_rejected
                                 or "The copied geometry could not be pasted.")
        elif op in ("undo", "redo"):
            self._step_history(redo=op == "redo")
        elif isinstance(op, str) and op.startswith("sheet_"):
            self.sheets.command(self, op, args)
        else:
            raise ValueError("Unknown modeling command.")
        return False

    def _put_views(self, scene, home):
        if home is KEEP_VIEWS:
            return
        scene.views_home = None if home is None else {**home, "pane_styles": workbench_appearance.store_panes(self.pane_styles)}

    def download(self, pose=None, home=KEEP_VIEWS) -> bytes:
        if self.scene.edit_group is not None:
            self.end_group_edit()
            self.api_generation += 1
        if pose is not None or home is not KEEP_VIEWS:
            # Saving can update the camera without a modeling revision. The
            # next geometry reply must carry those fields before compact ACKs resume.
            self._saved_view_pending = True
        if pose is not None:
            self.scene.camera_home = camera_document(pose)
        self._put_views(self.scene, home)
        return self._igz_bytes(self.scene)

    def recovery_download(self, pose=None, home=KEEP_VIEWS) -> bytes:
        original = self.scene
        snapshot = copy(original)
        if original.edit_group is not None or original.dimensions:
            self._settle_recovery_edit(snapshot)
        if pose is not None:
            snapshot.camera_home = camera_document(pose)
        self._put_views(snapshot, home)
        return self._igz_bytes(snapshot)

    def _settle_recovery_edit(self, snapshot):
        original = self.scene
        # Only share-back writes a mesh. Other mesh topology can stay shared
        # with the live document, including the old state used for comparison.
        memo = {id(original): snapshot, id(original.mesh): original.mesh}
        groups = [*original.groups, *original.kept_components]
        prototypes = set()
        for level in original._edit_stack:
            groups.append(level["group"])
            mesh = level["mesh"]
            memo[id(mesh)] = mesh
            if (share := level["share"]) is not None:
                _, proto, _, entry_state = share
                prototypes.add(proto)
                memo[id(entry_state)] = entry_state
                if (parts := share.parts) is not None:
                    groups.extend(parts.kids)
                    for _, _, _, _, _, mesh, _, children in parts.flags:
                        memo[id(mesh)] = mesh
                        groups.extend(children)
        for dimension in original.dimensions:
            for anchors in dimension._holds.values():
                for anchor in anchors:
                    memo[id(anchor.mesh)] = anchor.mesh
                    memo[id(anchor.vertex)] = anchor.vertex
                    groups.extend(anchor.chain)
        visited = set()
        while groups:
            group = groups.pop()
            if group not in visited:
                visited.add(group)
                memo[id(group.mesh)] = group.mesh
                groups.extend(group.children or ())
        for proto in prototypes:
            mesh = copy(proto)
            mesh.vertices = list(proto.vertices)
            mesh.edges = list(proto.edges)
            mesh.faces = list(proto.faces)
            mesh._registry = proto._registry.copy()
            mesh._displaced = proto._displaced.copy()
            memo[id(proto)] = mesh
        for name in ("mesh", "groups", "kept_components", "dimensions", "edit_group",
                     "_loose_mesh", "_edit_stack", "_edit_share"):
            setattr(snapshot, name, deepcopy(getattr(original, name), memo))
        snapshot.selection = set()
        snapshot.__dict__.pop("_anchor_placements", None)
        snapshot.end_group_edit()

    @staticmethod
    def _igz_bytes(scene) -> bytes:
        with tempfile.TemporaryDirectory(prefix="formo-workbench-") as folder:
            path = Path(folder) / "model.igz"
            igz.save_scene(scene, path)
            return path.read_bytes()

    def export_glb(self, args) -> bytes:
        if not isinstance(args, dict):
            raise ValueError("Expected GLB export options.")
        materials = args.get("materials", True)
        textures = args.get("textures", True)
        if not isinstance(materials, bool) or not isinstance(textures, bool):
            raise ValueError("Materials and textures must be true or false.")
        ids = args.get("ids")
        only = None if ids is None else set(self._targets({"ids": ids})[0])
        with tempfile.TemporaryDirectory(prefix="formo-workbench-") as folder:
            path = Path(folder) / "model.glb"
            gltf.save_glb(self.scene, path, only=only, include_materials=materials,
                          include_textures=textures)
            return path.read_bytes()


_MESH_TARGET = Document._mesh_target


def _target_table(forward, reverse, limit):
    # Keep the map private until all IDs have been resolved. An early
    # plugin error must not publish an index the command never reached.
    if type(forward) is not dict or (reverse is not None and type(reverse) is not dict):
        return None
    keys = forward.values() if reverse is None else reverse
    if len(keys) > limit or any(type(key) is not str for key in keys):
        return None
    return dict(zip(keys, forward)) if reverse is None else reverse


def _plain_request_layers(scene):
    """Preflight before reading display fields or even an unused layer.

    A substituted descriptor can change the next edge. The live lookup
    stops at its first matching layer and may never touch incomplete rows.
    """
    from core.style import Style

    if (type(scene) is not Scene or Scene.__getattribute__ is not object.__getattribute__
            or Scene.__setattr__ is not object.__setattr__ or type(layers.DEFAULT_LAYER) is not str
            or Style.__getattribute__ is not object.__getattribute__
            or type(vars(Style).get("show_guides")) is not bool
            or layers.Layer.__getattribute__ is not object.__getattribute__
            or {"name", "visible", "locked"}.intersection(vars(layers.Layer))
            or {"layers", "display_style", "section_boxes", "_edit_stack",
                "_open_mesh_ids", "mesh", "__getattr__"}.intersection(vars(Scene))
            or type(vars(Scene).get("version")) is not int
            or type(vars(Scene).get("show_section_cuts")) is not bool
            or type(vars(Scene).get("hide_similar_components")) is not bool):
        return False
    fields = vars(scene)
    return (type(fields.get("layers")) is list and type(fields.get("version")) is int
            and {"display_style", "section_boxes", "_edit_stack", "mesh"}.issubset(fields)
            and all(type(layer) is layers.Layer
                    and {"name", "visible", "locked"}.issubset(vars(layer))
                    for layer in scene.layers))


_CHILD_SLOTS = {key: vars(Group)[key] for key in ("mesh", "images", "xform", "material")}
_POSE_METHODS = {key: vars(QMatrix4x4).get(key) for key in ("map", "data", "determinant", "__mul__")}
_POSE_READ = QMatrix4x4.__getattribute__
_CHILD_WALK = visible_placements
_PAINTED_WALK = iter_painted_placements
_FACE_PAINT = face_paint
_PAINT_ATTRS = effective_attrs
_BACK_DEFAULT = back_is_default
_TRANSLUCENT = materials.is_translucent
_PLACEMENT_TRIANGLES = placement_triangles


_PLACEMENT_POINTS = placement_points
_LOCAL_POINTS = _local_points
_VERTEX_XYZ = {key: vars(QVector3D)[key] for key in ("x", "y", "z")}


def _repeated_mesh(group, *, allow_deferred=False):
    """One parent with plain placements of the same mesh."""
    if (type(group) is not Group or Group.__getattribute__ is not object.__getattribute__
            or vars(Group).get("children") is not _GROUP_FIELDS["children"]
            or "__getattr__" in vars(Group) or type(group.children) is not list or len(group.children) < 8
            or not _plain_groups() or QMatrix4x4.__getattribute__ is not _POSE_READ
            or any(vars(Group).get(k) is not d for k, d in _CHILD_SLOTS.items())
            or any(vars(QMatrix4x4).get(k) is not d for k, d in _POSE_METHODS.items())
            or (group.xform is not None and (type(group.xform) is not QMatrix4x4 or vars(group.xform)))
            or Mesh.__getattribute__ is not object.__getattribute__ or "__getattr__" in vars(Mesh)
            or {"faces", "edges", "vertices"}.intersection(vars(Mesh))):
        return None
    first = group.children[0]
    if type(first) is not Group:
        return None
    mesh = first.mesh
    if type(mesh) is not Mesh and not (allow_deferred and type(mesh) is DeferredMesh):
        return None
    for part in group.children:
        if (type(part) is not Group or part.mesh is not mesh
                or type(part.children) is not list or part.children
                or type(part.images) is not list or part.images
                or type(part.xform) is not QMatrix4x4 or vars(part.xform)):
            return None
    return mesh


def _sibling_bounds(group):
    """Selection uses all children, including ones hidden from the drawing."""
    from core import group as groups
    from core.mesh import standard_point_reads

    if (placement_points is not _PLACEMENT_POINTS or _local_points is not _LOCAL_POINTS
            or groups._local_points is not _LOCAL_POINTS or groups.iter_placements is not _PLACEMENT_WALK):
        return None
    try:
        mesh = _repeated_mesh(group)
        if (mesh is None or type(group.mesh) is not Mesh
                or type(group.mesh.vertices) is not list or group.mesh.vertices
                or type(group.images) is not list or group.images
                or type(mesh.vertices) is not list or not mesh.vertices
                or not standard_point_reads() or "__getattr__" in vars(Vertex)
                or any(vars(QVector3D).get(k) is not d for k, d in _VERTEX_XYZ.items())
                or any(type(v) is not Vertex or type(v.position) is not QVector3D
                       or vars(v.position) for v in mesh.vertices)):
            return None
    except AttributeError:
        return None
    # Compose parent and child in Qt, in the same order as placement_points.
    points = _local_points(mesh)
    poses = (matrix.data() for part, matrix in groups.iter_placements(group) if part is not group)
    return _native.native.repeated_bounds(points, poses)


def _sibling_mesh(scene, group, paints, parent_pose):
    """Only reuse a drawing within one ordinary run of identical child meshes.

    Inspect the siblings before the layer walk binds a child iterator.
    A plugin reader, a painted face or a child with its own subtree can change
    the visibility or positions seen by a later sibling.
    """
    from core.mesh import plain_mesh_rows

    mesh = _repeated_mesh(group, allow_deferred=True)
    if (mesh is None or materials.is_translucent is not _TRANSLUCENT or placement_triangles is not _PLACEMENT_TRIANGLES
            or visible_placements is not _CHILD_WALK or iter_painted_placements is not _PAINTED_WALK
            or face_paint is not _FACE_PAINT or effective_attrs is not _PAINT_ATTRS
            or back_is_default is not _BACK_DEFAULT
            or {"__hash__", "__eq__"}.intersection(vars(Group))
            or group.xform is not parent_pose or group.material is not None
            or (group.layer is not None and type(group.layer) is not str)
            or type(group.hidden) is not bool or not _plain_request_layers(scene)
            or _active_default(scene) != "" or scene._edit_stack
            or vars(Scene).get("show_hidden_geometry") is not False
            or scene.show_hidden_geometry is not False
            or {"__hash__", "__eq__"}.intersection(vars(Mesh))
            or not standard_edge_reads()
            or {"__hash__", "__eq__"}.intersection(vars(Vertex))
            or any(vars(Face).get(k) is not d for k, d in _FACE_SLOTS.items())
            or {"hidden", "owner", "children", "locked"}.intersection(vars(Face))
            or {"attrs", "owner", "children"}.intersection(vars(Edge))
            or any(vars(Edge).get(k) is not d for k, d in _EDGE_SLOTS.items())):
        return None
    if any(type(node) is not Group for node in paints):
        return None
    for part in group.children:
        if (part.material is not None or paints.get(part, False) is not None
                or type(part.hidden) is not bool or (part.layer is not None and type(part.layer) is not str)):
            return None
    if type(mesh) is not DeferredMesh:
        if not plain_mesh_rows(mesh) or any(f.attrs or type(f.interior) is not bool for f in mesh.faces):
            return None
    return mesh


def _loaded_siblings(scene, group, paints, part, mesh, pending):
    """Loading the first mesh can call arbitrary code. Only use a template
    if the iterator still walks the checked list of ordinary children.
    """
    children, pose = pending
    try:
        return (type(mesh) is Mesh and type(group) is Group and _plain_groups()
                and id is _POSITION_ID and group.children is children
                and any(child is part for child in children)
                and _sibling_mesh(scene, group, paints, pose) is mesh)
    except AttributeError:
        return False


def _editable_mesh_targets(doc, scene, requested):
    """Check a large ordinary command against the current layer table.

    The ID cache survives metadata replies. It carries no permissions.
    Groups, collisions, custom readers and incomplete tables are resolved
    in the normal request order by Document._targets.
    """
    if (not _plain_snapshot_tables(doc) or "_mesh_target" in vars(doc)
            or vars(Document).get("_mesh_target") is not _MESH_TARGET
            or any({"_faces_by_id", "_edges_by_id"}.intersection(vars(cls))
                   for cls in Document.__mro__[:-1])
            or editable_edge is not _EDITABLE_EDGE or id is not _POSITION_ID
            or not standard_edge_reads() or not _plain_request_layers(scene)
            or {"attrs", "children", "owner", "locked"}.intersection(vars(Edge))
            or {"hidden", "children", "owner", "locked"}.intersection(vars(Face))
            or any(vars(Edge).get(k) is not d for k, d in _EDGE_SLOTS.items())
            or vars(Face).get("attrs") is not _FACE_SLOTS["attrs"]):
        return None
    edges = faces = None
    targets = []
    by_layer = {}
    # Don't scan a large published ID table to validate a sparse request.
    limit = 16 * len(requested)
    for key, group in requested.items():
        if group is not None or type(key) is not str:
            return None
        if key.startswith("edge-"):
            if edges is None:
                edges = _target_table(doc.edge_ids, doc._edges_by_id, limit)
                if edges is None:
                    return None
            obj = edges.get(key)
            if (type(obj) is not Edge or not hasattr(obj, "v0")
                    or type(getattr(obj, "soft", None)) is not bool
                    or type(getattr(obj, "hidden", None)) is not bool):
                return None
            name = getattr(obj, "layer", None)
            omit, seam = False, obj.soft or obj.hidden
        elif key.startswith("face-"):
            if faces is None:
                faces = _target_table(doc.face_ids, doc._faces_by_id, limit)
                if faces is None:
                    return None
            obj = faces.get(key)
            if type(obj) is not Face or type(getattr(obj, "attrs", None)) is not dict:
                return None
            if obj.attrs and any(type(k) is not str for k in obj.attrs):
                return None
            name = obj.attrs.get("layer")
            # An already published interior face still has an editable ID.
            omit, seam = obj.attrs.get("hidden", False), False
        else:
            return None
        if (name is not None and type(name) is not str) or type(omit) is not bool:
            return None
        targets.append(obj)
        # Permission is the conjunction over all requested IDs. A single
        # seam or omitted face vetoes its whole layer. Preserve every
        # target for the open-mesh membership check and the result.
        tag = name or ""
        if tag not in by_layer or omit or seam:
            by_layer[tag] = obj, (tag, omit, seam)

    inherited = _active_default(scene)
    if inherited is None:
        return None
    default = None
    if inherited:
        default = next((obj for obj, (name, _, _) in by_layer.values()
                        if not name or name == layers.DEFAULT_LAYER), None)
        if default is None:
            # All explicit. In particular, do not touch a deferred mesh.
            inherited = ""
        elif (type(scene.mesh) is not Mesh or Mesh.__getattribute__ is not object.__getattribute__
              or {"faces", "edges"}.intersection(vars(Mesh))
              or type(vars(scene.mesh).get("faces")) is not list
              or type(vars(scene.mesh).get("edges")) is not list):
            return None
        else:
            memo = vars(scene).get("_open_mesh_ids")
            if memo is not None and (type(memo) is not tuple or len(memo) != 2
                                     or type(memo[0]) is not tuple or len(memo[0]) != 4
                                     or any(type(k) is not int for k in memo[0])
                                     or type(memo[1]) is not set
                                     or any(type(i) is not int for i in memo[1])):
                return None
    flags = _mesh_flags(scene, targets, [row for _, row in by_layer.values()], inherited)
    if flags is None:
        return None
    permitted = all(bits & 2 for bits in flags)
    if default is not None:
        if not permitted:
            # ID resolution checks all ordinary edges before testing any
            # face permissions. Only populate the membership cache when an
            # edge is certain to request it, even on a rejected command.
            default = next((obj for obj in targets
                            if type(obj) is Edge and not obj.soft and not obj.hidden
                            and layers.layer_of(obj) == layers.DEFAULT_LAYER), None)
            if default is None:
                return None
        # IDs may have survived a mesh replacement since publication.
        # Use the same live membership cache as Scene._layer_state.
        if scene._open_group_layer(default) != inherited:
            return None
        members = scene._open_mesh_ids[1]
        if any(id(obj) not in members for obj in targets):
            return None
    if faces is not None:
        doc._faces_by_id = faces
    if edges is not None:
        doc._edges_by_id = edges
    if not permitted:
        # The ordinary path also resolves every ID before deciding.
        # Both reverse maps have now been published in the same state.
        raise ValueError("Choose an editable object.")
    return targets


def checked_public_origin(value):
    origin = urlsplit(value)
    if (origin.scheme != "https" or not origin.hostname or origin.username is not None
            or origin.path or origin.query or origin.fragment or origin.geturl() != value
            or any(character.isspace() for character in value)):
        raise ValueError("Choose a public HTTPS origin without a path, for example https://formo.example.com.")
    _ = origin.port  # Validate an explicitly specified port.
    return value


class WorkbenchServer(HTTPServer):
    """Serialize edits and IGZ work on one thread, as in the existing app."""

    def __init__(self, port: int, web_dir: Path | None, public_origin: str | None = None):
        if public_origin and web_dir is None:
            raise ValueError("Public mode requires the built Web workbench.")
        self.public_origin = checked_public_origin(public_origin) if public_origin else None
        if self.public_origin:
            from core.paths import user_log_dir
            scope = hashlib.sha256(self.public_origin.encode()).hexdigest()[:20]
            self.public_profiles = user_log_dir() / "web-preferences" / scope
        self.public_sessions = {}
        self.video_exports = VideoExports()
        self.blender_renders = workbench_blender.Renders()
        self.about_updates = workbench_about.Updates()
        self.sheet_prints = workbench_sheets.SheetPrints()
        self.bridges = workbench_mcp.Bridges()
        from scripts.workbench_assistant import Assistant
        self.assistant = Assistant()
        self.desktop_token = os.environ.get("FORMO_WORKBENCH_DESKTOP_TOKEN", "") if web_dir is None else ""
        self.extensions = WorkbenchExtensions()
        self.sessions: dict[str, Document] = {}
        self.web_session_deadlines: dict[str, float] = {}
        super().__init__(("127.0.0.1", port), WorkbenchHandler)
        self.origin = f"http://127.0.0.1:{self.server_port}"
        self.web_dir = web_dir

    def service_actions(self):
        # HTTPServer runs this after every request and on idle ticks. Never
        # block the document thread waiting for a revision or a slow reader.
        self.bridges.flush_revisions(self.sessions)
        self.video_exports.reap()
        now = monotonic()
        for session, deadline in list(self.web_session_deadlines.items()):
            if deadline <= now:
                self.close_session(session)
        for document in self.sessions.values():
            document.sheets.raster.reap(now)
            if document.pending_import is not None and document.pending_import.expired():
                document.close_import()

    def touch_web_session(self, session):
        self.web_session_deadlines[session] = monotonic() + WEB_SESSION_TTL

    def close_session(self, session):
        self.bridges.stop(session)
        self.assistant.stop(session)
        self.public_sessions.pop(session, None)
        self.web_session_deadlines.pop(session, None)
        document = self.sessions.pop(session)
        self.video_exports.cancel(session)
        self.blender_renders.remove(session)
        self.sheet_prints.close(session)
        document.close()

    def server_close(self):
        self.bridges.close()
        super().server_close()
        self.assistant.close()
        try:
            self.video_exports.close()
        finally:
            self.blender_renders.close()
            self.sheet_prints.close()
            for document in self.sessions.values():
                document.close()
            self.sessions.clear()
            self.web_session_deadlines.clear()
            self.public_sessions.clear()

    def get_request(self):
        connection, peer = super().get_request()
        connection.settimeout(10)
        return connection, peer

    def shutdown_request(self, request):
        # A deferred reply owns just the socket, never the request handler.
        if request not in self.bridges.revision_waits:
            super().shutdown_request(request)


def _compact_json(value):
    return json.dumps(value, separators=(",", ":"), allow_nan=False)


_COMPACT = _compact_json
_DUMPS = json.dumps
_QUOTE = encode_basestring_ascii
_ENCODER = json.JSONEncoder
_ENCODER_METHODS = {k: vars(_ENCODER).get(k) for k in ("__init__", "encode", "iterencode")}
_MAKE_ENCODER = getattr(json.encoder, "c_make_encoder", None)


def _batch_preview(data):
    # The two endpoints share the geometry fields. A saved view adds a
    # camera outside the mesh. A component returns the mesh directly.
    if (_compact_json is not _COMPACT or json.dumps is not _DUMPS
            or encode_basestring_ascii is not _QUOTE or json.JSONEncoder is not _ENCODER
            or getattr(json.encoder, "encode_basestring_ascii", None) is not _QUOTE
            or getattr(json.encoder, "c_make_encoder", None) is not _MAKE_ENCODER
            or any(vars(_ENCODER).get(k) is not f for k, f in _ENCODER_METHODS.items())
            or type(data) is not dict or any(type(k) is not str for k in data)):
        return False
    mesh = data.get("mesh", data)
    if type(mesh) is not dict or any(type(k) is not str for k in mesh):
        return False
    faces, lines = mesh.get("triangles"), mesh.get("edges")
    return type(faces) is list and type(lines) is list and len(faces) + len(lines) >= 256


def _snapshot_json(snapshot):
    """Use the batched geometry encoder for full scenes and large edits."""
    mesh = snapshot.get("mesh")
    # Splitting out the drawing arrays costs more than it saves for small
    # patches. Shared prototypes can have many objects but no loose geometry.
    if mesh is None or (len(mesh["triangles"]) + len(mesh["edges"])
                        + len(snapshot.get("objects", ())) < 256):
        return _compact_json(snapshot).encode()
    outlines, objects = mesh.get("face_outlines"), snapshot.get("objects")
    # Group transforms are large enough to benefit from sharing the
    # encoder's axes and coordinate spellings. Short patches stay as-is.
    members = {key: mesh[key] for key in ("frames", "instance_placements")
               if type(mesh.get(key)) in (dict, list) and len(mesh[key]) >= 256}
    arrays = _native.require().workbench_geometry_json(
        mesh["triangles"], mesh["edges"], encode_basestring_ascii, _compact_json,
        outlines=outlines, objects=objects, members=tuple(members.values()))

    # Join once. Each nested bytes concatenation used to copy the full mesh.
    def fragments(fields, raw):
        parts = [b"{"]
        for i, (key, value) in enumerate(fields.items()):
            if i:
                parts.append(b",")
            parts.append(encode_basestring_ascii(key).encode() + b":")
            if key in raw:
                parts.extend(raw[key])
            else:
                parts.append(_compact_json(value).encode())
        parts.append(b"}")
        return parts

    raw = {"triangles": [arrays[0]], "edges": [arrays[1]]}
    if outlines is not None:
        raw["face_outlines"] = [arrays[2]]
    offset = 2 + (outlines is not None) + (objects is not None)
    for key, encoded in zip(members, arrays[offset:], strict=True):
        raw[key] = [encoded]
    fields = {"mesh": fragments(mesh, raw)}
    if objects is not None:
        fields["objects"] = [arrays[offset - 1]]
    return b"".join(fragments(snapshot, fields))


class WorkbenchHandler(BaseHTTPRequestHandler):
    server: WorkbenchServer

    def _headers(self, code, mime, length, **headers):
        self.send_response(code)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(length))
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Cache-Control", "no-store")
        if cookie := getattr(self, "public_cookie", None):
            self.send_header("Set-Cookie", cookie)
        for name, value in headers.items():
            self.send_header(name.replace("_", "-"), value)
        self.end_headers()

    def _bytes(self, code, mime, payload, **headers):
        self._headers(code, mime, len(payload), **headers)
        self.wfile.write(payload)

    def _json(self, data, status=HTTPStatus.OK, **headers):
        self._bytes(status, "application/json", _compact_json(data).encode(), **headers)

    _standard_handler = _json

    def _send_preview(self, send, data):
        # Custom handlers receive the original object and are bound before
        # projecting the view, just as they are for other API replies.
        if (type(send) is MethodType and send.__self__ is self
                and send.__func__ is WorkbenchHandler._standard_handler
                and _batch_preview(data)):
            payload = _native.native.workbench_preview_json(
                data, encode_basestring_ascii, _compact_json)
            if payload is not None:
                self._bytes(HTTPStatus.OK, "application/json", payload)
                return
        send(data)

    def _send_snapshot(self, doc, state, status=HTTPStatus.OK):
        self._bytes(status, "application/json", _snapshot_json(self._versioned(doc, state)))

    def _sync_version(self, options):
        return self.headers.get("X-Formo-Sync") or options.get("sync", [""])[0]

    def _document_snapshot(self, doc, session, **options):
        if self.headers.get("X-Formo-Geometry") == "prototypes-v1":
            query = parse_qs(urlsplit(self.path).query, keep_blank_values=True)
            if self._sync_version(query) == "3":
                options["prototypes"] = True
        return doc.snapshot(session, _wire=True, **options)

    def _versioned(self, doc, state):
        options = parse_qs(urlsplit(self.path).query, keep_blank_values=True)
        version = self._sync_version(options)
        if version in ("1", "2", "3") or "base" in options:
            state["revision"] = doc.revision
            state["document_id"] = doc.scene.document_id
        if version in ("2", "3") and (mesh := state.get("mesh")) is not None:
            mesh["instance_placements"] = {uid: doc.instance_placements[uid]
                                           for uid in mesh.get("instance_groups", ())
                                           if uid in doc.instance_placements}
        return state

    def _body(self, media_type, limit):
        if self.headers.get_content_type() != media_type:
            raise ValueError(f"Expected {media_type}.")
        length = int(self.headers.get("Content-Length", "0"))
        if not 0 < length <= limit:
            raise ValueError("Invalid request size.")
        payload = self.rfile.read(length)
        if len(payload) != length:
            raise ValueError("The request body ended early.")
        return payload

    def _video_request(self, session, action):
        exports = self.server.video_exports
        if self.command == "GET" and action == "video-capability":
            self._json({"available": video_available()})
            return
        if self.command != "POST":
            raise KeyError("Endpoint not found.")
        try:
            if action == "video-start":
                exports.start(session, json.loads(self._body("application/json", MAX_COMMAND)))
            elif action == "video-frame":
                exports.get(session).write(self._body("image/png", MAX_VIDEO_FRAME))
            elif action == "video-cancel":
                self._body("application/json", MAX_COMMAND)
                exports.cancel(session)
            elif action == "video-finish":
                self._body("application/json", MAX_COMMAND)
                path = exports.get(session).finish()
                try:
                    with path.open("rb") as video:
                        self._headers(HTTPStatus.OK, "application/octet-stream", path.stat().st_size,
                                      Content_Disposition='attachment; filename="scenes.mkv"')
                        shutil.copyfileobj(video, self.wfile, 1024 * 1024)
                finally:
                    exports.cancel(session)
                return
            else:
                raise KeyError("Endpoint not found.")
        except VideoError as exc:
            exports.cancel(session)
            raise ValueError(str(exc)) from exc
        self._json({})

    def _open_upload(self, query, session, *, clipboard=None):
        payload = self._body("application/octet-stream", MAX_UPLOAD)
        name = parse_qs(query).get("name", [f"Model{DOCUMENT_SUFFIX}"])[0]
        name = name.replace("\\", "/").rsplit("/", 1)[-1]
        if Path(name).suffix.lower() not in DOCUMENT_SUFFIXES:
            raise ValueError("Choose a .fm or .igz document.")
        with tempfile.TemporaryDirectory(prefix="formo-workbench-") as folder:
            path = Path(folder) / "model.igz"
            path.write_bytes(payload)
            try:
                doc = Document(path, name, embedded_only=True)
                doc.clipboard = clipboard
                return doc, self._document_snapshot(doc, session)
            except (ValueError, OSError, KeyError, TypeError, AttributeError, BadZipFile) as exc:
                raise ValueError(f"Could not open the FORMO document: {exc}") from exc

    def _api(self, parts, query):
        if parts == ["api", "workbench-mcp"]:
            token = self.headers.get("Authorization", "").removeprefix("Bearer ")
            if (self.command != "POST" or not token or self.headers.get("Origin") is not None
                    or self.headers.get("Sec-Fetch-Mode") is not None):
                raise KeyError("Endpoint not found.")
            args = json.loads(self._body("application/json", MAX_COMMAND))
            if not isinstance(args, dict):
                raise ValueError("Expected a workbench tool.")
            if args.get("tool") == "wait_revision":
                wait = self.server.bridges.wait_revision(self.server.sessions, token, args)
                if len(self.server.bridges.revision_waits) >= 16:
                    self._json({"error": "Too many revision observers."}, HTTPStatus.TOO_MANY_REQUESTS)
                    return
                self.close_connection = True
                # The one-byte wakeup follows the headers in a separate write.
                self.connection.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                self.connection.setblocking(False)
                self._headers(HTTPStatus.OK, "application/json", 1, Connection="close")
                self.server.bridges.revision_waits[self.connection] = wait
                return
            self._json(self.server.bridges.call(self.server.sessions, token, args))
            return
        if parts == ["api", "walkthrough-preferences"]:
            if (self.headers.get("X-Formo-Client") != "desktop"
                    or self.headers.get("Origin") is not None
                    or self.headers.get("Sec-Fetch-Mode") is not None
                    or self.command not in ("GET", "POST")):
                raise KeyError("Endpoint not found.")
            from tools.walkthrough import eye_height, look_sensitivity, set_eye_height
            store = workbench_preferences()
            if self.command == "POST":
                args = json.loads(self._body("application/json", MAX_COMMAND))
                value = args.get("eye_height") if isinstance(args, dict) else None
                if type(value) not in (int, float) or not 0.05 <= value <= 100.0:
                    raise ValueError("Eye height must be between 0.05 and 100 metres.")
                set_eye_height(value, store)
                store.sync()
                if store.status() != QSettings.Status.NoError:
                    raise ValueError("Could not save the eye height.")
            self._json({"eye_height": eye_height(store), "look_sensitivity": look_sensitivity(store)})
            return
        if parts in (["api", "about"], ["api", "about-update"]):
            desktop = (self.headers.get("X-Formo-Client") == "desktop"
                       and self.headers.get("Origin") is None
                       and self.headers.get("Sec-Fetch-Mode") is None)
            if parts[-1] == "about" and self.command == "GET":
                self._json(workbench_about.snapshot(desktop))
            elif parts[-1] == "about-update" and desktop and self.command in ("GET", "POST"):
                if self.command == "POST":
                    self._body("application/json", MAX_COMMAND)
                self._json(self.server.about_updates.start() if self.command == "POST"
                           else self.server.about_updates.status())
            else:
                raise KeyError("Endpoint not found.")
            return
        if parts in (["api", "ndof-preferences"], ["api", "ndof-profile"]):
            if (sys.platform != "win32" or self.headers.get("X-Formo-Client") != "desktop"
                    or self.headers.get("Origin") is not None
                    or self.headers.get("Sec-Fetch-Mode") is not None):
                raise KeyError("Endpoint not found.")
            from scripts import workbench_ndof
            if parts[-1] == "ndof-profile" and self.command == "POST":
                from core.ndof_profiles import profile_from_dict, profile_to_dict
                raw = json.loads(self._body("application/json", MAX_COMMAND).decode("utf-8"))
                self._json(profile_to_dict(profile_from_dict(raw)))
            elif parts[-1] == "ndof-preferences" and self.command == "GET":
                self._json(workbench_ndof.preferences(workbench_preferences()))
            elif parts[-1] == "ndof-preferences" and self.command == "POST":
                raw = json.loads(self._body("application/json", MAX_COMMAND))
                self._json(workbench_ndof.save_preferences(workbench_preferences(), raw))
            else:
                raise KeyError("Endpoint not found.")
            return
        if parts == ["api", "navigation-preferences"] and self.command == "GET":
            self._json(navigation_preferences(workbench_preferences()))
            return
        if parts == ["api", "workspace-preferences"]:
            if (self.headers.get("X-Formo-Client") != "desktop"
                    or self.headers.get("Origin") is not None
                    or self.headers.get("Sec-Fetch-Mode") is not None):
                raise KeyError("Endpoint not found.")
            store = workbench_preferences()
            if self.command == "GET":
                self._json(workbench_workspace.read(store))
            elif self.command == "POST":
                options = json.loads(self._body("application/json", MAX_COMMAND))
                self._json(workbench_workspace.write(store, options))
            else:
                raise KeyError("Endpoint not found.")
            return
        if parts == ["api", "import-preferences"]:
            store = workbench_preferences()
            settings_query = parse_qs(query)
            general = settings_query.get("general") == ["1"]
            extended = general and settings_query.get("document") == ["1"]
            if self.command == "GET":
                payload = workbench_imports.preferences(store)
            elif self.command == "POST":
                values = json.loads(self._body("application/json", MAX_COMMAND))
                navigation = values.pop("navigation", None) if general and isinstance(values, dict) else None
                if extended:
                    save = values.pop("save", None) if isinstance(values, dict) else None
                    group_edit = values.pop("group_edit", None) if isinstance(values, dict) else None
                    document_preferences.validate(save, group_edit)
                if general:
                    required = {*NAVIGATION_KEYS, "chinese"}
                    optional = {"sidebar_labels", "selection_outline", "interface_theme",
                                "accent", "window_temperature_kelvin"}
                    if (not isinstance(navigation, dict)
                            or not required <= navigation.keys() <= required | optional
                            or any(type(navigation[key]) is not bool for key in required)
                            or ("sidebar_labels" in navigation and type(navigation["sidebar_labels"]) is not bool)
                            or ("interface_theme" in navigation and navigation["interface_theme"] not in INTERFACE_THEMES)
                            or ("accent" in navigation and navigation["accent"] not in INTERFACE_ACCENTS)
                            or ("window_temperature_kelvin" in navigation
                                and not valid_window_temperature(navigation["window_temperature_kelvin"]))
                            or navigation.get("selection_outline") not in (None, *SELECTION_OUTLINES)):
                        raise ValueError("Choose valid navigation and appearance preferences.")
                payload = workbench_imports.save_preferences(store, values)
                if general:
                    for key in NAVIGATION_KEYS:
                        store.setValue("nav/" + key, "1" if navigation[key] else "0")
                    store.setValue("workbench/language", "zh-CN" if navigation["chinese"] else "en")
                    if "sidebar_labels" in navigation:
                        store.setValue("workbench/sidebar_labels", "1" if navigation["sidebar_labels"] else "0")
                    for key in ("interface_theme", "accent", "window_temperature_kelvin"):
                        if key in navigation:
                            store.setValue("workbench/" + key, navigation[key])
                    if "selection_outline" in navigation:
                        if navigation["selection_outline"] is None:
                            store.remove("workbench/selection_outline")
                        else:
                            store.setValue("workbench/selection_outline", navigation["selection_outline"])
                    if extended:
                        document_preferences.store_values(store, save, group_edit)
                    store.sync()
                    if store.status() != QSettings.Status.NoError:
                        raise ValueError("Could not save navigation preferences.")
                    if extended:
                        for session, document in self.server.sessions.items():
                            if not self.server.public_origin or self.server.public_sessions[session] == self.public_profile:
                                document.apply_document_preferences(save, group_edit)
            else:
                raise KeyError("Endpoint not found.")
            if general:
                payload["navigation"] = navigation_preferences(store)
            if extended:
                payload["save"] = document_preferences.saving(store)
                payload["group_edit"] = document_preferences.group_edit(store)
            self._json(payload)
            return
        if parts == ["api", "extensions"]:
            if (self.headers.get("X-Formo-Client") != "desktop"
                    or self.headers.get("Origin") is not None
                    or self.headers.get("Sec-Fetch-Mode") is not None):
                raise KeyError("Endpoint not found.")
            language = parse_qs(query).get("language", ["en"])[0]
            if self.command == "GET":
                self._json(self.server.extensions.view(language))
            elif self.command == "POST":
                args = json.loads(self._body("application/json", MAX_COMMAND))
                self._json(self.server.extensions.change(args, language))
            else:
                raise KeyError("Endpoint not found.")
            return
        sessions = self.server.sessions
        if (self.command == "POST" and parts in
                (["api", "session"], ["api", "session", "open"])):
            session = uuid4().hex
            if parts[-1] == "open":
                doc, snapshot = self._open_upload(query, session)
            else:
                options = json.loads(self._body("application/json", MAX_COMMAND))
                kind = options.get("kind", "demo") if isinstance(options, dict) else None
                if kind not in ("new", "demo"):
                    raise ValueError("Choose a new document or the sample.")
                if kind == "new" and "startup_units" in options:
                    if (self.headers.get("X-Formo-Client") != "desktop"
                            or self.headers.get("Origin") is not None
                            or self.headers.get("Sec-Fetch-Mode") is not None):
                        raise KeyError("Endpoint not found.")
                    workbench_workspace.apply_startup_units(workbench_preferences(), options["startup_units"],
                                                            options.get("ask_units"))
                doc = Document(DEMO, DEMO.name) if kind == "demo" else Document()
                snapshot = self._document_snapshot(doc, session)
            sessions[session] = doc
            if self.server.public_origin:
                self.server.public_sessions[session] = self.public_profile
            if self.server.public_origin or self.headers.get("X-Formo-Client") == "web":
                self.server.touch_web_session(session)
            self._send_snapshot(doc, snapshot, HTTPStatus.CREATED)
            return
        if len(parts) not in (3, 4) or parts[:2] != ["api", "session"]:
            raise KeyError("Endpoint not found.")
        session = parts[2]
        action = parts[3] if len(parts) == 4 else ""
        if self.server.public_origin and self.server.public_sessions.get(session) != self.public_profile:
            raise KeyError("Document session not found.")
        web_session = session in self.server.web_session_deadlines
        if self.command == "POST" and action == "retire":
            if web_session:
                self.server.close_session(session)
            elif session in sessions:
                raise KeyError("Endpoint not found.")
            self._json({})
            return
        if session not in sessions:
            raise KeyError("Document session not found.")
        doc = sessions[session]
        if web_session:
            self.server.touch_web_session(session)
        if action.startswith("video-"):
            self._video_request(session, action)
        elif self.command == "POST" and action == "heartbeat" and web_session:
            self._json({})
        elif self.command == "DELETE" and action == "":
            self.server.close_session(session)
            self._json({})
        elif self.command == "GET" and action == "":
            self._send_snapshot(doc, self._document_snapshot(doc, session))
        elif self.command == "POST" and action == "saved-name":
            if (web_session or self.headers.get("X-Formo-Client") != "desktop"
                    or self.headers.get("Origin") is not None or self.headers.get("Sec-Fetch-Mode") is not None):
                raise KeyError("Endpoint not found.")
            args = json.loads(self._body("application/json", MAX_COMMAND))
            name = args.get("name") if isinstance(args, dict) else None
            if (not isinstance(name, str) or not 1 <= len(name) <= 255
                    or any(c in name for c in ("/", "\\", "\0", "\r", "\n"))
                    or Path(name).name != name or Path(name).suffix.lower() not in DOCUMENT_SUFFIXES):
                raise ValueError("Choose a .fm or .igz document name.")
            # This acknowledges a completed desktop write, not a modeling edit.
            doc.name = name
            self._json({"name": name})
        elif self.command == "POST" and action == "import-prepare":
            options = parse_qs(query)
            kind = options.get("kind", [""])[0]
            if kind in workbench_imports.DESKTOP_FORMATS and (
                    self.headers.get("X-Formo-Client") != "desktop"
                    or self.headers.get("Origin") is not None
                    or self.headers.get("Sec-Fetch-Mode") is not None):
                raise KeyError("This import format is available on the desktop.")
            doc.close_import()
            payload = self._body("application/octet-stream", workbench_imports.MAX_BUNDLE)
            doc.pending_import = workbench_imports.PendingImport(kind, payload, workbench_preferences())
            try:
                info = doc.pending_import.info(options.get("discover") == ["1"])
            except Exception:
                doc.close_import()
                raise
            self._json(info)
        elif self.command == "POST" and action == "import-companions":
            pending = doc.pending_import
            if (pending is None or pending.kind != "obj"
                    or parse_qs(query).get("id") != [pending.id]):
                raise ValueError("Choose the import files again.")
            try:
                pending.add_companions(self._body("application/octet-stream", workbench_imports.MAX_BUNDLE))
                info = pending.info(True)
            except Exception:
                doc.close_import()
                raise
            self._json(info)
        elif self.command == "POST" and action == "import-cancel":
            args = json.loads(self._body("application/json", MAX_COMMAND))
            if (isinstance(args, dict) and doc.pending_import is not None
                    and args.get("id") == doc.pending_import.id):
                doc.close_import()
            self._json({})
        elif self.command == "POST" and action == "import-model":
            args = json.loads(self._body("application/json", MAX_COMMAND))
            if (not isinstance(args, dict) or doc.pending_import is None
                    or args.get("id") != doc.pending_import.id):
                raise ValueError("Choose the import files again.")
            try:
                stats = doc.pending_import.apply(doc, args, workbench_preferences())
            finally:
                doc.close_import()
            doc.api_generation += 1
            self._json({"document": self._versioned(doc, self._document_snapshot(doc, session)), "imported": stats})
        elif self.command == "GET" and action == "materials":
            self._json({"library": doc.material_assets.catalog()})
        elif self.command in ("GET", "POST") and action == "appearance":
            settings = workbench_preferences()
            if self.command == "POST":
                args = json.loads(self._body("application/json", MAX_COMMAND))
                shown = workbench_appearance.scene_for_pane(doc.scene, doc.pane_styles.get(doc.pane(args)))
                workbench_appearance.update_library(shown, args, settings)
            self._json({"styles": workbench_appearance.catalog(settings)})
        elif self.command == "POST" and action == "watermark-import":
            options = parse_qs(query)
            name = options.get("name", ["Watermark.png"])[0]
            slot = doc.pane({"pane": int(options.get("pane", ["1"])[0])})
            data = self._body("application/octet-stream", workbench_appearance.MAX_WATERMARK_UPLOAD)
            workbench_appearance.import_watermark(doc, name, data, slot)
            doc.api_generation += 1
            self._send_snapshot(doc, self._document_snapshot(doc, session))
        elif self.command == "GET" and action == "watermark-image":
            options = parse_qs(query)
            ident = options.get("id", [""])[0]
            preset = options.get("style", [None])[0]
            slot = doc.pane({"pane": int(options.get("pane", ["1"])[0])})
            shown = workbench_appearance.scene_for_pane(doc.scene, doc.pane_styles.get(slot))
            data = workbench_appearance.watermark_thumbnail(
                shown, ident, preset, workbench_preferences() if preset is not None else None)
            self._bytes(HTTPStatus.OK, "image/png", data)
        elif self.command == "GET" and action == "bim":
            self._json(workbench_bim.snapshot(doc))
        elif action in ("bim-delivery", "bim-delivery-package", "bim-delivery-zip"):
            if (web_session or self.headers.get("X-Formo-Client") != "desktop"
                    or self.headers.get("Origin") is not None
                    or self.headers.get("Sec-Fetch-Mode") is not None):
                raise KeyError("Project delivery is available on the desktop.")
            if action == "bim-delivery" and self.command == "GET":
                self._json(workbench_delivery.snapshot(doc))
            elif action == "bim-delivery-package" and self.command == "POST":
                from secrets import compare_digest
                args = json.loads(self._body("application/json", MAX_COMMAND))
                token = args.get("token") if isinstance(args, dict) else None
                if (not isinstance(token, str) or len(self.server.desktop_token) < 32
                        or not compare_digest(self.server.desktop_token.encode(), token.encode())):
                    raise KeyError("Package validation requires the private desktop service.")
                if doc.delivery_job is not None and doc.delivery_job.status()["state"] == "working":
                    raise ValueError("File validation is already running for this project.")
                doc.close_delivery()
                doc.delivery_job = workbench_delivery.DeliveryJob(doc, args)
                self._json({"state": "working"})
            elif action == "bim-delivery-package" and self.command == "GET" and doc.delivery_job is not None:
                if doc.delivery_job.revision != doc.revision:
                    doc.close_delivery()
                    self._json({"state": "error", "error": "The project changed. Build the package again."})
                else:
                    self._json(doc.delivery_job.status())
            elif action == "bim-delivery-zip" and self.command == "GET" and doc.delivery_job is not None:
                if doc.delivery_job.revision != doc.revision:
                    raise ValueError("The project changed. Build the package again.")
                if doc.delivery_job.status()["state"] != "ready":
                    raise ValueError("The verified package is not ready.")
                self._bytes(HTTPStatus.OK, "application/zip", doc.delivery_job.output.read_bytes())
            else:
                raise KeyError("Endpoint not found.")
        elif self.command == "GET" and action == "bim-export":
            options = parse_qs(query)
            fmt = options.get("format", [""])[0]
            schema = options.get("schema", ["IFC4"])[0]
            mime, payload = workbench_bim.export(doc, fmt, schema)
            name = Path(doc.name).with_suffix("." + fmt).name
            self._bytes(HTTPStatus.OK, mime, payload,
                        Content_Disposition=f"attachment; filename*=UTF-8''{quote(name, safe='')}")
        elif self.command == "GET" and action == "material-texture":
            ident = parse_qs(query).get("id", [""])[0]
            self._bytes(HTTPStatus.OK, "image/png", doc.material_assets.thumbnail(ident))
        elif self.command == "POST" and action == "material-texture":
            name = parse_qs(query).get("name", ["Texture.png"])[0]
            data = self._body("application/octet-stream", workbench_materials.MAX_TEXTURE_UPLOAD)
            self._json(doc.material_assets.upload(data, name))
        elif self.command == "GET" and action == "render-scene":
            self._send_preview(self._json, doc.render_scene(session, parse_qs(query).get("view", [None])[0]))
        elif self.command == "POST" and action == "terrain-import":
            options = parse_qs(query)
            data = self._body("application/octet-stream", workbench_terrain.MAX_CSV)
            doc._execute(workbench_terrain.import_survey(
                doc.scene, data, options.get("name", [""])[0],
                options.get("coordinates", ["local"])[0],
                int(options.get("zone", ["0"])[0]), options.get("northern", [""])[0]))
            doc.api_generation += 1
            self._send_snapshot(doc, self._document_snapshot(doc, session))
        elif self.command == "POST" and action == "layer-pattern-import":
            options = parse_qs(query)
            if options.get("base", [doc.revision]) != [doc.revision]:
                self._json({"error": "The document changed. Import the pattern again."}, HTTPStatus.CONFLICT)
                return
            data = self._body("application/octet-stream", workbench_drafting.MAX_PATTERN_FILE)
            command, info = workbench_drafting.import_patterns(doc.scene, options.get("kind", [None])[0], data)
            if command is not None:
                doc._execute(command)
                doc.api_generation += 1
            snapshot = self._document_snapshot(doc, session)
            snapshot["drafting_import"] = info
            self._send_snapshot(doc, snapshot)
        elif self.command == "GET" and action == "terrain-profile":
            self._json(workbench_terrain.profile(doc, parse_qs(query).get("id", [None])[0]))
        elif self.command == "GET" and action == "terrain-profile-csv":
            name, data = workbench_terrain.csv(doc, parse_qs(query).get("id", [None])[0])
            self._bytes(HTTPStatus.OK, "text/csv; charset=utf-8", data,
                        Content_Disposition=f"attachment; filename*=UTF-8''{quote(name, safe='')}")
        elif self.command == "GET" and action == "components":
            self._json(workbench_components.catalog(doc.scene))
        elif self.command == "GET" and action == "component-parts":
            ident = parse_qs(query).get("id", [None])[0]
            self._json(workbench_components.parts(doc.scene, ident))
        elif self.command == "GET" and action == "model-info":
            self._json(workbench_model_info.snapshot(doc.scene))
        elif action in ("blender-config", "blender-render", "blender-output"):
            if (self.headers.get("X-Formo-Client") != "desktop"
                    or self.headers.get("Origin") is not None
                    or self.headers.get("Sec-Fetch-Mode") is not None):
                raise KeyError("Blender rendering is available on the desktop.")
            store = workbench_preferences()
            renders = self.server.blender_renders
            render = renders.get(session, doc)
            if action == "blender-config":
                if self.command == "GET":
                    self._json(workbench_blender.config(doc, store))
                elif self.command == "POST":
                    args = json.loads(self._body("application/json", MAX_COMMAND))
                    self._json(workbench_blender.configure_path(doc, args, store))
                else:
                    raise KeyError("Endpoint not found.")
            elif action == "blender-render":
                if self.command == "GET":
                    self._json(render.status() if render is not None else {"state": "idle"})
                elif self.command == "POST":
                    args = json.loads(self._body("application/json", MAX_COMMAND))
                    if isinstance(args, dict) and args.get("cancel") is True:
                        if render is not None:
                            render.cancel()
                        self._json(render.status() if render is not None else {"state": "idle"})
                    else:
                        self._json(renders.start(session, doc, args, store, camera_home))
                else:
                    raise KeyError("Endpoint not found.")
            elif self.command == "GET" and render is not None:
                output = parse_qs(query).get("kind", ["png"])[0]
                if output not in ("png", "blend", "preview"):
                    raise ValueError("Choose a Blender image or project artifact.")
                mime, payload = render.output(output)
                self._bytes(HTTPStatus.OK, mime, payload)
            else:
                raise KeyError("The Blender render is unavailable.")
        elif action in ("solid-text", "solid-text-preview"):
            desktop = (self.headers.get("X-Formo-Client") == "desktop"
                       and self.headers.get("Origin") is None
                       and self.headers.get("Sec-Fetch-Mode") is None)
            if self.command == "GET" and action == "solid-text":
                ident = parse_qs(query).get("id", [None])[0]
                self._json(workbench_solid_text.options(doc, ident, desktop))
            elif self.command == "POST" and action == "solid-text-preview":
                self._json(workbench_solid_text.preview(
                    doc, json.loads(self._body("application/json", MAX_COMMAND)), desktop))
            else:
                raise KeyError("Endpoint not found.")
        elif self.command == "GET" and action == "paste-preview":
            self._json(workbench_components.paste_preview(doc.scene, doc.clipboard))
        elif self.command == "GET" and action in ("component-thumbnail", "component-preview"):
            options = parse_qs(query)
            source = options.get("source", [None])[0]
            ident = options.get("id", [None])[0]
            if action == "component-thumbnail":
                self._bytes(HTTPStatus.OK, "image/png",
                            workbench_components.thumbnail(doc.scene, source, ident))
            else:
                self._send_preview(self._json, doc.component_preview(session, source, ident))
        elif self.command == "POST" and action == "animation-plan":
            self._json(doc.animation_plan(json.loads(self._body("application/json", MAX_COMMAND))))
        elif self.command == "POST" and action == "unit-values":
            self._json(doc.parse_values(json.loads(self._body("application/json", MAX_COMMAND))))
        elif self.command == "POST" and action == "entity-properties":
            self._json(workbench_entities.snapshot(doc, json.loads(self._body("application/json", MAX_COMMAND))))
        elif self.command == "POST" and action in ("site-convert", "site-search", "site-preview"):
            args = json.loads(self._body("application/json", MAX_COMMAND))
            site_handler = {"site-convert": lambda: workbench_site.convert(doc.scene, args),
                            "site-search": lambda: workbench_site.search(args),
                            "site-preview": lambda: workbench_site.preview(doc.scene, args)}
            self._json(site_handler[action]())
        elif self.command == "GET" and action == "site-overlays":
            self._json(workbench_site.overlays(doc.scene))
        elif self.command == "GET" and action == "solid-inspector":
            options = parse_qs(query)
            self._json(workbench_solid_inspector.snapshot(doc, options.get("row", [None])[0],
                                                        int(options.get("index", [0])[0]),
                                                        options.get("preferred", [None])[0]))
        elif self.command == "POST" and action == "follow-me-preview":
            from scripts.workbench_followme import preview
            self._json(preview(doc, json.loads(self._body("application/json", MAX_COMMAND))))
        elif self.command == "POST" and action == "bevel-preview":
            self._json(doc.bevel_preview(json.loads(self._body("application/json", MAX_COMMAND))))
        elif self.command == "POST" and action == "solid-check":
            self._json(workbench_solids.check(
                doc, json.loads(self._body("application/json", MAX_COMMAND))))
        elif self.command == "POST" and action == "texture-position":
            self._json(workbench_texture_position.read(
                doc, json.loads(self._body("application/json", MAX_COMMAND))))
        elif self.command == "POST" and action == "join-preview":
            self._json(workbench_mesh.preview(
                doc, json.loads(self._body("application/json", MAX_COMMAND))))
        elif self.command == "POST" and action == "unit-preview":
            self._json(unit_preview(json.loads(self._body("application/json", MAX_COMMAND))))
        elif self.command == "GET" and action == "unit-defaults":
            self._json({"settings": units.new_document_units(workbench_preferences()),
                        "catalog": unit_catalog()})
        elif self.command == "POST" and action == "unit-defaults":
            settings = checked_units(json.loads(self._body("application/json", MAX_COMMAND)))
            store = workbench_preferences()
            units.remember_new_document_units(settings, store)
            if store.status() != QSettings.Status.NoError:
                raise ValueError("Could not save the default units.")
            self._json({"saved": True})
        elif self.command == "GET" and action in ("download", "recovery"):
            params = parse_qs(query)
            if action == "download" and "base" in params and params["base"] != [doc.revision]:
                self._json({"error": "The document changed before it could be saved."},
                           HTTPStatus.CONFLICT)
                return
            raw_pose = params.get("camera", [None])[0]
            pose = camera_home(json.loads(raw_pose)) if raw_pose is not None else None
            raw_home = params.get("views", [None])[0]
            home = checked_views_home(json.loads(raw_home)) if raw_home is not None else KEEP_VIEWS
            payload = doc.recovery_download(pose, home) if action == "recovery" else doc.download(pose, home)
            self._bytes(HTTPStatus.OK, "application/octet-stream", payload,
                        Content_Disposition=f"attachment; filename*=UTF-8''{quote(doc.name, safe='')}")
        elif self.command == "POST" and action == "export-glb":
            args = json.loads(self._body("application/json", MAX_COMMAND))
            name = Path(doc.name).with_suffix(".glb").name
            self._bytes(HTTPStatus.OK, "application/octet-stream", doc.export_glb(args),
                        Content_Disposition=f"attachment; filename*=UTF-8''{quote(name, safe='')}")
        elif action in ("export-model", "exchange-preferences"):
            if (self.headers.get("X-Formo-Client") != "desktop"
                    or self.headers.get("Origin") is not None
                    or self.headers.get("Sec-Fetch-Mode") is not None):
                raise KeyError("This export format is available on the desktop.")
            store = workbench_preferences()
            if self.command == "GET" and action == "exchange-preferences":
                self._json({"stl_unit": workbench_exchange.stl_unit(store)})
            elif self.command == "POST" and action == "export-model":
                options = json.loads(self._body("application/json", MAX_COMMAND))
                mime, body = workbench_exchange.export(doc, options, store)
                self._bytes(HTTPStatus.OK, mime, body)
            else:
                raise KeyError("Endpoint not found.")
        elif self.command == "GET" and action in ("sheet-preview", "sheet-export"):
            options = {key: values[0] for key, values in parse_qs(query).items()}
            extension = "png" if action == "sheet-preview" else options.get("format")
            name, data = doc.sheets.export(doc, options, extension)
            self._bytes(HTTPStatus.OK, workbench_sheets.MIME[extension], data,
                        Content_Disposition=f"attachment; filename*=UTF-8''{quote(name + '.' + extension, safe='')}")
        elif self.command == "GET" and action == "sheet-export-set":
            options = {key: values[0] for key, values in parse_qs(query).items()}
            self._bytes(HTTPStatus.OK, "application/pdf", doc.sheets.export_set(doc, options))
        elif action == "sheet-system-print" and self.command in ("GET", "POST"):
            if (web_session or not workbench_sheets.print_available()
                    or self.headers.get("X-Formo-Client") != "desktop"
                    or self.headers.get("Origin") is not None or self.headers.get("Sec-Fetch-Mode") is not None):
                raise KeyError("Endpoint not found.")
            if self.command == "POST":
                args = json.loads(self._body("application/json", MAX_COMMAND))
                self._json(self.server.sheet_prints.start(session, doc, args))
            else:
                self._json(self.server.sheet_prints.status(session))
        elif self.command == "POST" and action == "export-vector":
            args = json.loads(self._body("application/json", MAX_COMMAND))
            data = workbench_vector.export(doc, args, camera_home)
            mime = "image/svg+xml" if args["format"] == "svg" else "application/dxf"
            self._bytes(HTTPStatus.OK, mime, data)
        elif self.command == "POST" and action == "model":
            result = workbench_model_api.execute(
                doc, self._body("application/json", MAX_COMMAND), allow_edit=True)
            self._json(result)
        elif self.command == "GET" and action == "model-schema":
            self._json(_native.require().model_schema())
        elif self.command == "POST" and action == "workbench-bridge":
            if (web_session or self.headers.get("X-Formo-Client") != "desktop"
                    or self.headers.get("Origin") is not None or self.headers.get("Sec-Fetch-Mode") is not None):
                raise KeyError("Endpoint not found.")
            args = json.loads(self._body("application/json", MAX_COMMAND))
            if not isinstance(args, dict):
                raise ValueError("Expected native bridge settings.")
            state = self.server.bridges.control(session, doc, args)
            if state["active"]:
                state["command"] = workbench_mcp.client_command()
            self._json(state)
        elif self.command == "POST" and action in ("python-console", "assistant"):
            from secrets import compare_digest
            if (web_session or len(self.server.desktop_token) < 32
                    or self.headers.get("X-Formo-Client") != "desktop"
                    or self.headers.get("Origin") is not None or self.headers.get("Sec-Fetch-Mode") is not None):
                raise KeyError("This tool requires a private native workbench service.")
            args = json.loads(self._body("application/json", MAX_COMMAND))
            token = args.get("token") if isinstance(args, dict) else None
            if not isinstance(token, str) or not compare_digest(self.server.desktop_token.encode(), token.encode()):
                raise KeyError("Endpoint not found.")
            if action == "assistant":
                self._json(self.server.assistant.call(session, doc, args, workbench_preferences()))
            else:
                from scripts import workbench_console
                self._json(workbench_console.run(doc, args.get("source"), ids=args.get("ids")))
        elif self.command == "GET" and action == "sheet-capabilities":
            self._json({"raster": workbench_sheets.raster_available(),
                        "print": workbench_sheets.print_available() and not web_session})
        elif self.command == "POST" and action == "photo-import":
            name = parse_qs(query).get("name", ["Photo.jpg"])[0]
            data = self._body("application/octet-stream", workbench_photo.MAX_UPLOAD)
            self._json(doc.photos.select(name, data, doc.scene))
        elif self.command in ("GET", "POST") and action == "photo-match":
            if self.command == "POST":
                self._json(doc.photos.solve(doc, json.loads(self._body("application/json", MAX_COMMAND))))
            else:
                params = parse_qs(query)
                self._json(doc.photos.load(doc, params.get("asset", [None])[0],
                                           params.get("view", [None])[0]))
        elif self.command == "GET" and action == "photo-image":
            params = parse_qs(query)
            self._bytes(HTTPStatus.OK, "image/png",
                        doc.photos.image(doc, params.get("asset", [None])[0],
                                         params.get("view", [None])[0]))
        elif self.command == "POST" and action == "open":
            doc, snapshot = self._open_upload(query, session, clipboard=doc.clipboard)
            sessions[session].close()
            sessions[session] = doc
            self._send_snapshot(doc, snapshot)
        elif self.command == "POST" and action == "command":
            args = json.loads(self._body("application/json", MAX_COMMAND))
            if not isinstance(args, dict):
                raise ValueError("Expected an object containing a modeling command.")
            options = parse_qs(query, keep_blank_values=True)
            base = options.get("base")
            if base is not None and base != [doc.revision]:
                self._json({"error": "The document changed. The command was not applied.",
                            "current": self._versioned(doc, self._document_snapshot(doc, session))}, HTTPStatus.CONFLICT)
                return
            op = args.get("op")
            if isinstance(op, str) and op in workbench_delivery.COMMANDS and (
                    web_session or self.headers.get("X-Formo-Client") != "desktop"
                    or self.headers.get("Origin") is not None
                    or self.headers.get("Sec-Fetch-Mode") is not None):
                raise KeyError("Project delivery is available on the desktop.")
            history_command = None
            curve_history = False
            history_state_before = doc.history.state
            hidden_objects_changed = False
            version = self._sync_version(options)
            groups = (doc.translation_groups(args)
                      if base is not None and version == "3" and op == "move" else None)
            shape_before = doc.translation_shape(groups) if groups else None
            if op in ("undo", "redo"):
                stack = doc.history.undo_stack if op == "undo" else doc.history.redo_stack
                if stack:
                    curve_history = isinstance(stack[-1], workbench_entities.ResegmentCurveCommand)
                    if base is not None:
                        history_command = stack[-1]
            if op == "new":
                clipboard = doc.clipboard
                doc.close()
                doc = Document()
                doc.clipboard = clipboard
            elif op == "demo":
                clipboard = doc.clipboard
                doc.close()
                doc = Document(DEMO, DEMO.name)
                doc.clipboard = clipboard
            else:
                before = doc.scene.version
                try:
                    hidden_objects_changed = doc.command(args)
                except Exception:
                    if doc.scene.version != before:
                        # A rolled-back command can replace entity identities.
                        doc.api_generation += 1
                        if base is not None:
                            self._json({"error": "The command failed. The document was refreshed.",
                                        "current": self._versioned(doc, self._document_snapshot(doc, session))},
                                       HTTPStatus.CONFLICT)
                            return
                    raise
            doc.api_generation += 1
            metadata_only = base is not None and op in (
                "copy", "selection_expand", "layer_active", "layer_add", "scene_add", "scene_update",
                "scene_move", "scene_delete", "scene_rename", "scene_folder_add",
                "scene_folder_rename", "scene_folder_delete", "scene_tree_move", "animation_settings",
                "blender_lighting")
            if (base is not None and op in ("move", "rotate", "scale", "scale_exact")
                    and doc.history.state != history_state_before and doc.history.undo_stack):
                history_command = doc.history.undo_stack[-1]
            if (groups and isinstance(history_command, CompoundCommand)
                    and not getattr(history_command, "_followers", None)
                    and all(isinstance(step, MoveGroupCommand) for step in history_command.commands)
                    and shape_before == doc.translation_shape(groups)):
                steps = history_command.commands
                ack = {"session": session, "base_revision": base[0],
                       "history_state": doc.history.state,
                       "can_undo": bool(doc.history.undo_stack), "can_redo": bool(doc.history.redo_stack),
                       "translation": {"ids": [step.group.uid for step in steps],
                                       "delta": steps[0].delta.toTuple()}}
                self._json(self._versioned(doc, ack), X_Formo_Translation="1")
                return
            placements = (doc.transformed_groups(history_command, placements_only=True)
                          if doc.instance_placements and version in ("2", "3") else None)
            snapshot = self._document_snapshot(
                doc, session, metadata_only=metadata_only,
                changed_groups=placements or doc.transformed_groups(history_command),
                placement_only=bool(placements))
            if hidden_objects_changed:
                snapshot["hidden_objects_changed"] = True
            if curve_history:
                snapshot["curve_history"] = True
            if "mesh" in snapshot and "group_splices" not in snapshot and not placements:
                doc._saved_view_pending = False
            sessions[session] = doc
            self._send_snapshot(doc, snapshot)
        else:
            raise KeyError("Endpoint not found.")

    def _dispatch(self):
        profile_context = None
        try:
            origin = self.headers.get("Origin")
            allowed_origin = self.server.public_origin or self.server.origin
            host = urlsplit(allowed_origin).netloc
            if self.headers.get("Host", "").lower() != host.lower() or origin not in (None, allowed_origin):
                self._json({"error": "This workbench accepts only same-origin requests."},
                           HTTPStatus.FORBIDDEN)
                return
            if self.server.public_origin and self.headers.get("X-Formo-Client") == "desktop":
                raise KeyError("Desktop commands are unavailable on the public workbench.")
            if self.server.public_origin:
                profile_context = _PUBLIC_SETTINGS.set(self._public_preferences())
            url = urlsplit(self.path)
            path = unquote(url.path)
            parts = path.strip("/").split("/")
            if parts[0] == "api":
                self._api(parts, url.query)
            elif self.command == "GET" and self.server.web_dir:
                target = (self.server.web_dir / (path.lstrip("/") or "index.html")).resolve()
                if not target.is_relative_to(self.server.web_dir) or not target.is_file():
                    raise KeyError("File not found.")
                mime = "application/wasm" if target.suffix == ".wasm" else (
                    mimetypes.guess_type(target.name)[0] or "application/octet-stream")
                self._bytes(HTTPStatus.OK, mime, target.read_bytes())
            else:
                raise KeyError("Endpoint not found.")
        except KeyError as exc:
            self._json({"error": exc.args[0]}, HTTPStatus.NOT_FOUND)
        except ValueError as exc:
            self._json({"error": str(exc)}, HTTPStatus.BAD_REQUEST)
        except (BrokenPipeError, ConnectionAbortedError, ConnectionResetError, TimeoutError):
            return
        except Exception as exc:
            self.log_error("%s: %s", type(exc).__name__, exc)
            self._json({"error": "The workbench could not complete the request."},
                       HTTPStatus.INTERNAL_SERVER_ERROR)
        finally:
            if profile_context is not None:
                _PUBLIC_SETTINGS.reset(profile_context)

    def _public_preferences(self):
        browser = SimpleCookie()
        try:
            browser.load(self.headers.get("Cookie", ""))
        except CookieError:
            browser.clear()
        profile = browser[_PUBLIC_COOKIE].value if _PUBLIC_COOKIE in browser else ""
        self.public_cookie = None
        if len(profile) != 32 or any(ch not in "0123456789abcdef" for ch in profile):
            profile = uuid4().hex
            self.public_cookie = (f"{_PUBLIC_COOKIE}={profile}; Path=/; Secure; HttpOnly; "
                                  "SameSite=Strict; Max-Age=31536000")
        self.public_profile = profile
        return QSettings(str(self.server.public_profiles / f"{profile}.ini"), QSettings.Format.IniFormat)

    do_GET = do_POST = do_DELETE = _dispatch


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8765)
    parser.add_argument("--web-dir", type=Path, help="Directory containing the built browser app")
    parser.add_argument("--public-origin", help="Public HTTPS origin accepted from a reverse proxy")
    parser.add_argument("--ready-file", type=Path, help="Write the bound URL to this file")
    args = parser.parse_args()
    _native.require()
    web_dir = args.web_dir.resolve() if args.web_dir else None
    if web_dir is not None and not (web_dir / "index.html").is_file():
        parser.error("--web-dir must contain the built index.html")
    if args.public_origin:
        try:
            checked_public_origin(args.public_origin)
        except ValueError as error:
            parser.error(str(error))
        if web_dir is None:
            parser.error("--public-origin requires --web-dir")
    with WorkbenchServer(args.port, web_dir, args.public_origin) as server:
        if args.ready_file:
            pending = args.ready_file.with_name(args.ready_file.name + ".tmp")
            pending.write_text(server.origin + "\n", encoding="ascii")
            pending.replace(args.ready_file)
        print(server.origin, flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass


if __name__ == "__main__":
    main()
