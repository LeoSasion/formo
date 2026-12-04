# SPDX-License-Identifier: GPL-3.0-or-later
"""Exercise the local workbench video protocol with the actual Qt encoder."""
import json
from threading import Thread
from urllib.error import HTTPError
from urllib.request import Request, urlopen

import pytest
from PySide6.QtCore import QBuffer, QEventLoop, QIODevice, QTimer, QUrl
from PySide6.QtGui import QColor, QImage

from scripts.formo_workbench import WorkbenchServer


SETTINGS = {"width": 64, "height": 48, "fps": 24, "frames": 12}


@pytest.fixture
def serve_video():
    with WorkbenchServer(0, None) as server:
        worker = Thread(target=server.serve_forever)
        worker.start()
        try:
            def request(route, data=None, media_type="application/json"):
                if isinstance(data, dict):
                    data = json.dumps(data).encode()
                query = Request(server.origin + route, data=data,
                                headers={"Content-Type": media_type})
                with urlopen(query, timeout=15) as response:
                    if response.headers.get_content_type() == "application/json":
                        return json.load(response)
                    return response.read()

            session = request("/api/session", {})["session"]
            route = f"/api/session/{session}"
            if not request(route + "/video-capability")["available"]:
                pytest.skip("The Qt Matroska encoder is unavailable")
            yield server, request, route
        finally:
            server.shutdown()
            worker.join()


def png(width=64, height=48, color="red"):
    image = QImage(width, height, QImage.Format_RGB32)
    image.fill(QColor(color))
    buffer = QBuffer()
    buffer.open(QIODevice.WriteOnly)
    assert image.save(buffer, "PNG")
    return bytes(buffer.data())


def test_workbench_video_reopens_with_dimensions_and_order(serve_video, tmp_path):
    from PySide6.QtMultimedia import QMediaPlayer, QVideoSink

    server, request, route = serve_video
    assert request(route + "/video-start", SETTINGS) == {}
    folder = server.video_exports.active[1].path.parent
    frames = [png(color="red")] * 6 + [png(color="blue")] * 6
    for frame in frames:
        assert request(route + "/video-frame", frame, "image/png") == {}
    video = request(route + "/video-finish", {})
    assert video.startswith(b"\x1aE\xdf\xa3")
    request(route)
    assert not folder.exists()
    path = tmp_path / "export.mkv"
    path.write_bytes(video)

    decoded = []
    loop = QEventLoop()
    player = QMediaPlayer()
    sink = QVideoSink()

    def receive(frame):
        if not frame.isValid():
            return
        image = frame.toImage()
        color = image.pixelColor(32, 24)
        decoded.append((image.width(), image.height(), color.red() > color.blue()))

    def on_status(status):
        if status in (QMediaPlayer.EndOfMedia, QMediaPlayer.InvalidMedia):
            loop.quit()

    player.setVideoSink(sink)
    sink.videoFrameChanged.connect(receive)
    player.mediaStatusChanged.connect(on_status)
    player.setSource(QUrl.fromLocalFile(str(path)))
    player.play()
    QTimer.singleShot(5000, loop.quit)
    loop.exec()
    assert player.mediaStatus() == QMediaPlayer.EndOfMedia, player.errorString()
    assert player.duration() == pytest.approx(500, abs=30)
    assert decoded == [(64, 48, True)] * 6 + [(64, 48, False)] * 6


def test_workbench_video_cancel_isolated_and_removes_temp_data(serve_video):
    server, request, route = serve_video
    other = "/api/session/" + request("/api/session", {})["session"]
    request(route + "/video-start", SETTINGS)
    folder = server.video_exports.active[1].path.parent
    with pytest.raises(HTTPError, match="400"):
        request(other + "/video-start", SETTINGS)
    with pytest.raises(HTTPError, match="400"):
        request(route + "/video-finish", {})
    assert request(other + "/video-cancel", {}) == {}
    assert request(route + "/video-frame", png(), "image/png") == {}
    assert request(route + "/video-cancel", {}) == {}
    assert not folder.exists()
    with pytest.raises(HTTPError, match="400"):
        request(route + "/video-finish", {})


def test_workbench_video_rejects_incorrect_frames_and_can_restart(serve_video):
    server, request, route = serve_video
    with pytest.raises(HTTPError, match="400"):
        request(route + "/video-start", {**SETTINGS, "width": 65})
    request(route + "/video-start", SETTINGS)
    folder = server.video_exports.active[1].path.parent
    with pytest.raises(HTTPError, match="400") as failure:
        request(route + "/video-frame", png(width=32), "image/png")
    assert "dimensions do not match" in json.load(failure.value)["error"]
    assert not folder.exists()
    assert request(route + "/video-start", SETTINGS) == {}
    assert request(route + "/video-cancel", {}) == {}
