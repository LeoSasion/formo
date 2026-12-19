# SPDX-License-Identifier: GPL-3.0-or-later
"""Expose FORMO's materials and paint commands to the workbench."""
from dataclasses import replace
from functools import lru_cache
from hashlib import sha256
from pathlib import Path

from PySide6.QtCore import QByteArray, QBuffer, QIODevice, QSize, Qt
from PySide6.QtGui import QImageReader

from core._native import native
from core.history import (CompoundCommand, EditTexturedMaterialCommand,
                          RestampMaterialCommand, SetEdgeMaterialCommand,
                          SetFaceColorCommand, SetFaceMaterialTagCommand,
                          SetFaceOpacityCommand, SetFaceTextureCommand,
                          SetGroupMaterialCommand)
from core.materials import Material, free_name
from core.mesh import Edge, Face
from core.style import DEFAULT_FACE_COLOR
from core.texture import cache_image, is_image_bytes, texture_file_name, tinted_texture


MAX_TEXTURE_UPLOAD = 16 * 1024 * 1024
MAX_TEXTURE_EDGE = 4096
THUMBNAIL_EDGE = 128


def _opaque_id(scope, name):
    return sha256(f"{scope}\0{name}".encode()).hexdigest()[:32]


def _rgba(material):
    tint = (material.texture or {}).get("tint")
    color = tint or material.color or DEFAULT_FACE_COLOR
    opacity = material.opacity if material.opacity is not None else 1
    if type(color) is tuple and len(color) == 3:
        return native.swatch_bytes(color + (opacity,))
    return native.swatch_bytes((*color[:3], opacity))


@lru_cache(maxsize=1)
def _library():
    from views.outliner import library_catalog
    entries = {}
    for category, swatches in library_catalog():
        for _label, paint, _swatch in swatches:
            texture = paint.get("texture")
            if texture and not Path(texture["path"]).is_file():
                continue
            name = paint["mat"].replace("_", " ") if texture else paint["mat"]
            ident = _opaque_id(category, texture["path"] if texture else name)
            material = Material(name, tuple(paint["color"]) if "color" in paint else None,
                                texture, paint.get("opacity"))
            entries[ident] = (material, category)
    return entries


def _png(image):
    buffer = QBuffer()
    if (image.isNull() or not buffer.open(QIODevice.OpenModeFlag.WriteOnly)
            or not image.save(buffer, "PNG")):
        raise ValueError("The texture image could not be decoded.")
    return bytes(buffer.data())


@lru_cache(maxsize=128)
def _thumbnail(path, _modified):
    reader = QImageReader(path)
    size = reader.size()
    if size.isValid() and max(size.width(), size.height()) > THUMBNAIL_EDGE:
        reader.setScaledSize(size.scaled(QSize(THUMBNAIL_EDGE, THUMBNAIL_EDGE),
                                         Qt.AspectRatioMode.KeepAspectRatio))
    return _png(reader.read())


class MaterialAssets:
    """Resolve only images provided by this session or the bundled catalog."""

    def __init__(self):
        self._textures = {}
        self._texture_ids = {}
        self._uploaded_aspects = {}

    def register(self, texture):
        if not texture or not (path := texture.get("path")):
            return None
        # The registry owns the first texture per identifier for the
        # document's lifetime. Reusing its key does not copy the asset.
        if type(path) is str:
            ident = self._texture_ids.get(path)
            if ident is not None:
                return ident
        ident = _opaque_id("texture", path)
        self._textures.setdefault(ident, texture)
        if type(path) is str:
            self._texture_ids[path] = ident
        return ident

    def row(self, material):
        row = {"name": material.name, "color": _rgba(material)}
        if ident := self.register(material.texture):
            row["texture"] = ident
        return row

    def catalog(self):
        return [{"id": ident, "category": category, **self.row(material)}
                for ident, (material, category) in _library().items()]

    def texture(self, ident):
        if not isinstance(ident, str) or ident not in self._textures:
            raise ValueError("Choose a texture in this project or material library.")
        return dict(self._textures[ident])

    def reference_image(self, ident):
        """Only accept decoded session uploads, never client paths or material UV scales."""
        if not isinstance(ident, str) or ident not in self._uploaded_aspects:
            raise ValueError("Choose a reference image uploaded to this session.")
        return self._textures[ident]["path"], self._uploaded_aspects[ident]

    def thumbnail(self, ident):
        if ident not in self._textures:
            raise KeyError("Texture not found.")
        try:
            path = Path(self._textures[ident]["path"])
            return _thumbnail(str(path), path.stat().st_mtime_ns)
        except (OSError, ValueError) as exc:
            raise KeyError("Texture not found.") from exc

    def upload(self, data, name):
        if not is_image_bytes(data):
            raise ValueError("Choose a supported raster texture image.")
        payload = QByteArray(data)
        device = QBuffer(payload)
        device.open(QIODevice.OpenModeFlag.ReadOnly)
        reader = QImageReader(device)
        size = reader.size()
        if not (0 < size.width() <= MAX_TEXTURE_EDGE and 0 < size.height() <= MAX_TEXTURE_EDGE):
            raise ValueError(f"Choose a texture at most {MAX_TEXTURE_EDGE} pixels per side.")
        reader.setAutoTransform(True)
        image = reader.read()
        blob = _png(image)
        name = texture_file_name(name.replace("\\", "/"))
        path = cache_image(blob, Path(name).with_suffix(".png").name, "workbench")
        width, height = image.width(), image.height()
        texture = {"path": str(path), "sw": 1.0, "sh": height / width}
        ident = self.register(texture)
        self._uploaded_aspects[ident] = height / width
        return {"texture": ident, "width": width, "height": height}


def _check_color(value):
    if (not isinstance(value, list) or len(value) not in (3, 4)
            or any(type(v) is not int or not 0 <= v <= 255 for v in value)):
        raise ValueError("Use three or four color channels between 0 and 255.")
    return value


def _paint_commands(targets, groups, material, *, register=False):
    # The four face properties use exactly the same immutable selection.
    faces = tuple(obj for obj in targets if isinstance(obj, Face))
    edges = [obj for obj in targets if isinstance(obj, Edge)]
    attrs = material.face_attrs()
    commands = []
    if faces or register:
        commands.append(SetFaceMaterialTagCommand(faces, material.name, material if register else None))
    if faces:
        # All three stamps have identical targets and change no topology.
        # Color invalidates them once, on both application and undo.
        commands.extend([SetFaceColorCommand(faces, material.color),
                         SetFaceTextureCommand(faces, material.texture, _with_color=True),
                         SetFaceOpacityCommand(faces, material.opacity, _with_color=True)])
    for group in groups:
        commands.append(SetGroupMaterialCommand(group, attrs))
    if edges:
        commands.append(SetEdgeMaterialCommand(edges, attrs))
    return commands


def _material(doc, args):
    name = args.get("material")
    material = doc.scene.materials.get(name) if isinstance(name, str) else None
    if material is None:
        raise ValueError("The material is not in this document.")
    return material


def apply_material(doc, args):
    from scripts import workbench_model_api

    material = _material(doc, args)
    index = {g.uid: g for g in doc.scene.groups} if doc.scene.edit_group is None else None
    targets, groups = doc._targets(args, group_index=index)
    if len(groups) != len(targets) or not workbench_model_api.edit_selected_groups(
            doc, groups, material=material, index=index):
        doc._execute(CompoundCommand(_paint_commands(targets, groups, material)))
    doc.scene.select(targets)


def _wears(obj, name):
    attrs = obj.attrs if isinstance(obj, Face) else obj.material
    return attrs is not None and attrs.get("mat") == name


def edit_material(doc, args):
    assets = doc.material_assets
    registry = doc.scene.materials
    library = "library" in args
    if library:
        ident = args["library"]
        if not isinstance(ident, str) or ident not in _library():
            raise ValueError("Choose a material from the library.")
        base = _library()[ident][0]
    else:
        base = _material(doc, args)
    name = args.get("name", base.name)
    if not isinstance(name, str) or not name.strip() or len(name) > 160:
        raise ValueError("Give the material a name of up to 160 characters.")
    name = name.strip()
    if not library and name != base.name and name in registry:
        raise ValueError("That material name already exists.")

    color, opacity, texture = base.color, base.opacity, base.texture
    color_changed = False
    if "color" in args:
        rgba = _check_color(args["color"])
        before_rgba = _rgba(base)
        color_changed = rgba[:3] != before_rgba[:3]
        if color_changed:
            color = tuple(v / 255 for v in rgba[:3])
        if len(rgba) == 4 and rgba[3] != before_rgba[3]:
            opacity = rgba[3] / 255
    opacity = args.get("opacity", opacity)
    if opacity is not None and (type(opacity) not in (int, float) or not 0 <= opacity <= 1):
        raise ValueError("Opacity must be between zero and one.")
    if opacity == 1:
        opacity = None
    old_texture = assets.register(texture)
    new_texture = args.get("texture", old_texture)
    replaced = new_texture != old_texture
    if replaced:
        texture = assets.texture(new_texture) if new_texture is not None else None
        if texture and base.texture:
            for key in ("sw", "sh", "rot"):
                if key in base.texture:
                    texture[key] = base.texture[key]
    if texture and color_changed:
        texture = tinted_texture(texture, color)
    material = replace(base, name=name, color=color, opacity=opacity, texture=texture)

    targets, groups = doc._targets(args) if args.get("ids") != [] and "ids" in args else ([], [])
    commands = []
    if library:
        existing = registry.get(name)
        if existing is not None and existing != material:
            material = replace(material, name=free_name(name, registry))
        commands.extend(_paint_commands(targets, groups, material,
                                        register=material.name not in registry))
    else:
        if material != base:
            if (color_changed and not replaced and base.texture is None and base.color is not None
                    and name == base.name and opacity == base.opacity and not targets and not groups):
                from scripts import workbench_model_api
                if workbench_model_api.edit_material_color(doc, name, rgba[:3]):
                    return
            if base.texture and not replaced and color_changed:
                commands.append(EditTexturedMaterialCommand(base.name, color))
            commands.append(RestampMaterialCommand(base.name, material,
                                                     preserve_texture=not replaced))
        commands.extend(_paint_commands([obj for obj in targets if not _wears(obj, base.name)],
                                        [group for group in groups if not _wears(group, base.name)],
                                        material))
    if commands:
        doc._execute(CompoundCommand(commands))
        if targets:
            doc.scene.select(targets)
