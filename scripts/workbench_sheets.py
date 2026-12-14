# SPDX-License-Identifier: GPL-3.0-or-later
"""Sheet editing and the existing Qt vector painter for the shared workbench."""
from __future__ import annotations

import argparse
import json
from dataclasses import replace
from functools import lru_cache
import math
from importlib.util import find_spec
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from threading import Timer
from time import monotonic
from types import SimpleNamespace
from uuid import uuid4

from core import outliner, units
from core.composition import (
    AddItemCommand, COMMON_SCALES, Composicion, CompoundCommand, CotaItem,
    EditItemCommand, MarcoVista, PAPER_SIZES_MM, RemoveItemCommand, TextoItem,
    format_scale, parse_scale, sheet_number,
)
from core.history import AddSheetCommand, Command, MoveSheetCommand, PlaceViewCommand, SetSheetPrintCommand
from core.sheet_folders import sheet_printed
from scripts.workbench_annotations import baseline_spacing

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

def text_style(data):
    if not isinstance(data, dict):
        raise ValueError("Choose a valid text style.")
    color = data.get("color")
    if (not isinstance(color, str) or len(color) != 7 or not color.startswith("#")
            or any(c not in "0123456789abcdefABCDEF" for c in color[1:])):
        raise ValueError("Choose a six-digit text color.")
    align = data.get("align")
    if align not in ("left", "center", "right"):
        raise ValueError("Choose a text alignment.")
    return dict(family=title(data.get("family"), 120),
                size_pt=number(data.get("size_pt"), 4, 180, "Text size"),
                color=color, align=align,
                **{key: flag(data.get(key), key.title())
                   for key in ("bold", "italic", "underline")})


def frame_problem(frame, scene, *, view_keys=None):
    if frame.view_key.startswith("scene:"):
        # A newly loaded view can have a name before it has a session ID.
        if view_keys is None:
            view_keys = ("scene:" + view.name for view in scene.saved_views)
        if frame.view_key not in view_keys:
            return "missing_scene"
    if frame.perspective or frame.style != "vectorial":
        return "raster"
    return None


def index_of_identity(items, wanted):
    for index, item in enumerate(items):
        if item is wanted:
            return index
    raise ValueError("Choose an item on this sheet.")


def object_label(item, measured=None):
    label = getattr(item, "list_name", "") or ""
    if label:
        return label
    if isinstance(item, MarcoVista):
        return item.title_text or item.view_key.partition(":")[2] or item.view_key
    if type(item) is CotaItem:
        return item.label(measured=measured)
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
        self.raster = RasterWorker()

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
        from core._native import require
        dimension_bounds = require().sheet_dimension_bounds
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
                    x, y, w, h = dimension_bounds(
                        x, y, item.dx_mm, item.dy_mm, item.line_points())
                measured = item.auto_label() if type(item) is CotaItem else None
                wire = {
                    "id": self._id(item), "kind": item_kind(item),
                    "label": object_label(item, measured),
                    "bounds": [x, y, w, h],
                    "origin": [item.x_mm, item.y_mm],
                    "locked": getattr(item, "locked", False),
                    "hidden": getattr(item, "hidden", False),
                }
                if isinstance(item, MarcoVista):
                    wire.update(scale=item.scale_n, scale_label=format_scale(item.scale_n),
                                source=by_key.get(item.view_key), source_label=item.view_key,
                                layer_colours=item.layer_colours, annotations=item.annotations,
                                rotation=item.rot_deg, problem=frame_problem(item, scene, view_keys=by_key),
                                perspective=item.perspective)
                elif isinstance(item, (TextoItem, CotaItem)):
                    wire["text"] = item.text
                    if isinstance(item, TextoItem):
                        wire["text_style"] = {key: getattr(item, key) for key in (
                            "family", "size_pt", "bold", "italic", "underline", "color", "align")}
                    else:
                        wire["measured"] = (measured if type(item) is CotaItem
                                            else replace(item, text="").label())
                items.append(wire)
            number = sheet_number(sheet) or ""
            result.append({
                "number": number if "{" not in number else "",
                "id": self._id(sheet), "name": sheet.name, "paper": sheet.paper,
                "landscape": sheet.landscape, "margin": sheet.margin_mm,
                "print_in_all": sheet.print_in_all, "included": sheet_printed(scene, sheet),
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
        if op == "sheet_print":
            enabled = flag(data.get("enabled"), "Include in print set")
            if enabled != sheet.print_in_all:
                doc._execute(SetSheetPrintCommand([sheet], enabled))
            return
        if op == "sheet_move":
            index = data.get("index")
            if type(index) is not int or not 0 <= index < len(scene.compositions):
                raise ValueError("Choose a valid position in the sheet set.")
            if scene.compositions[index] is not sheet:
                doc._execute(MoveSheetCommand(sheet, index))
            return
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
            style = text_style(data["text_style"]) if "text_style" in data else {}
            item = TextoItem(x_mm=x, y_mm=y, text=title(data.get("text")),
                             w_mm=min(80.0, max(10.0, width - x)), z=z, **style)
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
        elif op == "sheet_add_baseline":
            base = self._find(sheet.cotas, data.get("item"))
            if base is None or base.locked or base.hidden:
                raise ValueError("Choose a visible and unlocked dimension as the baseline.")
            x, y = _page_point(data.get("point"), width, height)
            dx, dy = x - base.x_mm, y - base.y_mm
            run = abs(dx) if base.axis == "h" else abs(dy) if base.axis == "v" else math.hypot(dx, dy)
            if run < 0.1:
                raise ValueError("Choose a point away from the baseline origin.")
            step = baseline_spacing(scene.dimension_style)
            item = replace(base, dx_mm=dx, dy_mm=dy, z=z, sep_mm=base.sep_mm + math.copysign(step, base.sep_mm),
                           text="", list_name="", group_id="", text_dx_mm=0.0, text_dy_mm=0.0,
                           anchor_uid="", a_world=None, b_world=None)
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
            if "text_style" in data and isinstance(item, TextoItem):
                changes.update(text_style(data["text_style"]))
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
                                 extension, frame_index, language, raster=raster, worker=self.raster)
        return sheet.name, output

    def export_set(self, doc, options):
        sheets, raster = self.set_pages(doc, options.get("raster") == "1")
        return render_document(doc.recovery_download(), doc.name, sheets, "pdf", -1,
                               options.get("lang", "en"), raster=raster, worker=self.raster)

    def set_pages(self, doc, supports_raster):
        scene = doc.scene
        sheets = [index for index, sheet in enumerate(scene.compositions) if sheet_printed(scene, sheet)]
        if not sheets:
            raise ValueError("Include at least one sheet in the print set.")
        raster = any(frame_problem(frame, scene) == "raster"
                     for index in sheets for frame in scene.compositions[index].frames
                     if not frame.hidden)
        if raster and (not supports_raster or not raster_available()):
            raise ValueError("The print set has a perspective sheet that requires the Windows raster renderer.")
        return sheets, raster


def print_available():
    return sys.platform == "win32" and find_spec("PySide6.QtPrintSupport") is not None


class SheetPrints:
    """One native printer dialog at a time, out of the document HTTP thread."""

    def __init__(self):
        self.job = None
        self.finished = {}

    def start(self, session, doc, args):
        if not print_available():
            raise ValueError("System printing is unavailable.")
        if self.job is not None:
            self.status(self.job[0])
        if self.job is not None:
            raise ValueError("Close the active system print dialog first.")
        if not isinstance(args, dict):
            raise ValueError("Choose a sheet set to print.")
        owner = args.get("owner")
        if type(owner) is not int or not 0 < owner < 2 ** 63:
            raise ValueError("Choose a Windows workbench window for the print dialog.")
        pages, raster = doc.sheets.set_pages(doc, args.get("raster") is True)
        folder = tempfile.TemporaryDirectory(prefix="formo-sheet-print-")
        path = Path(folder.name)
        try:
            model, log = path / "sheet.igz", path / "print.log"
            model.write_bytes(doc.recovery_download())
            with log.open("wb") as messages:
                process = subprocess.Popen(
                    [sys.executable, "-m", "scripts.workbench_sheets", "--system-print",
                     str(model), ",".join(map(str, pages)), doc.name,
                     "zh-CN" if args.get("lang") == "zh-CN" else "en",
                     "raster" if raster else "vector", str(owner)],
                    stdout=messages, stderr=subprocess.STDOUT, **_worker_options(True),
                )
        except Exception:
            folder.cleanup()
            raise
        self.finished.pop(session, None)
        self.job = session, process, folder, log
        return {"state": "pending"}

    def status(self, session):
        if self.job is None or self.job[0] != session:
            return self.finished.get(session, {"state": "idle"})
        _, process, folder, log = self.job
        result = process.poll()
        if result is None:
            return {"state": "pending"}
        response = {"state": "done" if result == 0 else "cancelled" if result == 2 else "failed"}
        if result not in (0, 2):
            response["error"] = log.read_text(encoding="utf-8", errors="replace").strip() or "The sheet set could not be printed."
        folder.cleanup()
        self.job = None
        self.finished[session] = response
        return response

    def close(self, session=None):
        if self.job is not None and (session is None or self.job[0] == session):
            _, process, folder, _ = self.job
            if process.poll() is None:
                _kill_sheet_worker(process)
                process.wait()
            folder.cleanup()
            self.job = None
        if session is None:
            self.finished.clear()
        else:
            self.finished.pop(session, None)


def _page_point(value, width, height):
    if not isinstance(value, list) or len(value) != 2:
        raise ValueError("Choose a point on the sheet.")
    return (number(value[0], 0, width, "Paper X"), number(value[1], 0, height, "Paper Y"))


def _kill_sheet_worker(process):
    if process.poll() is not None:
        return
    if sys.platform == "win32":
        # The Windows venv launcher can have a separate Qt child holding
        # the response pipe open. Stop both to unblock a timed-out read.
        taskkill = Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32/taskkill.exe"
        try:
            subprocess.run([str(taskkill), "/PID", str(process.pid), "/T", "/F"],
                           capture_output=True, timeout=5, check=False,
                           creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        except (OSError, subprocess.TimeoutExpired):
            pass
    if process.poll() is None:
        process.kill()


def _worker_options(raster):
    environment = {**os.environ, "QT_QPA_PLATFORM": "windows" if raster else "offscreen"}
    if sys.platform == "win32":
        environment.setdefault("QT_QPA_FONTDIR", str(Path(os.environ.get("WINDIR", "C:/Windows")) / "Fonts"))
    return dict(cwd=ROOT, env=environment,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))


@lru_cache(maxsize=1)
def raster_available():
    if sys.platform != "win32":
        return False
    try:
        with subprocess.Popen(
            [sys.executable, "-m", "scripts.workbench_sheets", "--probe"],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, **_worker_options(True),
        ) as probe:
            try:
                return probe.wait(timeout=8) == 0
            except subprocess.TimeoutExpired:
                _kill_sheet_worker(probe)
                return False
    except OSError:
        return False


class RasterWorker:
    """Keep a document's hidden GL context warm between preview and export.

    WorkbenchServer serializes requests. The child owns Qt on its main thread,
    receives only server-created temporary paths and exits on stdin EOF.
    """

    def __init__(self):
        self.process = None
        self.last_use = 0

    def reap(self, now):
        if self.process and (self.process.poll() is not None or now - self.last_use > 45):
            self.close()

    def close(self):
        process, self.process = self.process, None
        if process is None:
            return
        with process:
            try:
                process.stdin.close()
                process.wait(timeout=1)
            except (OSError, subprocess.TimeoutExpired):
                _kill_sheet_worker(process)

    def render(self, model, output, sheet, frame, name, language):
        self.reap(monotonic())
        if self.process is None:
            try:
                self.process = subprocess.Popen(
                    [sys.executable, "-m", "scripts.workbench_sheets", "--raster-worker"],
                    stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                    **_worker_options(True),
                )
            except OSError as exc:
                raise ValueError("The sheet renderer could not start.") from exc
        process = self.process
        # Bound a stalled driver without blocking service shutdown or leaving
        # a background reader attached to the next request.
        deadline = Timer(54, _kill_sheet_worker, (process,))
        deadline.daemon = True
        deadline.start()
        try:
            job = [str(model), str(output), sheet, frame, name, language]
            process.stdin.write((json.dumps(job) + "\n").encode("ascii"))
            process.stdin.flush()
            result = process.stdout.readline()
            if not result:
                raise ValueError("The sheet renderer stopped or timed out.")
            error = json.loads(result)
            if error or not output.is_file():
                raise ValueError(error or "The sheet could not be rendered.")
        except OSError as exc:
            self.close()
            raise ValueError("The sheet renderer stopped unexpectedly.") from exc
        except ValueError:
            self.close()
            raise
        finally:
            deadline.cancel()
            self.last_use = monotonic()


def render_document(data, name, sheet, extension, frame, language, *, raster=False, worker=None):
    language = "zh-CN" if language == "zh-CN" else "en"
    # Keep Qt GUI/font initialization out of the HTTP and modeling process.
    with tempfile.TemporaryDirectory(prefix="formo-workbench-sheet-") as folder:
        model = Path(folder) / "sheet.igz"
        output = Path(folder) / ("sheet." + extension)
        model.write_bytes(data)
        if raster and worker is not None:
            worker.render(model, output, sheet, frame, name, language)
            return output.read_bytes()
        selector = ",".join(map(str, sheet)) if isinstance(sheet, list) else str(sheet)
        args = [sys.executable, "-m", "scripts.workbench_sheets", "--", str(model), str(output),
                selector, str(frame), name, language, "raster" if raster else "vector"]
        # A stalled Windows venv child may outlive the launcher and keep an
        # inherited stdout pipe open. Bound the wait for the whole tree.
        try:
            with tempfile.TemporaryFile() as messages, subprocess.Popen(
                args, stdout=messages, stderr=subprocess.DEVNULL, **_worker_options(raster),
            ) as process:
                try:
                    status = process.wait(timeout=54)
                except subprocess.TimeoutExpired as exc:
                    _kill_sheet_worker(process)
                    raise ValueError("The sheet render took too long.") from exc
                if status or not output.is_file():
                    messages.seek(0)
                    detail = messages.read().decode("utf-8", errors="replace").strip()
                    raise ValueError(detail or "The sheet could not be rendered.")
        except OSError as exc:
            raise ValueError("The sheet renderer could not run.") from exc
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

    class SheetViewport(Viewport):
        def paintGL(self):
            # Qt paints the empty window at show time, even offscreen. Only
            # render_image's export FBO is ever read by this worker.
            if self._export_size is None:
                return
            # Keep the interactive uploader's per-frame budget, but finish
            # all cached map tiles before the one and only FBO readback.
            while True:
                self._tex_deferred = False
                super().paintGL()
                if not self._tex_deferred:
                    return

        def _schedule_tile_requests(self):
            # An export can only include local tiles. Do not start downloads
            # in the worker that might arrive during the next snapshot.
            pass

    _configure_surface_format()
    app = QApplication([])
    app.setProperty("gl_fallback", negotiate_gl_format())
    viewport = SheetViewport()
    viewport.setAttribute(Qt.WidgetAttribute.WA_DontShowOnScreen, True)
    viewport.resize(640, 480)
    viewport.show()
    app.processEvents()
    if not viewport.isValid() or viewport._gl is None or viewport._program is None:
        raise ValueError("The Windows raster sheet renderer could not initialize OpenGL.")
    return app, viewport


def _raster_loop():
    # Keep diagnostic prints out of the line-delimited response stream.
    replies, sys.stdout = sys.stdout, sys.stderr
    from PySide6.QtGui import QFontDatabase

    app, viewport = _native_viewport()
    for font in ("Inter-Regular.ttf", "SourceHanSansCN-Regular.otf"):
        QFontDatabase.addApplicationFont(str(ROOT / "resources" / "fonts" / font))
    for line in sys.stdin.buffer:
        try:
            model, output, sheet, frame, name, language = json.loads(line)
            _write_sheet(Path(model), Path(output), sheet, frame, name, language,
                         "raster", native=(app, viewport))
        except Exception as exc:
            print(json.dumps(str(exc) or "The sheet could not be rendered."), file=replies, flush=True)
            return 1
        print("null", file=replies, flush=True)
    viewport.hide()
    return 0


def _write_sheet(model, path, sheet_index, frame_index, name, language, mode, *, native=None):
    from PySide6.QtCore import QRect, QSize, Qt
    from PySide6.QtGui import QFontDatabase, QGuiApplication, QImage, QPainter, QPdfWriter
    from core import _native, i18n
    from core.scene import Scene
    from formats import igz

    _native.require()
    if native is not None:
        from core.camera import OrbitCamera
        from core.history import History
        app, viewport = native
        scene = Scene()
    elif mode == "raster":
        app, viewport = _native_viewport()
        scene = viewport.scene
    else:
        app = QGuiApplication.instance() or QGuiApplication([])
        viewport = None
        scene = Scene()
    if native is None:
        for font in ("Inter-Regular.ttf", "SourceHanSansCN-Regular.otf"):
            QFontDatabase.addApplicationFont(str(ROOT / "resources" / "fonts" / font))
    i18n.set_language(language)
    igz.load_into(scene, model, embedded_only=True)
    if native is not None:
        # Reuse only GL resources. The new snapshot can have the same object
        # ids and version as the last one but completely different geometry.
        viewport.reset_tiles()
        viewport.camera = OrbitCamera()
        viewport.set_document(scene, History(scene))
    if isinstance(sheet_index, list):
        _write_pdf_set(scene, name, path, sheet_index, viewport)
        if viewport is not None and native is None:
            viewport.hide()
        app.processEvents()
        return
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

    _prepare_sheet(renderer, comp, scene, viewport, 120 if extension == "png" else 254)

    width, height = comp.page_size_mm()
    pixels_per_mm = 10.0  # 254 integer dpi gives exact ISO paper dimensions.
    if extension == "pdf":
        target = QPdfWriter(str(path))
        _pdf_page(target, comp)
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
        _paint_export(painter, renderer, comp, pixels_per_mm)
    finally:
        painter.end()
    if extension == "png" and not target.save(str(path), "PNG"):
        raise ValueError("Could not write the sheet preview.")
    del target
    if viewport is not None and native is None:
        viewport.hide()
    app.processEvents()


def _prepare_sheet(renderer, comp, scene, viewport, dpi):
    for frame in comp.frames:
        if frame.hidden or renderer.missing_scene(frame) is not None:
            continue
        if frame_problem(frame, scene) == "raster":
            if viewport is None:
                raise ValueError("This frame needs the Windows raster sheet renderer.")
            renderer._render_dpi = dpi
            rendered = renderer.render_frame(frame)
            if rendered is None or rendered.isNull():
                raise ValueError("A raster view could not be rendered.")
        else:
            renderer.compute_hlr(frame)
            renderer.annot_cache[id(frame)] = renderer.compute_annotations(frame)

def _pdf_page(target, comp):
    from PySide6.QtCore import QMarginsF
    from PySide6.QtGui import QPageLayout, QPageSize
    target.setPageSize(QPageSize(getattr(QPageSize.PageSizeId, comp.paper)))
    target.setPageOrientation(QPageLayout.Orientation.Landscape if comp.landscape
                              else QPageLayout.Orientation.Portrait)
    target.setPageMargins(QMarginsF(), QPageLayout.Unit.Millimeter)


def _paint_export(painter, renderer, comp, pixels_per_mm):
    from PySide6.QtCore import QRectF, Qt
    from PySide6.QtGui import QPainter
    if not painter.isActive():
        raise ValueError("Could not open the sheet drawing surface.")
    width, height = comp.page_size_mm()
    painter.save()
    try:
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        painter.scale(pixels_per_mm, pixels_per_mm)
        painter.fillRect(QRectF(0, 0, width, height), Qt.GlobalColor.white)
        renderer._paint_sheet(painter, comp)
    finally:
        painter.restore()


def _write_pdf_set(scene, name, path, indices, viewport):
    from PySide6.QtGui import QPdfWriter
    writer = QPdfWriter(str(path))
    writer.setResolution(254)
    _paint_set(writer, scene, name, indices, viewport, 254)


def _paint_set(device, scene, name, indices, viewport, dpi):
    from PySide6.QtGui import QPainter
    sheets = [scene.compositions[index] for index in indices]
    _pdf_page(device, sheets[0])
    painter = QPainter(device)
    try:
        for index, sheet in enumerate(sheets):
            if index:
                _pdf_page(device, sheet)
                if not device.newPage():
                    raise ValueError("Could not add a page to the sheet set.")
            renderer = _renderer(scene, name, sheet, viewport)
            _prepare_sheet(renderer, sheet, scene, viewport, dpi)
            _paint_export(painter, renderer, sheet, dpi / 25.4)
    finally:
        painter.end()


def _system_print(model, indices, name, language, raster, owner):
    from PySide6.QtCore import Qt
    from PySide6.QtGui import QFontDatabase, QWindow
    from PySide6.QtPrintSupport import QPrintDialog, QPrinter
    from PySide6.QtWidgets import QApplication
    from core import _native, i18n
    from core.scene import Scene
    from formats import igz

    _native.require()
    if raster:
        app, viewport = _native_viewport()
        scene = viewport.scene
    else:
        app, viewport = QApplication([]), None
        scene = Scene()
    i18n.set_language(language)
    for font in ("Inter-Regular.ttf", "SourceHanSansCN-Regular.otf"):
        QFontDatabase.addApplicationFont(str(ROOT / "resources" / "fonts" / font))
    igz.load_into(scene, model, embedded_only=True)
    printer = QPrinter(QPrinter.PrinterMode.HighResolution)
    printer.setFullPage(True)
    printer.setDocName(Path(name).stem)
    _pdf_page(printer, scene.compositions[indices[0]])
    dialog = QPrintDialog(printer)
    dialog.setWindowTitle(i18n.tr("Print all…"))
    dialog.setMinMax(1, len(indices))
    parent = QWindow.fromWinId(owner)
    if parent is None:
        raise ValueError("The workbench window closed before printing.")
    dialog.winId()
    dialog.windowHandle().setTransientParent(parent)
    dialog.setWindowModality(Qt.WindowModality.WindowModal)
    if not dialog.exec():
        return 2
    if printer.printRange() == QPrinter.PrintRange.PageRange:
        indices = indices[max(printer.fromPage(), 1) - 1:printer.toPage()]
    if not indices:
        return 2
    _paint_set(printer, scene, name, indices, viewport, printer.resolution() or 254)
    if viewport is not None:
        viewport.hide()
    app.processEvents()
    return 0


def main():
    if sys.argv[1:] == ["--raster-worker"]:
        return _raster_loop()
    if len(sys.argv) == 8 and sys.argv[1] == "--system-print":
        _, model, ids, name, language, mode, owner = sys.argv[1:]
        try:
            return _system_print(Path(model), [int(index) for index in ids.split(",")],
                                 name, language, mode == "raster", int(owner))
        except ValueError as error:
            print(error)
            return 1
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
    parser.add_argument("sheet")
    parser.add_argument("frame", type=int)
    parser.add_argument("name")
    parser.add_argument("language")
    parser.add_argument("mode", choices=("vector", "raster"))
    args = parser.parse_args()
    try:
        sheets = [int(value) for value in args.sheet.split(",")]
        sheet = sheets if len(sheets) > 1 else sheets[0]
        _write_sheet(args.model, args.output, sheet, args.frame, args.name, args.language, args.mode)
    except ValueError as error:
        print(error)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
