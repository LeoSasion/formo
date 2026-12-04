# SPDX-License-Identifier: GPL-3.0-or-later
"""Sheet editing and the existing Qt vector painter for the shared workbench."""
from __future__ import annotations

import argparse
from functools import lru_cache
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
from uuid import uuid4

from core import outliner, units
from core.composition import (
    AddItemCommand, COMMON_SCALES, Composicion, CompoundCommand, CotaItem,
    EditItemCommand, MarcoVista, PAPER_SIZES_MM, RemoveItemCommand, TextoItem,
    format_scale, parse_scale,
)
from core.history import AddSheetCommand, Command, PlaceViewCommand

ROOT = Path(__file__).resolve().parents[1]
MIME = {
    "png": "image/png",
    "pdf": "application/pdf",
    "svg": "image/svg+xml",
    "dxf": "application/dxf",
}


class SheetEdit(Command):
    """Put the existing paper command on the document's own Undo stack."""

    keeps_paint = True
    keeps_groups = True

    def __init__(self, operation):
        self.operation = operation

    def do(self, scene):
        self.operation.do()
        scene.version += 1

    def undo(self, scene):
        self.operation.undo()
        scene.version += 1


def number(value, low, high, label):
    if type(value) not in (int, float) or not low <= value <= high:
        raise ValueError(f"{label} must be between {low:g} and {high:g}.")
    return float(value)


def flag(value, label):
    if not isinstance(value, bool):
        raise ValueError(f"{label} must be enabled or disabled.")
    return value


def title(value, maximum=500):
    if not isinstance(value, str) or not value.strip() or len(value) > maximum:
        raise ValueError(f"Enter text between 1 and {maximum} characters.")
    return value.strip()


def frame_problem(frame, scene):
    if frame.view_key.startswith("scene:") and not any(
            frame.view_key == "scene:" + view.name for view in scene.saved_views):
        return "missing_scene"
    if frame.perspective or frame.style != "vectorial":
        return "raster"
    return None


def index_of_identity(items, wanted):
    for index, item in enumerate(items):
        if item is wanted:
            return index
    raise ValueError("Choose an item on this sheet.")


def object_label(item):
    label = getattr(item, "list_name", "") or ""
    if label:
        return label
    if isinstance(item, MarcoVista):
        return item.title_text or item.view_key.partition(":")[2] or item.view_key
    if isinstance(item, CotaItem):
        return item.label()
    if isinstance(item, TextoItem):
        return item.text.splitlines()[0] if item.text else ""
    return ""


def item_kind(item):
    if isinstance(item, MarcoVista):
        return "frame"
    if isinstance(item, CotaItem):
        return "dimension"
    if isinstance(item, TextoItem):
        return "text"
    return {"Cajetin": "title_block", "ImagenItem": "image",
            "BarraEscala": "scale_bar"}.get(type(item).__name__, "object")


class Sheets:
    """Stable session identities for existing sheet objects, including undo."""

    def __init__(self):
        self._ids = {}

    def _id(self, item):
        key = id(item)
        if key not in self._ids:
            self._ids[key] = item, uuid4().hex
        return self._ids[key][1]

    def _find(self, candidates, key):
        return next((item for item in candidates if self._id(item) == key), None)

    def sheet(self, scene, key):
        found = self._find(scene.compositions, key)
        if found is None:
            raise ValueError("Choose a sheet.")
        return found

    def summary(self, scene, view_ids):
        by_key = {"scene:" + view.name: view_ids.get(view) for view in scene.saved_views}
        all_scales = sorted(set(COMMON_SCALES).union(
            scale for scale in scene.custom_scales if 0.01 <= scale <= 100000))
        scales = [[scale, format_scale(scale)] for scale in all_scales]
        result = []
        for sheet in scene.compositions:
            width, height = sheet.page_size_mm()
            items = []
            for item in sorted(sheet.all_items(), key=lambda value: getattr(value, "z", 0)):
                w = max(3.0, float(getattr(item, "w_mm", 16.0)))
                h = max(4.0, float(getattr(item, "h_mm", 8.0)))
                x, y = item.x_mm, item.y_mm
                if isinstance(item, CotaItem):
                    points = [(0, 0), (item.dx_mm, item.dy_mm), *item.line_points()]
                    xs, ys = zip(*points)
                    x += min(xs)
                    y += min(ys)
                    w, h = max(3.0, max(xs) - min(xs)), max(4.0, max(ys) - min(ys))
                wire = {
                    "id": self._id(item), "kind": item_kind(item),
                    "label": object_label(item),
                    "bounds": [x, y, w, h],
                    "origin": [item.x_mm, item.y_mm],
                    "locked": getattr(item, "locked", False),
                    "hidden": getattr(item, "hidden", False),
                }
                if isinstance(item, MarcoVista):
                    wire.update(scale=item.scale_n, scale_label=format_scale(item.scale_n),
                                source=by_key.get(item.view_key), source_label=item.view_key,
                                layer_colours=item.layer_colours, annotations=item.annotations,
                                rotation=item.rot_deg, problem=frame_problem(item, scene),
                                perspective=item.perspective)
                elif isinstance(item, (TextoItem, CotaItem)):
                    wire["text"] = item.text
                items.append(wire)
            result.append({
                "id": self._id(sheet), "name": sheet.name, "paper": sheet.paper,
                "landscape": sheet.landscape, "margin": sheet.margin_mm,
                "size": [width, height], "border": sheet.border, "items": items,
                "paper_options": list(PAPER_SIZES_MM), "scales": scales,
            })
        return result

    def command(self, doc, op, data):
        scene = doc.scene
        if op == "sheet_add":
            names = {sheet.name for sheet in scene.compositions}
            candidate = next(f"A-{n:02}" for n in range(1, len(names) + 2)
                             if f"A-{n:02}" not in names)
            name = title(data.get("name", candidate), 120)
            if name in names:
                raise ValueError("A sheet already has that name.")
            sheet = Composicion(name=name, paper="A3", border=True)
            sheet.cajetin = sheet.default_cajetin()
            width, _ = sheet.page_size_mm()
            sheet.cajetin.w_mm = min(94.0, sheet.cajetin.w_mm)
            sheet.cajetin.x_mm = width - sheet.margin_mm - sheet.cajetin.w_mm
            sheet.cajetin.campos = [["Project", "{archivo}"], ["Sheet", "{nombre}"],
                                    ["Scale", "{escala}"]]
            doc._execute(AddSheetCommand(sheet))
            return
        sheet = self.sheet(scene, data.get("sheet"))
        width, height = sheet.page_size_mm()
        z = max((getattr(item, "z", 0.0) for item in sheet.all_items()), default=0) + 1
        if op == "sheet_settings":
            changes = {}
            if "name" in data:
                changes["name"] = title(data["name"], 120)
                if any(other is not sheet and other.name == changes["name"]
                       for other in scene.compositions):
                    raise ValueError("A sheet already has that name.")
            if "paper" in data:
                if not isinstance(data["paper"], str) or data["paper"] not in PAPER_SIZES_MM:
                    raise ValueError("Choose an ISO paper size.")
                changes["paper"] = data["paper"]
            if "landscape" in data:
                changes["landscape"] = flag(data["landscape"], "Landscape orientation")
            if "border" in data:
                changes["border"] = flag(data["border"], "Page border")
            if "margin" in data:
                changes["margin_mm"] = number(data["margin"], 0, 60, "Margin")
            if sheet.cajetin is not None and any(key in changes for key in ("paper", "landscape", "margin_mm")):
                paper = changes.get("paper", sheet.paper)
                landscape = changes.get("landscape", sheet.landscape)
                w, h = PAPER_SIZES_MM[paper]
                if landscape:
                    w, h = h, w
                m = changes.get("margin_mm", sheet.margin_mm)
                title_block = sheet.cajetin
                operation = CompoundCommand([
                    EditItemCommand(sheet, changes),
                    EditItemCommand(title_block, {
                        "x_mm": max(m, w - m - title_block.w_mm),
                        "y_mm": max(m, h - m - title_block.h_mm),
                    }),
                ])
            else:
                operation = EditItemCommand(sheet, changes)
            doc._execute(SheetEdit(operation))
        elif op == "sheet_place":
            view = doc._view(data.get("view"))
            margin = float(sheet.margin_mm)
            w = min(240.0, width - 2 * margin)
            h = min(119.0, max(30.0, (height - 2 * margin) * .43))
            scale = (number(data["scale"], .01, 100000.0, "Scale") if "scale" in data
                     else outliner.fit_scale(scene, view, w, h))
            if "point" in data:
                x, y = _page_point(data["point"], width, height)
                x = max(margin, min(x - w / 2, width - margin - w))
                y = max(margin, min(y - h / 2, height - margin - h))
            else:
                x, y = outliner.free_slot(sheet, w, h)
            frame = MarcoVista(x_mm=x, y_mm=y, w_mm=w, h_mm=h, scale_n=scale,
                               view_key="scene:" + view.name, style="vectorial",
                               show_title=True, title_style="simple", uid=uuid4().hex, z=z)
            doc._execute(PlaceViewCommand(sheet, frame))
        elif op == "sheet_add_text":
            x, y = _page_point(data.get("point"), width, height)
            item = TextoItem(x_mm=x, y_mm=y, text=title(data.get("text")),
                             w_mm=min(80.0, max(10.0, width - x)), z=z)
            doc._execute(SheetEdit(AddItemCommand(sheet, item)))
        elif op == "sheet_add_dimension":
            points = data.get("points")
            if not isinstance(points, list) or len(points) != 2:
                raise ValueError("Choose two measured points.")
            a, b = (_page_point(point, width, height) for point in points)
            dx, dy = b[0] - a[0], b[1] - a[1]
            if math.hypot(dx, dy) < .1:
                raise ValueError("Choose two different measured points.")
            picked = self._find(sheet.frames, data.get("item"))
            if picked is None or picked.perspective:
                raise ValueError("Choose a scaled view before dimensioning it.")
            settings = units.model_units_of(scene)
            item = CotaItem(x_mm=a[0], y_mm=a[1], dx_mm=dx, dy_mm=dy,
                            scale_n=picked.scale_n, sep_mm=7, z=z, units=settings["length"],
                            decimals=settings["precision"])
            doc._execute(SheetEdit(AddItemCommand(sheet, item)))
        elif op in ("sheet_edit_item", "sheet_remove_item"):
            item = self._find(sheet.all_items(), data.get("item"))
            if item is None:
                raise ValueError("Choose an item on this sheet.")
            if op == "sheet_remove_item":
                if getattr(item, "locked", False):
                    raise ValueError("Unlock the item before deleting it.")
                doc._execute(SheetEdit(RemoveItemCommand(sheet, item)))
                return
            changes = {}
            for key in ("locked", "hidden"):
                if key in data:
                    changes[key] = flag(data[key], key.title())
            if item.locked and any(key not in ("op", "sheet", "item", "locked", "hidden") for key in data):
                raise ValueError("Unlock the item before editing it.")
            if "point" in data:
                changes["x_mm"], changes["y_mm"] = _page_point(data["point"], width, height)
            if "text" in data and isinstance(item, (TextoItem, CotaItem)):
                text = data["text"]
                changes["text"] = ("" if isinstance(item, CotaItem) and text == "" else title(text))
            custom = None
            if isinstance(item, MarcoVista):
                if "view" in data:
                    changes.update(view_key="scene:" + doc._view(data["view"]).name,
                                   cam_target=None, cam_yaw=None, cam_pitch=None)
                if "scale" in data:
                    changes["scale_n"] = number(data["scale"], .01, 100000, "Scale")
                if "scale_text" in data:
                    custom = number(parse_scale(title(data["scale_text"], 60), default=0.0),
                                    .01, 100000, "Scale")
                    changes["scale_n"] = custom
                if "rotation" in data:
                    changes["rot_deg"] = number(data["rotation"], -360, 360, "Rotation")
                if "size" in data:
                    w, h = _page_point(data["size"], width, height)
                    changes["w_mm"], changes["h_mm"] = max(10.0, w), max(10.0, h)
                for key in ("annotations", "layer_colours"):
                    if key in data:
                        changes[key] = flag(data[key], key)
                if "vector" in data:
                    if not flag(data["vector"], "Vector style"):
                        raise ValueError("This workbench supports parallel vector sheet views.")
                    changes.update(style="vectorial", perspective=False)
            if not changes:
                return
            operation = EditItemCommand(item, changes)
            if custom is not None and custom not in COMMON_SCALES and custom not in scene.custom_scales:
                operation = CompoundCommand([
                    operation, EditItemCommand(scene, {"custom_scales": [*scene.custom_scales, custom]}),
                ])
            doc._execute(SheetEdit(operation))
        else:
            raise ValueError("Unknown sheet command.")

    def export(self, doc, options, extension):
        if extension not in MIME:
            raise ValueError("Choose PNG, PDF, SVG or DXF.")
        scene = doc.scene
        sheet = self.sheet(scene, options.get("sheet"))
        sheet_index = index_of_identity(scene.compositions, sheet)
        frame_index = -1
        raster = False
        if extension == "dxf":
            frame = self._find(sheet.frames, options.get("frame"))
            if frame is None or frame.hidden or frame.perspective:
                raise ValueError("Choose a visible parallel view for DXF.")
            frame_index = index_of_identity(sheet.frames, frame)
        else:
            raster = any(frame_problem(frame, scene) == "raster"
                         for frame in sheet.frames if not frame.hidden)
            if raster and (options.get("raster") != "1" or not raster_available()):
                raise ValueError("This sheet has a raster or perspective view. Convert it to a parallel vector view.")
        language = options.get("lang", "en")
        output = render_document(doc.recovery_download(), doc.name, sheet_index,
                                 extension, frame_index, language, raster=raster)
        return sheet.name, output


def _page_point(value, width, height):
    if not isinstance(value, list) or len(value) != 2:
        raise ValueError("Choose a point on the sheet.")
    return (number(value[0], 0, width, "Paper X"), number(value[1], 0, height, "Paper Y"))


def _worker_options(raster):
    environment = {**os.environ, "QT_QPA_PLATFORM": "windows" if raster else "offscreen"}
    if sys.platform == "win32":
        environment.setdefault("QT_QPA_FONTDIR", str(Path(os.environ.get("WINDIR", "C:/Windows")) / "Fonts"))
    return dict(cwd=ROOT, env=environment, capture_output=True,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))


@lru_cache(maxsize=1)
def raster_available():
    if sys.platform != "win32":
        return False
    try:
        probe = subprocess.run(
            [sys.executable, "-m", "scripts.workbench_sheets", "--probe"],
            timeout=8, **_worker_options(True),
        )
        return probe.returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        return False


def render_document(data, name, sheet, extension, frame, language, *, raster=False):
    # Keep Qt GUI/font initialization out of the HTTP and modeling process.
    with tempfile.TemporaryDirectory(prefix="formo-workbench-sheet-") as folder:
        model = Path(folder) / "sheet.igz"
        output = Path(folder) / ("sheet." + extension)
        model.write_bytes(data)
        try:
            worker = subprocess.run(
                [sys.executable, "-m", "scripts.workbench_sheets", "--", str(model), str(output),
                 str(sheet), str(frame), name, "zh-CN" if language == "zh-CN" else "en",
                 "raster" if raster else "vector"],
                timeout=54, **_worker_options(raster),
            )
        except subprocess.TimeoutExpired as error:
            raise ValueError("The sheet render took too long.") from error
        if worker.returncode or not output.is_file():
            detail = worker.stdout.decode("utf-8", errors="replace").strip()
            raise ValueError(detail or "The sheet could not be rendered.")
        return output.read_bytes()


def _renderer(scene, name, comp, viewport=None):
    from core.camera import OrbitCamera
    from views.composer import ComposerWindow
    from views.viewport.overlay import OverlayMixin

    class Painter:
        # Like SceneThumbnailer, borrow the composer's real frame state and
        # millimetre drawing without constructing a window or GL viewport.
        _scene = ComposerWindow._scene
        _with_frame_camera = ComposerWindow._with_frame_camera
        _visibility_sig = ComposerWindow._visibility_sig
        _scene_geometry = ComposerWindow._scene_geometry
        _collect_geometry_arrays = ComposerWindow._collect_geometry_arrays
        _frame_geometry = ComposerWindow._frame_geometry
        _own_view_bump = ComposerWindow._own_view_bump
        frame_is_perspective = ComposerWindow.frame_is_perspective
        missing_scene = ComposerWindow.missing_scene
        compute_hlr = ComposerWindow.compute_hlr
        render_frame = ComposerWindow.render_frame
        compute_annotations = ComposerWindow.compute_annotations
        _extension_marks = ComposerWindow._extension_marks
        _section_marks = ComposerWindow._section_marks
        _chainage_marks = staticmethod(ComposerWindow._chainage_marks)
        _set_field_context = ComposerWindow._set_field_context
        _paint_sheet = ComposerWindow._paint_sheet
        toc_rows = ComposerWindow.toc_rows
        profile_for = ComposerWindow.profile_for
        _profile_sampler = ComposerWindow._profile_sampler
        image_cache = ComposerWindow.image_cache
        model_view_drawing = ComposerWindow.model_view_drawing
        frame_line_groups = ComposerWindow.frame_line_groups
        dxf_cut_layers = ComposerWindow.dxf_cut_layers

        def _touch_frame_sheet(self, frame):
            pass

    renderer = Painter()
    camera = viewport.camera if viewport is not None else OrbitCamera()
    if isinstance(scene.camera_home, dict):
        from PySide6.QtGui import QVector3D
        camera.target = QVector3D(*scene.camera_home.get("target", (0, 0, 0)))
        for key in ("distance", "yaw", "pitch", "fov_deg", "perspective"):
            if key in scene.camera_home:
                setattr(camera, key, scene.camera_home[key])
    if viewport is None:
        viewport = SimpleNamespace(
            scene=scene, camera=camera, update=lambda: None,
            _format_dim_value=OverlayMixin._format_dim_value,
        )
    renderer._window = SimpleNamespace(viewport=viewport, _current_path=name)
    renderer.comp = comp
    for cache in ("render_cache", "hlr_cache", "annot_cache", "hlr_kinds",
                  "hlr_fills", "hlr_styles", "hlr_fill_styles", "_images"):
        setattr(renderer, cache, {})
    renderer._stale = set()
    return renderer


def _native_viewport():
    from PySide6.QtCore import Qt
    from PySide6.QtWidgets import QApplication
    from core.gl_fallback import negotiate_gl_format
    from main import _configure_surface_format
    from views.viewport import Viewport

    _configure_surface_format()
    app = QApplication([])
    app.setProperty("gl_fallback", negotiate_gl_format())
    viewport = Viewport()
    viewport.setAttribute(Qt.WidgetAttribute.WA_DontShowOnScreen, True)
    viewport.resize(640, 480)
    viewport.show()
    app.processEvents()
    if not viewport.isValid() or viewport._gl is None:
        raise ValueError("The Windows raster sheet renderer could not initialize OpenGL.")
    return app, viewport


def _write_sheet(model, path, sheet_index, frame_index, name, language, mode):
    from PySide6.QtCore import QMarginsF, QRect, QRectF, QSize, Qt
    from PySide6.QtGui import QFontDatabase, QGuiApplication, QImage, QPageLayout, QPageSize, QPainter, QPdfWriter
    from core import _native, i18n
    from core.scene import Scene
    from formats import igz

    _native.require()
    if mode == "raster":
        app, viewport = _native_viewport()
        scene = viewport.scene
    else:
        app = QGuiApplication.instance() or QGuiApplication([])
        viewport = None
        scene = Scene()
    for font in ("Inter-Regular.ttf", "SourceHanSansCN-Regular.otf"):
        QFontDatabase.addApplicationFont(str(ROOT / "resources" / "fonts" / font))
    i18n.set_language(language)
    igz.load_into(scene, model, embedded_only=True)
    comp = scene.compositions[sheet_index]
    renderer = _renderer(scene, name, comp, viewport)
    extension = path.suffix[1:]
    if extension == "dxf":
        from formats.dxf_out import save_dxf_layers
        from views.composer import dxf_groups_by_layer, frame_title_text
        frame = comp.frames[frame_index]
        if renderer.missing_scene(frame) is not None:
            raise ValueError("This view's saved scene is missing.")
        drawing = renderer.model_view_drawing(frame, for_dxf=True)
        texts = []
        if drawing.layers is None:
            groups = renderer.frame_line_groups(frame)
        else:
            label = frame_title_text(frame).split(" — ")[0]
            groups = dxf_groups_by_layer(drawing, label, frame.hidden_lines, texts)
        cuts, solids = renderer.dxf_cut_layers(frame)
        save_dxf_layers(path, groups + cuts, solids, texts)
        return

    for frame in comp.frames:
        if frame.hidden or renderer.missing_scene(frame) is not None:
            continue
        if frame_problem(frame, scene) == "raster":
            if viewport is None:
                raise ValueError("This frame needs the Windows raster sheet renderer.")
            renderer._render_dpi = 120 if extension == "png" else 254
            rendered = renderer.render_frame(frame)
            if rendered is None or rendered.isNull():
                raise ValueError("A raster view could not be rendered.")
        else:
            renderer.compute_hlr(frame)
            renderer.annot_cache[id(frame)] = renderer.compute_annotations(frame)

    width, height = comp.page_size_mm()
    pixels_per_mm = 10.0  # 254 integer dpi gives exact ISO paper dimensions.
    if extension == "pdf":
        target = QPdfWriter(str(path))
        target.setPageSize(QPageSize(getattr(QPageSize.PageSizeId, comp.paper)))
        target.setPageOrientation(QPageLayout.Orientation.Landscape if comp.landscape
                                  else QPageLayout.Orientation.Portrait)
        target.setPageMargins(QMarginsF(), QPageLayout.Unit.Millimeter)
        target.setResolution(254)
    elif extension == "svg":
        from PySide6.QtSvg import QSvgGenerator
        target = QSvgGenerator()
        target.setFileName(str(path))
        size = QSize(round(width * pixels_per_mm), round(height * pixels_per_mm))
        target.setSize(size)
        target.setViewBox(QRect(0, 0, size.width(), size.height()))
        target.setResolution(254)
        target.setTitle(comp.name)
    else:
        pixels_per_mm = min(5.0, 1800 / max(width, height))
        target = QImage(
            round(width * pixels_per_mm), round(height * pixels_per_mm), QImage.Format.Format_RGB32,
        )
        target.fill(Qt.GlobalColor.white)
    painter = QPainter(target)
    try:
        if not painter.isActive():
            raise ValueError("Could not open the sheet drawing surface.")
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        painter.scale(pixels_per_mm, pixels_per_mm)
        painter.fillRect(QRectF(0, 0, width, height), Qt.GlobalColor.white)
        renderer._paint_sheet(painter, comp)
    finally:
        painter.end()
    if extension == "png" and not target.save(str(path), "PNG"):
        raise ValueError("Could not write the sheet preview.")
    del target
    if viewport is not None:
        viewport.hide()
    app.processEvents()


def main():
    if sys.argv[1:] == ["--probe"]:
        try:
            app, viewport = _native_viewport()
            viewport.hide()
            app.processEvents()
        except ValueError:
            return 1
        return 0
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("sheet", type=int)
    parser.add_argument("frame", type=int)
    parser.add_argument("name")
    parser.add_argument("language")
    parser.add_argument("mode", choices=("vector", "raster"))
    args = parser.parse_args()
    try:
        _write_sheet(args.model, args.output, args.sheet, args.frame, args.name, args.language, args.mode)
    except ValueError as error:
        print(error)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
