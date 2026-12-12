# SPDX-License-Identifier: GPL-3.0-or-later
"""Section geometry and drafting annotations for the shared workbench."""
from __future__ import annotations

from copy import copy
from uuid import uuid4

import numpy as np

from core import units
from core._native import require
from core.dimension import Dimension
from core.history import (AddDimensionCommand, AddTextLabelCommand, Command,
                          CompoundCommand, DeleteDimensionsCommand,
                          DeleteSectionPlanesCommand, DeleteTextLabelsCommand,
                          EditDimensionTextCommand, EditTextLabelCommand,
                          MoveDimensionsCommand, MoveSectionPlanesCommand,
                          MoveTextLabelsCommand, PlaceSectionPlaneCommand,
                          RenameSectionPlaneCommand, ReverseSectionPlaneCommand,
                          SetActiveSectionCommand, SetSectionFillCommand,
                          SetSectionModeCommand, section_box_added, section_box_changed,
                          section_boxes_removed)
from core.hlr import _section_equation, corner_lines, section_rings
from core.modeling_style import modeling_color
from core.layers import DEFAULT_LAYER
from core.saved_views import section_state
from core.section import (FILL_PATTERNS, SectionBox, SectionPlane, cut_planes, effective_fill,
                          fill_triangles, hatch_segments, layer_fills, next_symbol)
from core.textlabel import TextLabel
from scripts.workbench_drafting import number

COMMANDS = {
    "section_place", "section_enable", "section_reverse", "section_rename",
    "section_delete", "section_move", "section_fill", "section_frame",
    "section_box_add", "section_box_edit", "section_box_delete",
    "dimension_add", "dimension_edit", "dimension_delete", "dimension_move",
    "label_add", "label_edit", "label_delete", "label_move", "annotation_style",
}


def apply_section_state(scene, state, *, detached=False):
    """Recall the section part of a saved view without changing other settings."""
    if state is None:
        return
    if detached:
        scene.section_planes = [copy(plane) for plane in scene.section_planes]
        scene.section_boxes = [copy(box) for box in scene.section_boxes]
    scene.set_active_section(next((plane for plane in scene.section_planes
                                   if plane.uid == state.get("active")), None))
    scene.set_active_section_box(next((box for box in scene.section_boxes
                                       if box.uid == state.get("box")), None))
    scene.show_section_planes = bool(state.get("planes_shown", True))
    scene.show_section_cuts = bool(state.get("cuts_shown", True))


def matches_section(scene, state):
    if state is None:
        return True
    actual = section_state(scene)
    return all(actual.get(key, default) == state.get(key, default)
               for key, default in (("active", None), ("box", None),
                                    ("planes_shown", True), ("cuts_shown", True)))


def uses_layer_fills(scene):
    return any(effective_fill(plane, scene.display_style)[0] == "layers"
               for plane in cut_planes(scene))


def baseline_spacing(style):
    try:
        return number(style.get("base_step_mm", 8.0), 1, 60, "Baseline spacing")
    except ValueError:
        return 8.0


def snapshot(doc, unit_settings):
    scene = doc.scene
    style = scene.dimension_style
    unit = style.get("units", unit_settings["length"])
    precision = style.get("decimals", unit_settings["precision"])
    show_unit = bool(style.get("show_unit", True))
    ends = style.get("ends", "arrow")
    if ends not in ("tick", "arrow", "none"):
        ends = "arrow"
    size = style.get("font_size", 9)
    color = style.get("color", [45, 55, 75])
    try:
        size = int(number(size, 6, 28, "Dimension text size"))
    except ValueError:
        size = 9
    if not _rgb_color(color):
        color = [45, 55, 75]
    dimensions = []
    labels = []
    for dim in scene.dimensions:
        ident = _id(doc, dim, "dimension")
        measured = units.localized(units.format_length(dim.value(), unit, precision, show_unit), unit_settings)
        dimensions.append({"id": ident, "anchors": [dim.a.toTuple(), dim.b.toTuple()],
                           "line": [point.toTuple() for point in dim.line_points()],
                           "label": dim.display_text(measured), "measured": measured,
                           "text": dim.text or "", "visible": scene.entity_visible(dim),
                           "editable": scene.entity_selectable(dim)})
    for label in scene.text_labels:
        ident = _id(doc, label, "label")
        labels.append({"id": ident, "anchor": label.anchor.toTuple(),
                       "position": label.position().toTuple(), "text": label.text,
                       "visible": scene.entity_visible(label),
                       "editable": scene.entity_selectable(label)})
    active = scene.active_section()
    sections = [{**plane.to_dict(), "name": plane.name, "symbol": plane.symbol,
                 "active": scene.show_section_cuts and plane is active,
                 "frame": scene.show_section_planes and not plane.hidden and scene.entity_visible(plane),
                 "fill_pattern": effective_fill(plane, scene.display_style)[0],
                 "editable": scene.entity_selectable(plane)}
                for plane in scene.section_planes]
    boxes = [{**box.to_dict(), "active": scene.show_section_cuts and box.active,
              "frame": scene.show_section_planes and not box.hidden,
              "fill_pattern": effective_fill(box, scene.display_style)[0]}
             for box in scene.section_boxes]
    return {"sections": sections, "boxes": boxes, "dimensions": dimensions, "labels": labels,
            "style": {"ends": ends, "length": unit, "precision": precision,
                      "show_unit": show_unit, "units": units.UNIT_CHOICES,
                      "font_size": size, "color": color, "base_step_mm": baseline_spacing(style)}}


def _id(doc, entity, kind):
    ident = doc.annotation_ids.get(entity)
    if ident is None:
        ident = doc.annotation_ids[entity] = f"{kind}-{uuid4().hex}"
    return ident


def _by_id(doc, entities, ident):
    for entity in entities:
        if doc.annotation_ids.get(entity) == ident and ident is not None:
            if doc.scene.entity_selectable(entity):
                return entity
            break
    raise ValueError("Choose an editable annotation.")


class AnnotationStyleCommand(Command):
    keeps_paint = True
    keeps_groups = True

    def __init__(self, settings, style):
        self.settings = settings
        self.style = style

    def do(self, scene):
        self.before = scene.units.copy(), scene.dimension_style.copy()
        if self.settings is not None:
            units.apply_units(scene, self.settings)
        scene.dimension_style.update(self.style)
        scene.version += 1

    def undo(self, scene):
        units_before, style_before = self.before
        scene.units, scene.dimension_style = units_before.copy(), style_before.copy()
        scene.version += 1


class ShowSectionCommand(Command):
    def __init__(self, show_cuts=False, show_frames=False):
        self.show_cuts = show_cuts
        self.show_frames = show_frames

    def do(self, scene):
        self.before = scene.show_section_cuts, scene.show_section_planes
        if self.show_cuts:
            scene.show_section_cuts = True
        if self.show_frames:
            scene.show_section_planes = True
        scene.bump_sections()

    def undo(self, scene):
        scene.show_section_cuts, scene.show_section_planes = self.before
        scene.bump_sections()


def _boolean(value):
    if type(value) is not bool:
        raise ValueError("Choose whether the setting is enabled.")
    return value


def _text(value, blank=False):
    if not isinstance(value, str) or len(value) > 2048 or (not blank and not value.strip()):
        raise ValueError("Enter annotation text up to 2,048 characters.")
    return value.strip()


def _rgb_color(value):
    return (isinstance(value, (list, tuple)) and len(value) == 3
            and all(type(channel) is int and 0 <= channel <= 255 for channel in value))


def _style(scene, args):
    settings = units.model_units_of(scene)
    style = {}
    change_units = "length" in args or "precision" in args
    if "length" in args:
        if not isinstance(args["length"], str) or args["length"] not in units.UNIT_CHOICES:
            raise ValueError("Choose a supported length unit.")
        settings["length"] = args["length"]
    if "precision" in args:
        value = args["precision"]
        if type(value) is not int or not 0 <= value <= 6:
            raise ValueError("Choose a precision between 0 and 6 digits.")
        settings["precision"] = value
    if "ends" in args:
        if args["ends"] not in ("arrow", "tick", "none"):
            raise ValueError("Choose arrow, oblique tick or no dimension ends.")
        style["ends"] = args["ends"]
    if "show_unit" in args:
        style["show_unit"] = _boolean(args["show_unit"])
    if "font_size" in args:
        if type(args["font_size"]) is not int:
            raise ValueError("Choose a whole number for dimension text size.")
        style["font_size"] = int(number(args["font_size"], 6, 28, "Dimension text size"))
    if "color" in args:
        if not _rgb_color(args["color"]):
            raise ValueError("Choose a valid dimension color.")
        style["color"] = args["color"]
    if "base_step_mm" in args:
        style["base_step_mm"] = number(args["base_step_mm"], 1, 60, "Baseline spacing")
    if not change_units and not style:
        raise ValueError("Choose a dimension style setting.")
    return AnnotationStyleCommand(settings if change_units else None, style)


def command(doc, args, point, direction, name):
    scene = doc.scene
    op = args["op"]
    if op.startswith("section_box_"):
        return _box_command(doc, op, args, name)
    if op.startswith("section_"):
        return _section_command(scene, op, args, point, direction, name)
    if op == "annotation_style":
        return _style(scene, args)
    if op == "dimension_add":
        a, b = point(args.get("a"), "First endpoint"), point(args.get("b"), "Second endpoint")
        if (b - a).length() < 1e-6:
            raise ValueError("A dimension needs two different endpoints.")
        offset, axis = Dimension.placement_for_cursor(a, b, point(args.get("at"), "Dimension line"))
        dimension = AddDimensionCommand(Dimension(a, b, offset, axis=axis))
        if not scene.dimensions:
            settings = units.model_units_of(scene)
            return CompoundCommand((AnnotationStyleCommand(settings, {}), dimension))
        return dimension
    if op == "label_add":
        anchor = point(args.get("anchor"), "Text anchor")
        at = point(args.get("at"), "Text position")
        return AddTextLabelCommand(TextLabel(anchor, at - anchor, _text(args.get("text"))))
    ident = args.get("id")
    if op.startswith("dimension_"):
        dim = _by_id(doc, scene.dimensions, ident)
        if op == "dimension_edit":
            return EditDimensionTextCommand(dim, _text(args.get("text"), blank=True))
        if op == "dimension_move":
            return MoveDimensionsCommand({dim: "line" if dim.anchored else "rigid"},
                                         point(args.get("delta"), "Dimension movement"))
        return DeleteDimensionsCommand([dim])
    label = _by_id(doc, scene.text_labels, ident)
    if op == "label_edit":
        return EditTextLabelCommand(label, _text(args.get("text")))
    if op == "label_move":
        return MoveTextLabelsCommand([label], point(args.get("delta"), "Text movement"))
    return DeleteTextLabelsCommand([label])


def _box_command(doc, op, args, name):
    scene = doc.scene
    if op == "section_box_add":
        if args.get("ids"):
            targets, _ = doc._targets(args)
            saved = scene.selection
            try:
                scene.selection = set(targets)
                lo, hi = scene.selection_bounds()
            finally:
                scene.selection = saved
        else:
            lo, hi = scene.bounds()
        if lo is None:
            raise ValueError("Add model geometry before creating a section box.")
        from tools.section_box import next_box_name
        box = SectionBox.around(lo, hi)
        box.name = next_box_name(scene.section_boxes)
        changes = [section_box_added(scene, box)]
        if not (scene.show_section_cuts and scene.show_section_planes):
            changes.insert(0, ShowSectionCommand(show_cuts=True, show_frames=True))
        return CompoundCommand(changes) if len(changes) > 1 else changes[0]
    uid = args.get("id")
    box = next((box for box in scene.section_boxes if box.uid == uid), None)
    if type(uid) is not int or box is None:
        raise ValueError("Choose an existing section box.")
    if op == "section_box_delete":
        return section_boxes_removed(scene, [box])
    state = box.copy()
    if "face" in args:
        face = args["face"]
        if type(face) is not int or not 0 <= face < 6:
            raise ValueError("Choose a section box face.")
        value = args.get("value")
        if isinstance(value, str):
            value = doc.parse_values({"kind": "length", "values": [value]})["values"][0]
        value = number(value, -1e8, 1e8, "Section box face position")
        state = state.with_face(face, value)
    if "active" in args:
        state.active = _boolean(args["active"])
    if "frame" in args:
        state.hidden = not _boolean(args["frame"])
    if "name" in args:
        state.name = name(args["name"])
    if "pattern" in args:
        pattern = args["pattern"]
        if pattern not in FILL_PATTERNS:
            raise ValueError("Choose a section fill pattern.")
        state.fill = {**(state.fill or {}), "pattern": pattern}
    changes = []
    if not state.same_as(box):
        changes.append(section_box_changed(scene, box, state))
    show_cuts = args.get("active") is True and not scene.show_section_cuts
    show_frames = args.get("frame") is True and not scene.show_section_planes
    if show_cuts or show_frames:
        changes.insert(0, ShowSectionCommand(show_cuts=show_cuts, show_frames=show_frames))
    if not changes:
        raise ValueError("The section box is unchanged.")
    return CompoundCommand(changes) if len(changes) > 1 else changes[0]


def _section_command(scene, op, args, point, direction, name):
    if op == "section_place":
        target = point(args.get("point"), "Section origin")
        normal = direction(args.get("normal"), "Section normal")
        symbol = next_symbol(scene.section_planes)
        plane = SectionPlane(target, normal, name=f"Section {symbol}", symbol=symbol)
        plane.fill = {"pattern": "hatch"}
        place = PlaceSectionPlaneCommand(plane)
        if scene.show_section_cuts and scene.show_section_planes:
            return place
        return CompoundCommand([ShowSectionCommand(show_cuts=True, show_frames=True), place])
    ident = args.get("id")
    plane = next((plane for plane in scene.section_planes if plane.uid == ident), None)
    if type(ident) is not int or plane is None or not scene.entity_selectable(plane):
        raise ValueError("Choose an editable section plane.")
    if op == "section_enable":
        enabled = _boolean(args.get("enabled"))
        activate = SetActiveSectionCommand(plane if enabled else None)
        if enabled and not scene.show_section_cuts:
            return CompoundCommand([ShowSectionCommand(show_cuts=True), activate])
        if not enabled and not plane.active:
            raise ValueError("This section is not active.")
        return activate
    if op == "section_reverse":
        return ReverseSectionPlaneCommand(plane)
    if op == "section_frame":
        shown = _boolean(args.get("shown"))
        mode = SetSectionModeCommand(plane, plane.active, shown)
        if shown and not scene.show_section_planes:
            return CompoundCommand([ShowSectionCommand(show_frames=True), mode])
        return mode
    if op == "section_rename":
        return RenameSectionPlaneCommand(plane, name(args.get("name")), name(args.get("symbol")))
    if op == "section_fill":
        pattern = args.get("pattern")
        if pattern not in FILL_PATTERNS:
            raise ValueError("Choose a section fill pattern.")
        return SetSectionFillCommand(plane, {**(plane.fill or {}), "pattern": pattern})
    if op == "section_move":
        return MoveSectionPlanesCommand([plane], point(args.get("delta"), "Section movement"))
    return DeleteSectionPlanesCommand([plane])


def clip(scene, triangles, edges):
    """Cut pickable geometry and add section fills and their visible outlines."""
    planes = cut_planes(scene)
    if not planes or (not triangles and not edges):
        return triangles, edges
    native = require()
    source_points = np.asarray([tri["points"] for tri in triangles], dtype=np.float64).reshape(-1, 3, 3)
    source_tags = np.asarray([tri.pop("_section_layer", DEFAULT_LAYER) for tri in triangles],
                             dtype=object) if uses_layer_fills(scene) else None
    equations = [_section_equation(plane) for plane in planes]
    (points, indices), chords = native.clip_section_triangle_planes(source_points, equations)
    clipped_triangles = []
    for points_row, index in zip(points, indices):
        tri = triangles[index]
        if np.array_equal(points_row, source_points[index]):
            clipped_triangles.append(tri)
            continue
        ret = {**tri, "points": points_row.tolist()}
        if "uv" in tri:
            ret["uv"] = _remap_uv(source_points[index], tri["uv"], points_row)
        back = tri.get("back")
        if isinstance(back, dict) and "uv" in back:
            ret["back"] = {**back, "uv": _remap_uv(source_points[index], back["uv"], points_row)}
        clipped_triangles.append(ret)
    original_edges = np.asarray([edge["points"] for edge in edges], dtype=np.float64).reshape(-1, 2, 3)
    clipped_edges, edge_indices = native.clip_section_edge_planes(original_edges, equations)
    original_ends = np.all(clipped_edges == original_edges[edge_indices], axis=2).tolist()
    visible_edges = [{**edges[i], "points": segment, **({"caps": ends} if not all(ends) else {})}
                     for segment, i, ends in zip(clipped_edges.tolist(), edge_indices, original_ends)]
    cut_ink = [round(channel * 255) for channel in modeling_color(scene.display_style, "section_cut")]
    ring_chords = {}
    if len(planes) > 1:
        for plane, rings in section_rings(source_points, planes):
            ring_chords[id(plane)] = (np.concatenate([
                np.stack([ring, np.roll(ring, -1, axis=0)], axis=1) for ring, _ in rings]), None)
        if source_tags is not None:
            for plane, rings in section_rings(source_points, planes, source_tags):
                if effective_fill(plane, scene.display_style)[0] == "layers":
                    ring_chords[id(plane)] = (np.concatenate([
                        np.stack([ring, np.roll(ring, -1, axis=0)], axis=1) for ring, _ in rings]),
                        [tag for ring, tag in rings for _ in ring])
        visible_edges.extend(_line(segment, cut_ink, section_cut=True)
                             for segment in corner_lines(source_points, planes).tolist())
    for i, (plane, (segments, chord_rows)) in enumerate(zip(planes, chords)):
        others = [eq for j, eq in enumerate(equations) if j != i]
        if others:
            segments, _ = native.clip_section_edge_planes(segments, others)
        visible_edges.extend(_line(segment, cut_ink, section_cut=True) for segment in segments.tolist())
        if len(planes) == 1:
            cap_segments, tags = segments, source_tags[chord_rows] if source_tags is not None else None
        else:
            cap_segments, tags = ring_chords.get(id(plane), (None, None))
        if cap_segments is not None and len(cap_segments):
            _add_fill(scene, plane, cap_segments, tags, clipped_triangles, visible_edges)
    return clipped_triangles, visible_edges


def _remap_uv(source, uv, clipped):
    ab, ac = source[1:] - source[0]
    cross = np.cross(ab, ac)
    # Dropping the normal's dominant axis keeps the interpolation well conditioned.
    axes = [axis for axis in range(3) if axis != int(np.argmax(np.abs(cross)))]
    matrix = np.stack([ab[axes], ac[axes]], axis=1)
    try:
        relative = np.linalg.solve(matrix, (clipped[:, axes] - source[0, axes]).T).T
    except np.linalg.LinAlgError:
        return uv
    attrs = np.asarray(uv, dtype=np.float64)
    return (attrs[0] + relative @ (attrs[1:] - attrs[0])).tolist()


def _line(segment, ink, decorative=False, *, section_cut=False):
    return {"points": segment, "object": None, "ink": list(ink),
            "decorative": decorative, **({"section_cut": True} if section_cut else {})}


def _add_fill(scene, plane, segments, tags, triangles, edges):
    pattern, color, spacing = effective_fill(plane, scene.display_style)
    if pattern == "none":
        return
    if pattern == "layers" and tags is not None:
        fills = layer_fills(segments, tags, plane.normal, scene, color)
    else:
        base = color
        lines = None
        if pattern in ("hatch", "cross"):
            base = tuple(value + (1.0 - value) * 0.78 for value in color)
            lines = hatch_segments(segments, plane.normal, spacing, pattern == "cross")
        fills = [(fill_triangles(segments, plane.normal), base, lines, color)]
    for pieces, base, lines, ink in fills:
        rgba = [round(255 * value) for value in base] + [255]
        triangles.extend({"points": tri, "color": rgba, "object": None, "back": True}
                         for tri in pieces.tolist())
        if lines is not None:
            rgb = [round(255 * value) for value in ink]
            edges.extend(_line(segment, rgb, decorative=True) for segment in lines.tolist())
