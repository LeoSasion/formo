# SPDX-License-Identifier: GPL-3.0-or-later
"""Offline desktop rendering via the same Blender job as the Qt extension."""

from collections import deque
from pathlib import Path
import struct
import subprocess
from tempfile import TemporaryDirectory
from threading import Lock, Thread

from PySide6.QtCore import QBuffer, QIODevice, Qt
from PySide6.QtGui import QImage, QVector3D

from core import render_blender as blender
from core.camera import OrbitCamera
from core.history import SetPluginDataCommand
from scripts.workbench_exchange import scoped_scene

PLUGIN_KEY = "render_blender"
PNG_HEADER = b"\x89PNG\r\n\x1a\n"


def lighting(scene):
    raw = (scene.plugin_data or {}).get(PLUGIN_KEY)
    raw = raw if isinstance(raw, dict) else {}
    ambience = raw.get("ambience", "day")
    try:
        sun = max(0.1, min(2.0, float(raw.get("sun_scale", 1.0))))
    except (TypeError, ValueError):
        sun = 1.0
    return {"ambience": ambience if ambience in blender.AMBIENCES else "day",
            "sun_scale": sun, "lights": blender.clean_lights(raw.get("lights"))}


def set_lighting(doc, args):
    current = lighting(doc.scene)
    changed = {**current}
    if "ambience" in args:
        ambience = args["ambience"]
        if ambience not in blender.AMBIENCES:
            raise ValueError("Choose a Blender lighting environment.")
        changed["ambience"] = ambience
    if "sun_scale" in args:
        power = args["sun_scale"]
        if type(power) not in (float, int) or not 0.1 <= power <= 2.0:
            raise ValueError("Choose a sun strength between 0.1 and 2.0.")
        changed["sun_scale"] = power
    if "light" in args:
        index, on = args["light"], args.get("on")
        if type(index) is not int or type(on) is not bool or not 0 <= index < len(current["lights"]):
            raise ValueError("Choose a light and a visibility state.")
        changed["lights"] = [dict(light) for light in current["lights"]]
        changed["lights"][index]["on"] = on
    if changed != current:
        doc._execute(SetPluginDataCommand(PLUGIN_KEY, changed))


def _found(settings):
    if blender.in_snap():
        return None
    return blender.find_blender(settings.value(blender.SETTINGS_KEY, "", type=str))


def _number(value, default, low, high):
    try:
        number = int(value)
    except (ValueError, TypeError, OverflowError):
        return default
    return max(low, min(high, number))


def config(doc, settings):
    renderer = _found(settings)
    engine = settings.value("render/engine", "eevee", type=str)
    return {
        "renderer": renderer.where if renderer else None,
        "available": renderer is not None and blender.render_script().is_file(),
        "engine": engine if engine in blender.ENGINES else "eevee",
        "quality": _number(settings.value("render/quality", 1), 1, 0, 2),
        "width": _number(settings.value("render/width", 1920), 1920, 64, 4096),
        "ground": settings.value("render/ground", True, type=bool),
        "keep_blend": settings.value("render/blend", False, type=bool),
        **lighting(doc.scene),
    }


def configure_path(doc, args, settings):
    if not isinstance(args, dict) or not isinstance(args.get("path"), str):
        raise ValueError("Choose the installed Blender executable.")
    raw = args["path"].strip()
    if raw:
        path = Path(blender.app_bundle_executable(raw))
        if not path.is_absolute() or not path.is_file() or not path.stem.lower().startswith("blender"):
            raise ValueError("Choose the installed Blender executable.")
        settings.setValue(blender.SETTINGS_KEY, str(path.resolve()))
    else:
        settings.remove(blender.SETTINGS_KEY)
    settings.sync()
    return config(doc, settings)


def _camera(pose, width, height):
    camera = OrbitCamera()
    camera.target = QVector3D(*pose["target"])
    for key in ("distance", "yaw", "pitch", "fov_deg", "perspective"):
        setattr(camera, key, pose[key])
    camera.two_point = pose.get("two_point", False)
    camera.apply_lens(pose)
    camera.set_aspect(width, height)
    return camera


def _choices(args):
    engine, quality = args.get("engine"), args.get("quality")
    width, height = args.get("width"), args.get("height")
    ground, keep_blend = args.get("ground"), args.get("keep_blend")
    if (engine not in blender.ENGINES or type(quality) is not int or not 0 <= quality <= 2
            or any(type(size) is not int or not 64 <= size <= 4096 for size in (width, height))
            or width * height > 8_388_608 or type(ground) is not bool or type(keep_blend) is not bool):
        raise ValueError("Choose supported Blender settings and image dimensions.")
    return dict(engine=engine, quality=quality, width=width, height=height,
                ground=ground, keep_blend=keep_blend)


class Render:
    def __init__(self, document, folder, argv, choices):
        self.document = document
        self.folder = folder
        self.work = Path(folder.name)
        self.choices = choices
        self._lock = Lock()
        self._state = "rendering"
        self._progress = None
        self._tail = deque(maxlen=12)
        self._process = subprocess.Popen(
            argv, cwd=self.work, env=blender.clean_env(), stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, text=True,
            encoding="utf-8", errors="replace",
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        self._worker = Thread(target=self._watch, name="formo-blender-render", daemon=True)
        self._worker.start()

    def _watch(self):
        try:
            with self._process.stdout as output:
                for line in output:
                    progress = blender.progress_of(line)
                    with self._lock:
                        if line.strip():
                            self._tail.append(line.rstrip()[-400:])
                        if progress is not None:
                            self._progress = max(self._progress or 0.0, progress)
        finally:
            code = self._process.wait()
            image = self.work / "render.png"
            with self._lock:
                if self._state == "cancelled":
                    return
                try:
                    with image.open("rb") as file:
                        header = file.read(24)
                    size = struct.unpack(">II", header[16:24]) if header[:8] == PNG_HEADER else ()
                except (OSError, struct.error):
                    size = ()
                if code == 0 and size == (self.choices["width"], self.choices["height"]):
                    self._state, self._progress = "complete", 1.0
                else:
                    self._state = "failed"

    def status(self):
        with self._lock:
            state, progress = self._state, self._progress
            detail = "\n".join(self._tail) if state == "failed" else None
        return {"state": state, "progress": progress, "error": detail,
                "blend": state == "complete" and (self.work / "render.blend").is_file()}

    def cancel(self):
        with self._lock:
            if self._state == "rendering":
                self._state = "cancelled"
        if self._process.poll() is None:
            self._process.kill()

    def close(self):
        try:
            self.cancel()
            self._worker.join(timeout=5)
        finally:
            self.folder.cleanup()

    def output(self, kind):
        if self.status()["state"] != "complete":
            raise ValueError("There is no completed Blender render.")
        if kind == "blend":
            artifact = self.work / "render.blend"
            if not artifact.is_file():
                raise ValueError("This render did not keep a Blender project.")
            return "application/octet-stream", artifact.read_bytes()
        image = self.work / "render.png"
        if kind != "preview":
            return "image/png", image.read_bytes()
        pixels = QImage(str(image)).scaled(1200, 800, Qt.KeepAspectRatio, Qt.SmoothTransformation)
        output = QBuffer()
        output.open(QIODevice.WriteOnly)
        if not pixels.save(output, "PNG"):
            raise ValueError("The Blender preview could not be read.")
        return "image/png", bytes(output.data())


class Renders:
    def __init__(self):
        self._jobs = {}

    def get(self, session, doc):
        render = self._jobs.get(session)
        if render is not None and render.document != doc.scene.document_id:
            self.remove(session)
            return None
        return render

    def start(self, session, doc, args, settings, camera_home):
        if not isinstance(args, dict):
            raise ValueError("Choose Blender render settings.")
        running = self.get(session, doc)
        if running and running.status()["state"] == "rendering":
            raise ValueError("A Blender render is already running.")
        pose = camera_home(args.get("camera"))
        if pose is None:
            raise ValueError("There is no camera to render.")
        choices = _choices(args)
        found = _found(settings)
        if found is None or not blender.render_script().is_file():
            raise ValueError("Blender was not found. Choose its executable to render.")
        root = blender.work_base()
        root.mkdir(parents=True, exist_ok=True)
        folder = TemporaryDirectory(prefix="workbench-", dir=root)
        try:
            job = blender.write_job(scoped_scene(doc, None), _camera(pose, choices["width"], choices["height"]),
                                    Path(folder.name), **choices, **lighting(doc.scene))
            render = Render(doc.scene.document_id, folder, blender.command(found, job), choices)
        except BaseException:
            folder.cleanup()
            raise
        self.remove(session)
        self._jobs[session] = render
        for name in ("engine", "quality", "width", "ground"):
            settings.setValue("render/" + name, choices[name])
        settings.setValue("render/blend", choices["keep_blend"])
        settings.sync()
        return render.status()

    def remove(self, session):
        render = self._jobs.pop(session, None)
        if render is not None:
            render.close()

    def close(self):
        for session in list(self._jobs):
            self.remove(session)
