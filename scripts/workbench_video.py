# SPDX-License-Identifier: GPL-3.0-or-later
"""Write workbench viewport frames with FORMO's existing Matroska encoder."""
from __future__ import annotations

import json
import os
import struct
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from functools import lru_cache
from pathlib import Path

from core.scene_animation import VIDEO_FPS
from views.video_export import MkvWriter, TIMEOUT, VideoError


MAX_VIDEO_PIXELS = 3840 * 2160
MAX_VIDEO_FRAME = MAX_VIDEO_PIXELS * 4 + 1024 * 1024
MAX_VIDEO_FRAMES = 36_000
IDLE_TIMEOUT = 120
REPLY_TIMEOUT = TIMEOUT + 3
ROOT = Path(__file__).resolve().parents[1]
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
MATROSKA_SIGNATURE = b"\x1aE\xdf\xa3"


def _encoder_command(*args):
    return [sys.executable, "-m", "scripts.workbench_video", *map(str, args)]


def _encoder_options():
    return dict(cwd=ROOT, env={**os.environ, "QT_QPA_PLATFORM": "offscreen"},
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))


@lru_cache(maxsize=1)
def video_available() -> bool:
    try:
        probe = subprocess.run(_encoder_command("--probe"), **_encoder_options(),
                               stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                               stderr=subprocess.DEVNULL, timeout=8, check=False)
    except (OSError, subprocess.TimeoutExpired):
        return False
    return probe.returncode == 0


def _settings(data) -> tuple[int, int, int, int]:
    if not isinstance(data, dict):
        raise ValueError("Expected video export settings.")
    width, height, fps, frames = (data.get(key) for key in ("width", "height", "fps", "frames"))
    if (any(type(side) is not int or not 2 <= side <= 4096 or side % 2
            for side in (width, height)) or width * height > MAX_VIDEO_PIXELS):
        raise ValueError("Video dimensions must be even and within the 4K pixel limit.")
    if type(fps) is not int or fps not in VIDEO_FPS:
        raise ValueError("Choose a supported video frame rate (24, 25, 30 or 60 fps).")
    if type(frames) is not int or not 1 <= frames <= MAX_VIDEO_FRAMES:
        raise ValueError(f"A video must contain 1–{MAX_VIDEO_FRAMES} frames.")
    return width, height, fps, frames


class VideoExport:
    """One Qt encoder process, with acknowledged writes and bounded pipe I/O."""

    def __init__(self, data):
        width, height, fps, self.frames = _settings(data)
        self.written = 0
        self.touched = time.monotonic()
        self.folder = tempfile.TemporaryDirectory(prefix="formo-workbench-video-")
        self.path = Path(self.folder.name) / "scenes.mkv"
        self.pipe = ThreadPoolExecutor(max_workers=1)
        self.process = None
        self.pending = None
        try:
            self.process = subprocess.Popen(_encoder_command(self.path, width, height, fps),
                                            **_encoder_options(), stdin=subprocess.PIPE,
                                            stdout=subprocess.PIPE)
            self._exchange(None)
        except BaseException:
            self.close()
            raise

    def _pipe_exchange(self, frame: bytes | None):
        if frame is not None:
            self.process.stdin.write(struct.pack(">I", len(frame)))
            self.process.stdin.write(frame)
            self.process.stdin.flush()
        reply = self.process.stdout.readline(4096)
        if not reply:
            raise VideoError("The video encoder exited unexpectedly.")
        error = json.loads(reply)
        if error:
            raise VideoError(error)

    def _exchange(self, frame: bytes | None):
        self.pending = self.pipe.submit(self._pipe_exchange, frame)
        try:
            self.pending.result(REPLY_TIMEOUT)
        except TimeoutError as exc:
            raise VideoError("The video encoder did not answer.") from exc
        except (OSError, ValueError) as exc:
            raise VideoError("Could not communicate with the video encoder.") from exc
        self.touched = time.monotonic()

    def write(self, frame: bytes):
        if self.written >= self.frames:
            raise ValueError("All video frames have already arrived.")
        if not frame.startswith(PNG_SIGNATURE):
            raise VideoError("A video frame must be PNG.")
        self._exchange(frame)
        self.written += 1

    def finish(self) -> Path:
        if self.written != self.frames:
            raise ValueError(f"Received {self.written} of {self.frames} video frames.")
        self._exchange(b"")
        return self.path

    def close(self):
        if self.process is not None:
            if self.pending is None or self.pending.done():
                # EOF lets Qt flush and release the file handle before Windows cleanup.
                try:
                    self.process.stdin.close()
                    self.process.wait(timeout=3)
                except (OSError, subprocess.TimeoutExpired):
                    pass
            if self.process.poll() is None:
                self.process.kill()
                self.process.wait()
        self.pipe.shutdown()
        if self.process is not None:
            try:
                self.process.stdin.close()
            except OSError:
                pass
            self.process.stdout.close()
        self.folder.cleanup()


class VideoExports:
    """Share the codec resource among local sessions and reap abandoned jobs."""

    def __init__(self):
        self.active: tuple[str, VideoExport] | None = None

    def start(self, session: str, data):
        if self.active is not None:
            raise ValueError("A video export is already running.")
        if not video_available():
            raise ValueError("The Matroska video encoder is unavailable.")
        self.active = (session, VideoExport(data))

    def get(self, session: str) -> VideoExport:
        if self.active is None or self.active[0] != session:
            raise ValueError("Start a video export first.")
        return self.active[1]

    def cancel(self, session: str):
        if self.active is not None and self.active[0] == session:
            self.close()

    def reap(self):
        if self.active is not None and time.monotonic() - self.active[1].touched > IDLE_TIMEOUT:
            self.close()

    def close(self):
        if self.active is not None:
            _, export = self.active
            self.active = None
            export.close()


def _reply(error=None):
    print(json.dumps(error), flush=True)


def _worker(args) -> int:
    from PySide6.QtCore import QByteArray, QBuffer, QIODevice
    from PySide6.QtGui import QImageReader
    from PySide6.QtMultimedia import QMediaFormat, QVideoFrameInput  # noqa: F401
    from PySide6.QtWidgets import QApplication

    app = QApplication([])
    if args == ["--probe"]:
        media = QMediaFormat(QMediaFormat.Matroska)
        media.setVideoCodec(QMediaFormat.VideoCodec.MPEG4)
        return 0 if media.isSupported(QMediaFormat.Encode) else 1

    path, width, height, fps = args
    path = Path(path)
    width, height, fps = int(width), int(height), int(fps)
    writer = None
    finished = False
    try:
        writer = MkvWriter(path, width, height, fps)
        _reply()
        stream = sys.stdin.buffer
        while header := stream.read(4):
            length, = struct.unpack(">I", header)
            if not length:
                writer.close()
                with path.open("rb") as video:
                    if video.read(4) != MATROSKA_SIGNATURE:
                        raise VideoError("The encoder did not create a Matroska video.")
                finished = True
                _reply()
                return 0
            if length > MAX_VIDEO_FRAME:
                raise VideoError("The video frame is too large.")
            frame = stream.read(length)
            if len(frame) != length:
                raise VideoError("The video frame ended early.")
            frame_data = QByteArray(frame)
            device = QBuffer(frame_data)
            device.open(QIODevice.ReadOnly)
            reader = QImageReader(device, b"png")
            size = reader.size()
            if size.width() != width or size.height() != height:
                raise VideoError("The video frame dimensions do not match the export settings.")
            image = reader.read()
            if image.isNull():
                raise VideoError("The video frame could not be decoded.")
            writer.write(image)
            _reply()
    except VideoError as exc:
        _reply(str(exc))
    except OSError:
        _reply("The video encoder could not read or write its data.")
    finally:
        if writer is not None and not finished:
            writer.discard()
        del writer
        app.quit()
    return 1


if __name__ == "__main__":
    sys.exit(_worker(sys.argv[1:]))
