# SPDX-License-Identifier: GPL-3.0-or-later
"""Check which contexts compile shaders and which leave the viewport empty."""
from __future__ import annotations

import pytest

pytest.importorskip("PySide6")

import core.glinfo
from core.glinfo import GL_RENDERER, GL_VENDOR, GL_VERSION
from PySide6.QtCore import Qt

from views.viewport import GL_COLOR_BUFFER_BIT, GL_DEPTH_BUFFER_BIT, Viewport
from views.viewport import gl_setup


class _FakeGL:
    def __init__(self, version):
        self.strings = {GL_VENDOR: "Mesa", GL_RENDERER: "llvmpipe",
                        GL_VERSION: version}
        self.calls: list = []

    def initializeOpenGLFunctions(self):
        pass

    def glGetString(self, enum):
        return self.strings[enum]

    def __getattr__(self, name):
        return lambda *args: self.calls.append((name, args))


class _Compiled(Exception):
    pass


class _Signal:
    def __init__(self):
        self.sent: list = []

    def emit(self, value):
        self.sent.append(value)

    def connect(self, slot):
        self.sent.append(slot)


class _Context:
    def __init__(self):
        self.aboutToBeDestroyed = _Signal()


class _Viewport:
    """Just what initializeGL, resizeGL and paintGL touch."""

    def __init__(self):
        self._gl = None
        self._program = None
        self.glReady = _Signal()
        self.gl_context = _Context()
        self.attributes: dict = {}

    def setAttribute(self, attr, on=True):
        self.attributes[attr] = on

    def context(self):
        return self.gl_context

    def _forget_context_objects(self):
        pass

    def release_gl_textures(self):
        pass

    def _compile_program(self):
        raise _Compiled

    def _sync_axes(self):
        pass

    def _sync_projection(self):
        pass

    def _schedule_preview_check(self, delay_ms=1500):
        pass

    def _note_camera(self):
        pass


@pytest.fixture
def viewport(monkeypatch):
    monkeypatch.setattr(core.glinfo, "write_gl_report", lambda info: None)
    return _Viewport()


def _initialize(viewport, monkeypatch, version):
    fake = _FakeGL(version)
    monkeypatch.setattr(gl_setup, "QOpenGLFunctions", lambda context: fake)
    Viewport.initializeGL(viewport)
    return fake


def test_gl_2_1_compiles_nothing_and_only_clears(viewport, monkeypatch):
    fake = _initialize(viewport, monkeypatch, "2.1 Mesa 11.2.2")
    assert viewport._program is None
    assert viewport.glReady.sent[0]["supported"] is False
    assert viewport.glReady.sent[0]["version"] == "2.1 Mesa 11.2.2"
    # Nothing to free at teardown, so nothing runs on the dying context.
    assert viewport.gl_context.aboutToBeDestroyed.sent == []
    # paintGL still clears every pixel opaque, so the view is opaque too.
    assert viewport.attributes.get(Qt.WA_OpaquePaintEvent) is True

    fake.calls.clear()
    Viewport.resizeGL(viewport, 800, 600)        # would make the scene FBO
    Viewport.paintGL(viewport)
    assert fake.calls == [("glClear", (GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT,))]


@pytest.mark.parametrize("version,compatible", [
    ("3.0 Mesa 11.2.2", True),
    ("4.6.0 NVIDIA 552.44", False),
])
def test_supported_context_compiles_shaders(viewport, monkeypatch, version, compatible):
    with pytest.raises(_Compiled):
        _initialize(viewport, monkeypatch, version)
    assert viewport.glReady.sent[0]["supported"] is True
    assert viewport._gl_compat is compatible
    # Opaque before the shaders: the window never paints under the view.
    assert viewport.attributes.get(Qt.WA_OpaquePaintEvent) is True


def test_gl_3_0_skips_ambient_occlusion_even_when_requested(viewport, monkeypatch):
    from views.viewport import GL_STENCIL_TEST

    monkeypatch.setenv("INGETRAZO_AO", "1")
    viewport._gl_compat = True
    viewport._gl = _FakeGL("3.0 Mesa 11.2.2")

    Viewport._apply_ambient_occlusion(viewport, 800, 600, "shaded")

    assert viewport._gl.calls == [
        ("glDisable", (GL_STENCIL_TEST,)), ("glStencilMask", (0xFF,))]


def test_the_error_names_renderer_and_version_once(monkeypatch):
    from views import main_window
    shown: list = []
    monkeypatch.setattr(main_window.QMessageBox, "critical",
                        lambda parent, title, text: shown.append(text))

    class _Window:
        pass

    window = _Window()
    info = {"version": "2.1 Mesa 11.2.2",
            "renderer": "Gallium 0.4 on llvmpipe (LLVM 3.6, 256 bits)"}
    main_window.MainWindow._warn_gl_unsupported(window, info)
    main_window.MainWindow._warn_gl_unsupported(window, info)
    assert len(shown) == 1
    assert "OpenGL 2.1 Mesa 11.2.2" in shown[0]
    assert "llvmpipe" in shown[0]


def test_the_error_reports_when_no_context_was_created(monkeypatch):
    from views import main_window
    shown = []
    monkeypatch.setattr(main_window.QMessageBox, "critical",
                        lambda parent, title, text: shown.append(text))

    class _Window:
        pass

    main_window.MainWindow._warn_gl_unsupported(_Window(), {})
    assert len(shown) == 1
    assert "could not create a desktop OpenGL 3.0 context" in shown[0]
