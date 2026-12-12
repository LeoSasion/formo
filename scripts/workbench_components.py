# SPDX-License-Identifier: GPL-3.0-or-later
"""The modeling service's built-in component library and document definitions."""
from __future__ import annotations

import json
from copy import copy
from functools import cache

from PySide6.QtCore import QBuffer, QIODevice
from PySide6.QtGui import QMatrix4x4, QVector3D

from core.component_categories import DEFAULT_PATHS
from core.group import visible_placements
from core.history import (CompoundCommand, HideCommand, InsertGroupCommand,
                          KeepComponentCommand, MakeUniqueCommand,
                          ReplaceComponentCommand, SplitIntoPiecesCommand)
from core.insert import component_from_scene, ensure_layers, is_scale_figure, merge_materials
from core.kept_components import make_template, orphaned_by
from core.parts import cut_list, cut_list_text, part_rows
from core.paths import app_root
from core.purge import iter_groups
from core.scene import Scene
from core.units import fmt_len_fine
from formats import igz
from tools.place_group import PlaceGroupTool
from views.component_thumbs import thumbnail_image

_ROOT = app_root()
_BUILTINS = _ROOT / "resources" / "components"
_CATEGORY_ZH = {"Furniture": "家具", "Outdoor": "户外", "Uncategorized": "未分类"}
EDIT_COMMANDS = {"component_unique", "component_replace", "component_split", "component_parts_visible"}


@cache
def _catalog():
    zh = json.loads((_ROOT / "i18n" / "zh-CN.json").read_text(encoding="utf-8"))
    manifest = json.loads((_BUILTINS / "components.json").read_text(encoding="utf-8"))
    rows = {}
    for item in manifest:
        key, name = item["key"], item["name"]
        if not (_BUILTINS / f"{key}.igz").is_file():
            continue
        path = DEFAULT_PATHS.get(f"component:{key}") or ("Uncategorized",)
        category = path[0]
        rows[key] = {"id": key, "name": name, "name_zh": zh.get(name, name),
                     "category": category,
                     "category_zh": zh.get(category, _CATEGORY_ZH.get(category, category)),
                     "thumbnail": _thumbnail_path(key).is_file()}
    return rows


def _thumbnail_path(key):
    return _BUILTINS / "thumbs" / f"{key}.png"


def _document_definitions(scene):
    """Distinct prototypes, including definitions retained with no instance."""
    editing = {level["group"] for level in scene._edit_stack if level["share"] is not None}
    groups = iter_groups([*scene.kept_components, *scene.groups])
    definitions = {}
    seen = set()
    for group in groups:
        if (group in editing or group.mesh in seen or not group.is_component()
                or group.billboard or is_scale_figure(group)):
            continue
        seen.add(group.mesh)
        definitions[group.uid] = group
    return definitions


def catalog(scene):
    document = sorted(_document_definitions(scene).values(), key=lambda g: g.name.casefold())
    instances = {}
    for group in iter_groups(scene.groups):
        if group.is_component():
            instances.setdefault(group.mesh, []).append(group.uid)
    return {"builtin": list(_catalog().values()), "document": [
        {"id": group.uid, "name": group.name, "category": "", "thumbnail": True,
         "instances": instances.get(group.mesh, [])}
        for group in document]}


def _definition(scene, source, ident):
    if not isinstance(ident, str) or source not in ("builtin", "document"):
        raise ValueError("Choose a component from this file or the built-in library.")
    definitions = _document_definitions(scene)
    if source == "document":
        if ident not in definitions:
            raise ValueError("This component definition is no longer in the document.")
        return definitions[ident], None
    if ident not in _catalog():
        raise ValueError("This built-in component is unavailable.")
    marker = f"builtin:{ident}"
    existing = next((group for group in definitions.values() if group.source == marker), None)
    if existing is not None:
        return existing, None
    if any(level["group"].source == marker for level in scene._edit_stack):
        raise ValueError("Finish editing this component before placing another copy.")
    bundled = Scene()
    igz.load_into(bundled, _BUILTINS / f"{ident}.igz", embedded_only=True)
    name = _catalog()[ident]["name"]
    group = component_from_scene(bundled, name)
    if group is None:
        raise ValueError("The built-in component contains no geometry.")
    group.name = name
    group.source = marker
    group.component = True
    if group.xform is None:
        group.xform = QMatrix4x4()
    return group, bundled.materials


def thumbnail(scene, source, ident):
    if source == "builtin" and isinstance(ident, str) and _catalog().get(ident, {}).get("thumbnail"):
        return _thumbnail_path(ident).read_bytes()
    group, _ = _definition(scene, source, ident)
    buffer = QBuffer()
    buffer.open(QIODevice.OpenModeFlag.WriteOnly)
    if not thumbnail_image(group, 192).save(buffer, "PNG"):
        raise ValueError("This component thumbnail could not be created.")
    return bytes(buffer.data())


def preview(scene, source, ident):
    group, source_materials = _definition(scene, source, ident)
    if source_materials is None:
        group = make_template(copy_placements(group))
    _position(group, QVector3D())
    return group


def paste_preview(scene, clip):
    """A session-local wireframe relative to the point held by PasteTool."""
    if not clip:
        raise ValueError("Copy geometry before pasting.")
    ref = clip["ref"]
    parts = [(part, matrix) for group in clip["groups"] if scene.entity_visible(group)
             for part, matrix in visible_placements(scene, group)]
    loops = [(ring, None) for outer, holes, *_ in clip["faces"] for ring in (outer, *holes)]
    loops.extend((image.corners(), matrix) for part, matrix in parts for image in part.images)
    count = (len(clip["edges"]) + sum(len(ring) for ring, _ in loops)
             + sum(len(part.mesh.edges) for part, _ in parts))
    # Keep the hover cost bounded on imported plants and other dense
    # components. Spread samples across the whole selection, not its prefix.
    limit = 6000
    step = max(1, (count + limit - 1) // limit)

    offset = 0

    def indices(items):
        nonlocal offset
        sampled = range(offset, len(items), step)
        offset = (offset - len(items)) % step
        return sampled

    edges = []

    def append(a, b, matrix):
        if matrix is not None:
            a, b = matrix.map(a), matrix.map(b)
        edges.append({"points": [(a - ref).toTuple(), (b - ref).toTuple()]})

    for ring, matrix in loops:
        for i in indices(ring):
            append(ring[i - 1], ring[i], matrix)
    for i in indices(clip["edges"]):
        a, b, *_ = clip["edges"][i]
        append(a, b, None)
    for part, matrix in parts:
        for i in indices(part.mesh.edges):
            edge = part.mesh.edges[i]
            if not edge.hidden:
                append(edge.a, edge.b, matrix)
    return {"reference": ref.toTuple(), "mesh": {"triangles": [], "edges": edges}}


def copy_placements(group, pairs=None):
    """Copy placement metadata and children while sharing mesh geometry."""
    staged = copy(group)
    if pairs is not None:
        pairs.append((group, staged))
    staged.children = [copy_placements(child, pairs) for child in group.children]
    return staged


def _position(group, point):
    transform = QMatrix4x4()
    transform.translate(point - PlaceGroupTool._base_center(group))
    group.xform = transform * group.xform


def place(scene, source, ident, point):
    group, source_materials = _definition(scene, source, ident)
    open_prototypes = {level["share"][1] for level in scene._edit_stack
                       if level["share"] is not None}
    if any(part.mesh in open_prototypes for part in iter_groups([group])):
        raise ValueError("A component cannot contain its own definition.")
    normalized = []
    if source_materials is None:
        pairs = []
        group = make_template(copy_placements(group, pairs))
        # The usual copy gives any classic child an identity placement so
        # its mesh can be shared. Apply those changes on the original only
        # when the history command commits the new instance.
        normalized = [(part, staged.xform, part.component)
                      for part, staged in pairs if part.xform is None and staged.xform is not None]
    group.locked = False
    _position(group, point)
    materials = scene.materials.copy()
    merge_materials(source_materials or {}, materials, group)
    staged = copy(scene)
    staged.layers = scene.layers.copy()
    ensure_layers(staged, group)
    return InsertComponentCommand(group,
                                  {name: mat for name, mat in materials.items()
                                   if name not in scene.materials},
                                  staged.layers[len(scene.layers):], normalized)


def _parts_group(scene, ident):
    target = scene.groups_by_uid().get(ident) if isinstance(ident, str) else None
    if target is None or target.billboard:
        raise ValueError("Choose a model group or component.")
    return target


def parts(scene, ident):
    group = _parts_group(scene, ident)
    rows = part_rows(group)
    lines = cut_list(rows)
    return {
        "id": group.uid, "name": group.name,
        "rows": [{**{k: v for k, v in row.items() if k != "part"}, "id": row["part"].uid}
                 for row in rows],
        "cut": lines,
        "text_en": cut_list_text(lines, fmt_len_fine, [
            "Qty", "Parts", "Material", "Length", "Width", "Thickness"], surface="surface"),
        "text_zh": cut_list_text(lines, fmt_len_fine, [
            "数量", "零件", "材质", "长度", "宽度", "厚度"], surface="表面"),
    }


def command(doc, op, args):
    scene = doc.scene
    if op == "component_parts_visible":
        group = _parts_group(scene, args.get("id"))
        visible = args.get("visible")
        if type(visible) is not bool or scene.entity_locked(group) or scene._layer_state(group)[1]:
            raise ValueError("Choose a visible state for editable parts.")
        part = args.get("part")
        targets = [child for child in group.children
                   if (part is None or part == child.uid) and child.hidden == visible]
        if any(scene.entity_locked(child) or scene._layer_state(child)[1] for child in targets):
            raise ValueError("Unlock the parts and their layers before changing visibility.")
        if targets:
            doc._execute(HideCommand(targets, not visible))
        return

    _, groups = doc._targets(args)
    if op == "component_split":
        from core.pieces import split_into_pieces
        if scene.edit_group is not None or len(groups) != 1 or groups[0].billboard:
            raise ValueError("Select one closed group or component to split.")
        pieces = split_into_pieces(groups[0])
        if not pieces:
            raise ValueError("There are no separate pieces to split.")
        doc._execute(SplitIntoPiecesCommand(groups[0], pieces))
        return

    groups = [group for group in groups if group.is_component() and not group.billboard]
    if not groups:
        raise ValueError("Select one or more component instances.")
    if op == "component_unique":
        steps = [MakeUniqueCommand(group, rename=True) for group in groups]
    else:
        replacement, _ = _definition(scene, "document", args.get("definition"))
        owned = {level["share"][1] for level in scene._edit_stack if level["share"] is not None}
        if any(part.mesh in owned for part in iter_groups([replacement])):
            raise ValueError("A component cannot contain its own definition.")
        replace = ReplaceComponentCommand(groups, replacement)
        if not replace.targets:
            raise ValueError("Choose a different component definition.")
        keep = args.get("keep", True)
        if type(keep) is not bool:
            raise ValueError("Choose whether to keep the previous definitions.")
        steps = ([KeepComponentCommand(group) for group in orphaned_by(scene, replace.targets)]
                 if keep else []) + [replace]
    doc._execute(steps[0] if len(steps) == 1 else CompoundCommand(steps))


class InsertComponentCommand(InsertGroupCommand):
    """An insert and any materials and layers its definition brings, together."""

    def __init__(self, group, materials, layers, normalized):
        super().__init__(group)
        self.materials = materials
        self.layers = layers
        self.normalized = normalized

    def do(self, scene):
        super().do(scene)
        for group, matrix, _component in self.normalized:
            group.xform, group.component = QMatrix4x4(matrix), False
        scene.materials.update(self.materials)
        scene.layers.extend(self.layers)

    def undo(self, scene):
        super().undo(scene)
        for group, _matrix, component in self.normalized:
            group.xform, group.component = None, component
        for name in self.materials:
            scene.materials.pop(name)
        for layer in self.layers:
            scene.layers.remove(layer)
