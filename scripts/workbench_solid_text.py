# SPDX-License-Identifier: GPL-3.0-or-later
"""Editable 3D text for the shared workbench, using the Qt font outlines."""
from __future__ import annotations

import base64
from copy import copy
from functools import cache
import os
from uuid import uuid4

from PySide6.QtCore import QBuffer, QIODevice
from PySide6.QtGui import QFontDatabase, QGuiApplication
from PySide6.QtWidgets import QApplication

from core.history import EditText3DCommand, InsertGroupCommand
from core.paths import app_root
from core.text3d import TEXT_KEYS, make_text_group, text_is_pristine, text_params
from tools.place_group import PlaceGroupTool
from views.component_thumbs import thumbnail_image

MAX_TEXT = 120
COMMANDS = {"solid_text_place", "solid_text_edit"}


def can_edit(group):
    return bool(group.text3d) and text_is_pristine(group)


@cache
def _font_backend():
    app = QGuiApplication.instance()
    if app is None:
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        app = QApplication([])
    fonts = app_root() / "resources" / "fonts"
    bundled = set()
    for name in ("Inter-Regular.ttf", "Inter-Medium.ttf", "Inter-Bold.ttf",
                 "SourceHanSansCN-Regular.otf", "SourceHanSansCN-Medium.otf",
                 "SourceHanSerifCN-Regular.otf"):
        handle = QFontDatabase.addApplicationFont(str(fonts / name))
        if handle >= 0:
            bundled.update(QFontDatabase.applicationFontFamilies(handle))
    families = sorted(set(QFontDatabase.families()), key=str.casefold)
    return app, sorted(bundled, key=str.casefold), families


def _families(desktop):
    _, bundled, system = _font_backend()
    return system if desktop else bundled


def _target(doc, ident):
    group = doc.scene.groups_by_uid().get(ident) if isinstance(ident, str) else None
    if group is None or not group.text3d or not doc.scene.entity_selectable(group):
        raise ValueError("Choose editable 3D text.")
    if not can_edit(group):
        raise ValueError("The letter geometry was edited by hand and cannot be regenerated.")
    return group


def options(doc, ident, desktop):
    families = _families(desktop)
    group = _target(doc, ident) if ident is not None else None
    params = None
    if group is not None:
        params = {key: group.text3d.get(key) for key in TEXT_KEYS}
    return {"fonts": families, "params": params}


def preview(doc, args, desktop):
    if not isinstance(args, dict):
        raise ValueError("Enter text and text settings.")
    text, font, bold, italic = (args.get(key) for key in ("text", "font", "bold", "italic"))
    if not isinstance(text, str) or not text.strip() or len(text.strip()) > MAX_TEXT or "\n" in text:
        raise ValueError(f"Enter one line of text up to {MAX_TEXT} characters.")
    if not isinstance(font, str) or font not in _families(desktop):
        raise ValueError("Choose an available font.")
    if type(bold) is not bool or type(italic) is not bool:
        raise ValueError("Choose the text style.")
    height, depth = doc.parse_values({"kind": "length", "values": [args.get("height"), args.get("depth")]})["values"]
    if height is None or depth is None or not 0.001 <= height <= 1000 or not 0 <= depth <= 1000:
        raise ValueError("Use a height of at least 1 mm and a non-negative depth.")
    params = text_params(text.strip(), font, bold, italic, height, depth)
    ident = args.get("id")
    if ident is not None:
        _target(doc, ident)
    group = make_text_group(params)
    if not group:
        raise ValueError("This font and text did not yield geometric letters.")
    tool = PlaceGroupTool(group, align_to_face=True)
    token = uuid4().hex
    image = QBuffer()
    image.open(QIODevice.OpenModeFlag.WriteOnly)
    if not thumbnail_image(group, 256).save(image, "PNG"):
        raise ValueError("The text preview image could not be drawn.")
    doc.pending_text = token, ident, params, tool
    return {
        "token": token, "png": base64.b64encode(bytes(image.data())).decode("ascii"),
        "edges": [[a.toTuple(), b.toTuple()] for a, b in tool.rubber_band_lines()],
    }


def command(doc, op, args, point, direction):
    stage = doc.pending_text
    if stage is None or args.get("token") != stage[0]:
        raise ValueError("Prepare the 3D text preview again.")
    _, ident, params, tool = stage
    group = tool._group
    if op == "solid_text_edit":
        target = _target(doc, ident)
        if doc.scene.edit_group is target:
            doc.end_one_group_edit()
        if params != {key: target.text3d.get(key) for key in TEXT_KEYS}:
            doc._execute(EditText3DCommand(target, params))
        doc.scene.select([target])
    elif ident is None:
        position = point(args.get("point"), "Text placement point")
        normal = direction(args["normal"], "Text placement plane") if args.get("normal") is not None else None
        tool._face_normal = normal
        pose = tool._pose_matrix(position - tool._rotate(tool._anchor))
        placed = copy(group)
        placed.xform = pose * group.xform
        doc.end_group_edit()
        doc._execute(InsertGroupCommand(placed))
    else:
        raise ValueError("Use the edit action to update existing text.")
    doc.pending_text = None
