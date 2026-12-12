# SPDX-License-Identifier: GPL-3.0-or-later
"""Prepare and apply the Qt model imports for a workbench session."""
from collections import defaultdict
import json
import ntpath
import posixpath
from pathlib import Path, PurePosixPath, PureWindowsPath
from tempfile import TemporaryDirectory
from time import monotonic
from uuid import uuid4

from PySide6.QtCore import QSettings

from core.history import SnapshotImport
from core.texture import cache_image, is_image_file
from formats import dxf_in, glb, obj, stl


MAX_BUNDLE = 128 * 1024 * 1024
MAX_HEADER = 64 * 1024
IMAGE_TYPES = {".png", ".jpg", ".jpeg", ".bmp", ".gif", ".tif", ".tiff", ".webp", ".tga"}
FORMATS = {"obj": {".obj", ".mtl", *IMAGE_TYPES}, "dxf": {".dxf"},
           "stl": {".stl"}, "glb": {".glb"}}
DESKTOP_FORMATS = {"stl", "glb"}
STL_MODES = ("none", "principal", "all")
SCALE_UNITS = {scale: unit for unit, scale in obj.OBJ_UNITS.items()}
DEFAULTS = {"obj_unit": "m", "dxf_unit": "mm", "dxf_make_faces": False}
_reserved_name = getattr(ntpath, "isreserved", lambda name: PureWindowsPath(name).is_reserved())


def preferences(store):
    settings = {key: store.value("import/" + key, default, type=type(default))
                for key, default in DEFAULTS.items()}
    for key in ("obj_unit", "dxf_unit"):
        if settings[key] not in obj.OBJ_UNITS:
            settings[key] = DEFAULTS[key]
    return settings


def save_preferences(store, values):
    if not isinstance(values, dict) or not values or not values.keys() <= DEFAULTS.keys():
        raise ValueError("Choose valid import preferences.")
    for key, value in values.items():
        if (type(value) is not type(DEFAULTS[key])
                or isinstance(value, str) and value not in obj.OBJ_UNITS):
            raise ValueError("Choose a supported import unit.")
    for key, value in values.items():
        store.setValue("import/" + key, value)
    store.sync()
    if store.status() != QSettings.Status.NoError:
        raise ValueError("Could not save import preferences.")
    return preferences(store)


def _logical_name(value):
    if not isinstance(value, str) or not value or len(value) > 512:
        raise ValueError("Invalid import filename.")
    pieces = value.replace("\\", "/").split("/")
    for name in pieces:
        if (not name or name in (".", "..") or name[-1] in " ."
                or any(ord(c) < 32 or c in '<>:"|?*' for c in name)
                or _reserved_name(name)):
            raise ValueError("Choose files with ordinary relative names.")
    return "/".join(pieces)


def _bundle(data, kind, *, supplement=False):
    header = int.from_bytes(data[:4], "little")
    if not 0 < header <= MAX_HEADER or header + 4 > len(data):
        raise ValueError("Invalid import file list.")
    rows = json.loads(data[4:4 + header])
    if not isinstance(rows, list) or not 1 <= len(rows) <= 256:
        raise ValueError("Choose one model and up to 255 supporting files.")
    start = 4 + header
    names = set()
    models = 0
    files = []
    for row in rows:
        if not isinstance(row, dict):
            raise ValueError("Invalid import file list.")
        name = _logical_name(row.get("name"))
        size = row.get("size")
        ext = Path(name).suffix.lower()
        if (ext not in FORMATS[kind] or name.casefold() in names or type(size) is not int
                or size < 0 or start + size > len(data)):
            raise ValueError("Choose one model and its unique supporting files.")
        names.add(name.casefold())
        models += ext == "." + kind
        files.append((name, memoryview(data)[start:start + size]))
        start += size
    if models != (0 if supplement else 1) or start != len(data):
        raise ValueError("Choose exactly one model file.")
    return files


class PendingImport:
    def __init__(self, kind, data, store):
        if kind not in FORMATS:
            raise ValueError("Choose a supported model format.")
        self.kind = kind
        self.id = uuid4().hex
        self._deadline = monotonic() + 1800
        self._temp = TemporaryDirectory(prefix="formo-import-")
        self._files = {}
        self._names = {}
        self._basenames = defaultdict(list)
        self._textures = {}
        self._references = {}
        self._file_bytes = 0
        try:
            self._add_files(_bundle(data, kind))
            options = preferences(store)
            if kind == "obj":
                guessed = obj.suggest_unit(self.path)
                reason = "geometry" if guessed != "m" else "preference"
                unit = guessed if reason == "geometry" else options["obj_unit"]
            elif kind == "dxf":
                try:
                    self.drawing = dxf_in.open_document(self.path)
                    suggested, _ = dxf_in.suggest_unit_scale(self.drawing)
                    declared, _ = dxf_in.read_unit_scale(self.drawing)
                except Exception as exc:
                    raise ValueError(f"Could not read {self.path.name}: {exc}") from exc
                unit = SCALE_UNITS.get(suggested, options["dxf_unit"])
                reason = ("preference" if suggested not in SCALE_UNITS else
                          "header" if suggested == declared else "geometry")
            elif kind == "stl":
                unit = store.value("import/stl_unit", "mm", type=str)
                unit = unit if unit in stl.STL_UNITS else "mm"
                reason = "preference"
            else:
                unit, reason = "m", "header"
            self._info = {"id": self.id, "name": self.path.name, "unit": unit, "reason": reason,
                          "make_faces": kind == "dxf" and options["dxf_make_faces"]}
            if kind == "stl":
                mode = store.value("import/stl_simplify_mode", "principal", type=str)
                self._info["simplify_mode"] = mode if mode in STL_MODES else "principal"
        except BaseException:
            self.close()
            raise

    def close(self):
        self._temp.cleanup()

    def expired(self):
        return monotonic() >= self._deadline

    def _add_files(self, files):
        total = self._file_bytes + sum(len(contents) for _, contents in files)
        if (total > MAX_BUNDLE or len(self._files) + len(files) > 256
                or any(name.casefold() in self._files for name, _ in files)):
            raise ValueError("The selected files exceed the size limit or repeat a filename.")
        root = Path(self._temp.name)
        for name, contents in files:
            path = root / str(len(self._files)) / PurePosixPath(name).name
            path.parent.mkdir()
            path.write_bytes(contents)
            self._files[name.casefold()] = path
            self._names[path] = name
            self._basenames[path.name.casefold()].append(path)
            if path.suffix.lower() == "." + self.kind:
                self.path = path
        self._file_bytes = total

    def add_companions(self, data):
        self._add_files(_bundle(data, "obj", supplement=True))

    def info(self, discover=False):
        if self.kind != "obj" or not discover:
            return self._info
        missing = {}

        def visit(owner, reference, kind):
            chosen = self._selected_asset(owner, reference, kind)
            if chosen is None and len(missing) < 256 and len(reference) <= 512:
                actual = self._names[owner]
                missing[actual, reference] = {"owner": actual, "reference": reference, "kind": kind}
            return chosen

        obj.visit_sidecars(self.path, visit, self._sidecar_lines)
        return {**self._info, "companions": list(missing.values())}

    def _sidecar_lines(self, path, tag):
        key = (path, tag)
        if key not in self._references:
            self._references[key] = obj.sidecar_lines(path, tag)
        return self._references[key]

    def _selected_asset(self, owner, reference, kind):
        """Resolve exclusively from this picker selection, even for foreign paths."""
        ref = reference.replace("\\", "/")
        parent = posixpath.dirname(self._names[owner])
        logical = posixpath.normpath(posixpath.join(parent, ref))
        suffixes = {".mtl"} if kind == "mtl" else IMAGE_TYPES
        if PurePosixPath(ref).suffix.lower() not in suffixes:
            return None
        path = self._files.get(logical.casefold())
        if path is None:
            candidates = self._basenames.get(PurePosixPath(ref).name.casefold(), ())
            if len(candidates) != 1:
                return None
            path = candidates[0]
        return path

    def asset(self, owner, reference, kind):
        path = self._selected_asset(owner, reference, kind)
        if path is None or kind == "mtl":
            return path
        if path not in self._textures:
            self._textures[path] = (cache_image(path.read_bytes(), path.name, "imports")
                                    if is_image_file(path) else None)
        return self._textures[path]

    def apply(self, document, args, store):
        if not isinstance(args, dict):
            raise ValueError("Choose an import unit.")
        unit, make_faces = args.get("unit"), args.get("make_faces", False)
        if not isinstance(unit, str) or unit not in obj.OBJ_UNITS or type(make_faces) is not bool:
            raise ValueError("Choose a supported import unit.")
        simplify = args.get("simplify_mode", "principal")
        if self.kind == "stl":
            if not isinstance(simplify, str) or simplify not in STL_MODES:
                raise ValueError("Choose a supported STL simplification mode.")
            store.setValue("import/stl_unit", unit)
            store.setValue("import/stl_simplify_mode", simplify)
            store.sync()
            if store.status() != QSettings.Status.NoError:
                raise ValueError("Could not save STL import preferences.")
        elif self.kind in {"obj", "dxf"}:
            settings = {self.kind + "_unit": unit}
            if self.kind == "dxf":
                settings["dxf_make_faces"] = make_faces
            save_preferences(store, settings)
        stats = {"name": self.path.name}
        failed = None

        def load(scene):
            nonlocal failed
            try:
                scale = obj.OBJ_UNITS[unit]
                if self.kind == "obj":
                    stats["offset"] = obj.load_obj(
                        scene, self.path, scale=scale, require_geometry=True,
                        resolve_asset=self.asset)
                elif self.kind == "dxf":
                    stats.update(dxf_in.load_dxf(scene, self.path, scale=scale,
                                                 doc=self.drawing, make_faces=make_faces))
                elif self.kind == "stl":
                    stats["offset"] = stl.load_stl(
                        scene, self.path, scale=stl.STL_UNITS[unit], simplify_mode=simplify)
                else:
                    stats["offset"] = glb.load_glb(scene, self.path, allow_external=False)
            except dxf_in.NothingToImport as exc:
                omitted = ", ".join(f"{kind} ×{count}" for kind, count in sorted(exc.skipped.items()))
                failed = f"{self.path.name}: {exc}" + (f". Skipped: {omitted}" if omitted else "")
                raise
            except Exception as exc:
                failed = f"{self.path.name}: {exc}"
                raise

        selection = set(document.scene.selection)
        try:
            document._execute(SnapshotImport(load))
        except ValueError as exc:
            document.scene.selection.update(selection)
            raise ValueError(failed or str(exc)) from exc
        return stats
