# SPDX-License-Identifier: GPL-3.0-or-later
"""The modeling service's built-in component library and document definitions."""
from __future__ import annotations

import json
from copy import copy
from functools import cache

from PySide6.QtCore import QBuffer, QIODevice
from PySide6.QtGui import QMatrix4x4, QVector3D

from core.component_categories import DEFAULT_PATHS
from core.history import InsertGroupCommand
from core.insert import component_from_scene, ensure_layers, is_scale_figure, merge_materials
from core.kept_components import make_template
from core.paths import app_root
from core.purge import iter_groups
from core.scene import Scene
from formats import igz
from tools.place_group import PlaceGroupTool
from views.component_thumbs import thumbnail_image

_ROOT = app_root()
_BUILTINS = _ROOT / "resources" / "components"
_CATEGORY_ZH = {"Furniture": "家具", "Outdoor": "户外", "Uncategorized": "未分类"}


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
    return {"builtin": list(_catalog().values()), "document": [
        {"id": group.uid, "name": group.name, "category": "", "thumbnail": True}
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
