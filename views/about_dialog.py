# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Help menu information and GPL notices."""
from __future__ import annotations

from PySide6.QtCore import Qt, QTimer, QUrl
from PySide6.QtWidgets import (
    QDialog,
    QDialogButtonBox,
    QHBoxLayout,
    QLabel,
    QVBoxLayout,
)

from core.branding import APP_NAME, COPYRIGHT_NOTICE
from core.i18n import tr
from core.paths import app_root
from views.ui_fonts import BRAND

def _DIR() -> str:  # noqa: N802
    """A paragraph's direction attribute: rich text picks each paragraph's
    direction from its first letter, and a credit starts with a Latin
    name — right to left (#1067) it is said outright. Nothing left to
    right."""
    from views.rtl import is_rtl_ui
    return " dir='rtl'" if is_rtl_ui() else ""


def system_info(version: str, gl_line: str = "") -> str:
    """The lines a bug report needs (#476), as plain text to paste in an
    issue: program, system, Python, Qt, OpenGL, screen and language.

    Always in English, whatever the interface language, so whoever reads
    the report can read it too. Nothing personal: no user name, no paths."""
    import platform

    import PySide6
    from PySide6.QtCore import qVersion
    from PySide6.QtWidgets import QApplication

    from core.i18n import current_language

    lines = [f"{APP_NAME} {version} ({_build()})",
             f"OS: {_os_name()} ({platform.machine()})",
             f"Python: {platform.python_version()}",
             f"Qt: {qVersion()}, PySide6: {PySide6.__version__}"]
    if gl_line:
        lines.append(f"OpenGL: {gl_line}")
    app = QApplication.instance()
    screen = app.primaryScreen() if app is not None else None
    if screen is not None:
        size = screen.size()
        lines.append(f"Screen: {size.width()}x{size.height()} "
                     f"@ {screen.devicePixelRatio():g}x")
    lines.append(f"Language: {current_language()}")
    return "\n".join(lines)


def _build() -> str:
    """How this copy runs: a Flatpak or an AppImage say so — a Flatpak is
    not frozen, and read «from source» in reports."""
    import os
    import sys
    if os.environ.get("FLATPAK_ID"):
        return "Flatpak"
    if os.environ.get("APPIMAGE"):
        return "AppImage"
    return "packaged" if getattr(sys, "frozen", False) else "from source"


def _os_name() -> str:
    """The system, in words no locale translates. ``platform.platform()``
    asks ``uname -p``, which answers in the user's language: a Spanish
    Linux reported «…-x86_64-desconocido-with-glibc2.43»."""
    import platform
    system = platform.system()
    if system == "Darwin":
        return f"macOS {platform.mac_ver()[0]}"
    if system == "Windows":
        return f"Windows {platform.release()} ({platform.version()})"
    name = f"{system} {platform.release()}"
    try:
        pretty = platform.freedesktop_os_release().get("PRETTY_NAME")
    except OSError:
        pretty = None
    return f"{name}, {pretty}" if pretty else name


class AboutDialog(QDialog):
    def __init__(self, parent, version: str, gl_line: str = "") -> None:
        super().__init__(parent)
        self.setWindowTitle(tr("About FORMO · 方墨"))
        self.setMinimumWidth(480)
        outer = QHBoxLayout(self)
        outer.setContentsMargins(18, 18, 18, 14)
        outer.setSpacing(16)
        from PySide6.QtWidgets import QApplication
        icon = QApplication.windowIcon()
        if not icon.isNull():
            pic = QLabel(self)
            pic.setPixmap(icon.pixmap(64, 64))
            pic.setAlignment(Qt.AlignTop)
            outer.addWidget(pic, 0, Qt.AlignTop)
        col = QVBoxLayout()
        col.setSpacing(4)
        outer.addLayout(col, 1)

        def para(html: str) -> QLabel:
            if _DIR():
                html = f"<div{_DIR()}>{html}</div>"
            lab = QLabel(html, self)
            lab.setWordWrap(True)
            lab.setTextFormat(Qt.RichText)
            lab.setOpenExternalLinks(True)
            col.addWidget(lab)
            return lab

        gl = f"<br><small>OpenGL: {gl_line}</small>" if gl_line else ""
        from core._native import engine
        # Which engine computes the heavy parts (Rust when the experimental
        # native engine is on and loads) — the first thing a report needs.
        gl += f"<br><small>{tr('Engine')}: {engine()}</small>"
        # What changed in this and every version, beside the number.
        from core.update_check import RELEASES_PAGE
        news_text = tr("What's New")
        news = f" · <a href='{RELEASES_PAGE}'>{news_text}</a>"
        para(f'<span style="font-family: \'{BRAND}\'; font-size:15px; font-weight:400">{APP_NAME}</span> '
             f"{tr('Version')} {version}{news}{gl}<br>"
             f"{tr('Free 3D modeler for architecture, engineering and 3D design.')}")
        license_url = QUrl.fromLocalFile(str(app_root() / "LICENSE")).toString()
        para(f"<small>{tr('Licensed under GPL-3.0-or-later.')} "
             f"{tr('This program comes with absolutely no warranty.')} "
             f"<a href='{license_url}'>GPL-3.0-or-later</a><br>"
             f"{COPYRIGHT_NOTICE}</small>")
        buttons = QDialogButtonBox(QDialogButtonBox.Ok, self)
        buttons.accepted.connect(self.accept)
        # What to paste in a bug report, one click away (#476).
        self._info = system_info(version, gl_line)
        self.copy_button = buttons.addButton(
            tr("Copy to clipboard"), QDialogButtonBox.ActionRole)
        self.copy_button.setToolTip(self._info)
        self.copy_button.clicked.connect(self.copy_info)
        col.addWidget(buttons)

    def copy_info(self) -> None:
        from PySide6.QtWidgets import QApplication
        QApplication.clipboard().setText(self._info)
        self.copy_button.setText(tr("Copied"))
        # Tied to the button: closing the dialog first cancels the reset.
        QTimer.singleShot(
            1500, self.copy_button,
            lambda: self.copy_button.setText(tr("Copy to clipboard")))
