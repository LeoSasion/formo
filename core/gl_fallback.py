# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Recover from a platform that cannot give us the OpenGL context we ask for.

Reported by e-mail on 2026-09-09 (Ubuntu 24.04, GNOME 46 on Wayland,
NVIDIA Quadro P600): every context creation failed with

    QEGLPlatformContext: Failed to create context: 3009

3009 is hex — ``EGL_BAD_MATCH``: that driver's EGL has no desktop-OpenGL
config to match the requested Core context. The same driver serves it
through GLX under X11, so the machine runs FORMO · 方墨 perfectly; it just
never got the chance, because nothing fell back. And because the request
is the *default* format, it poisons Qt's own backing store too
(``Failed to create QRhi for QBackingStoreRhiSupport``), so what the user
sees is not a broken viewport — it is an app that does not open.

``QT_QPA_PLATFORM="wayland;xcb"`` (what AppRun sets) does NOT cover this.
Qt walks that list while *loading the platform plugin*, and the Wayland
plugin loads fine; the failure comes one step later, at the first context.
By then the list is spent and there is no retry.

Try supported desktop OpenGL versions from newest to oldest. For each
version, try the normal surface format, then one without stencil and
multisampling. The viewport has its own depth/stencil framebuffer and
can use GLSL 1.30 down to OpenGL 3.0. If no format works under Wayland,
try starting again under X11.
"""
from __future__ import annotations

import contextlib
import os
import sys

#: Marks the re-exec'd child, so a machine where X11 fails too gives up
#: with a diagnosis instead of restarting itself forever.
GUARD_ENV = "INGETRAZO_GL_FALLBACK"

# Desktop versions published by Khronos, in negotiation order.
GL_VERSIONS = ((4, 6), (4, 5), (4, 4), (4, 3), (4, 2), (4, 1), (4, 0),
               (3, 3), (3, 2), (3, 1), (3, 0))

def _probe_message_handler(kind, _context, message) -> None:
    """Qt message handler while probing: warnings are dropped, a fatal is
    printed. A qFatal ends the process right after the handler returns,
    and swallowing it left an NVIDIA user with a bare «Aborted (exit
    134)» and no reason at all (issue #6, v0.3.19)."""
    from PySide6.QtCore import QtMsgType
    if kind == QtMsgType.QtFatalMsg:
        print(f"FORMO · 方墨: Qt fatal while probing OpenGL: {message}",
              file=sys.stderr, flush=True)


@contextlib.contextmanager
def _quiet():
    """Swallow Qt's warnings while we deliberately try to fail.

    The probe's whole job is to provoke the error the user reported; left
    to print, it would put the very ``3009`` line we are recovering from in
    front of the user of a build that recovers fine.
    """
    from PySide6.QtCore import qInstallMessageHandler
    previous = qInstallMessageHandler(_probe_message_handler)
    try:
        yield
    finally:
        qInstallMessageHandler(previous)


def _can_create(fmt) -> bool:
    """Whether this platform can give us a usable desktop GL context.

    A context needs no surface to be created, which is what makes this
    cheap enough to run on every start.
    """
    from PySide6.QtGui import QOpenGLContext
    from core.glinfo import REQUIRED_GL

    context = QOpenGLContext()
    context.setFormat(fmt)
    try:
        with _quiet():
            if not context.create():
                return False
        # A successful create may fall back to an older context on Windows.
        actual = context.format()
        minimum = max(REQUIRED_GL, (fmt.majorVersion(), fmt.minorVersion()))
        return (not context.isOpenGLES()
                and (actual.majorVersion(), actual.minorVersion()) >= minimum)
    except Exception:        # a platform plugin with no GL at all
        return False


def leaner(fmt):
    """*fmt* minus the two pieces most likely to have no matching config,
    or None when it has neither and there is nothing left to give up."""
    from PySide6.QtGui import QSurfaceFormat
    if fmt.stencilBufferSize() <= 0 and fmt.samples() <= 0:
        return None
    lean = QSurfaceFormat(fmt)
    lean.setStencilBufferSize(0)
    lean.setSamples(0)
    return lean


def _restart_under_xcb(platform_name: str) -> str:
    """Re-exec this very process with ``QT_QPA_PLATFORM=xcb``.

    ``os.execv`` keeps the PID, which matters inside an AppImage: the outer
    runtime holds the SquashFS mount open for as long as its child lives,
    and the child is us.
    """
    if os.environ.get(GUARD_ENV):
        return "failed"                  # the XCB attempt is what just died
    if not platform_name.startswith("wayland"):
        return "failed"                  # already on X11: nowhere left to go
    if not os.environ.get("DISPLAY"):
        # Wayland with no XWayland, or a Flatpak that was only granted
        # --socket=fallback-x11 (which hands over nothing while Wayland is
        # up). Nothing to fall back TO; say so rather than restart blind.
        return "no-x11"
    os.environ[GUARD_ENV] = "1"
    os.environ["QT_QPA_PLATFORM"] = "xcb"
    # Frozen: argv[0] IS sys.executable, so passing both would duplicate it.
    argv = sys.argv[1:] if getattr(sys, "frozen", False) else sys.argv
    # Said before the exec, because after it this process no longer exists:
    # a restart nobody announced looks like a crash in the log.
    print("FORMO · 方墨: this driver cannot create an OpenGL context under "
          "Wayland; restarting under X11.", file=sys.stderr, flush=True)
    try:
        os.execv(sys.executable, [sys.executable] + argv)
    except OSError:
        os.environ.pop(GUARD_ENV, None)
        return "failed"
    return "restarting"                  # unreachable: execv does not return


def negotiate_gl_format() -> str:
    """Set the highest usable default format before creating any windows."""
    from PySide6.QtGui import QSurfaceFormat
    from core.glinfo import FULL_RENDER_GL, REQUIRED_GL

    wanted = QSurfaceFormat.defaultFormat()
    ceiling = wanted.version()
    formats = (wanted, leaner(wanted))
    for version in GL_VERSIONS:
        if version > ceiling:
            continue
        profiles = (QSurfaceFormat.NoProfile,) if version < (3, 2) else (
            QSurfaceFormat.CoreProfile, QSurfaceFormat.CompatibilityProfile)
        for profile in profiles:
            for base in formats:
                if base is None:
                    continue
                fmt = QSurfaceFormat(base)
                fmt.setVersion(*version)
                fmt.setProfile(profile)
                if _can_create(fmt):
                    QSurfaceFormat.setDefaultFormat(fmt)
                    if version < FULL_RENDER_GL:
                        return "compatibility"
                    return "ok" if base is wanted else "reduced"
    # A minimal request lets Qt show its shell and report an older driver.
    wanted.setVersion(*REQUIRED_GL)
    wanted.setProfile(QSurfaceFormat.NoProfile)
    QSurfaceFormat.setDefaultFormat(wanted)
    return "failed"


def ensure_gl_context(app) -> str:
    """Negotiate the desktop context, retrying under X11 when needed.

    Call it once, after the QApplication exists (a context needs a platform
    integration) and before the first window. Returns a word for the log
    and the About box:

    ``ok``          a full rendering version works with the normal buffers;
    ``reduced``     it works without stencil/multisampling, now the default;
    ``compatibility`` a version below 3.3 works with compatibility shaders;
    ``restarting``  never returned, the process is already the XCB one;
    ``xcb``         we are the restarted process and here GL works;
    ``no-x11``      Wayland cannot, and there is no X11 to escape to;
    ``failed``      no context anywhere; the caller reports it to the user.
    """
    selected = negotiate_gl_format()
    if selected != "failed":
        return "xcb" if selected == "ok" and os.environ.get(GUARD_ENV) else selected

    outcome = _restart_under_xcb(app.platformName())
    if outcome == "no-x11":
        print("FORMO · 方墨: this driver cannot create an OpenGL 3.0 context "
              "under Wayland, and no X11 display is available to fall back "
              "on. Under Flatpak, grant it X11:\n"
              "  flatpak override --user --socket=x11 com.formo.FORMO",
              file=sys.stderr)
    return outcome
