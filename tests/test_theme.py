# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""The supported palettes and migration of retired settings.

The suite's QSettings live in a throwaway store (tests/conftest.py), so the
saved mode here never reaches the user's.
"""
from __future__ import annotations

import os

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

import pytest
from PySide6.QtCore import QSettings, Qt
from PySide6.QtGui import QColor, QPalette
from PySide6.QtWidgets import QApplication, QLabel, QToolButton, QWidget

_inst = QApplication.instance()
if _inst is None:
    _app = QApplication([])
elif not isinstance(_inst, QApplication):
    pytest.skip("a non-widget QGuiApplication is already active",
                allow_module_level=True)

from views import theme  # noqa: E402


@pytest.fixture
def app():
    a = QApplication.instance()
    before = theme.saved_theme()
    yield a
    theme.save_theme(before)
    theme.apply_theme(a, before)


def _window_is_dark(a) -> bool:
    return a.palette().color(QPalette.Window).lightness() < 128


def test_foldline_is_the_default(app):
    QSettings().remove("General/theme")
    QSettings().remove("general/theme")
    assert theme.saved_theme() == theme.FORMO
    theme.save_theme("sepia")
    assert theme.saved_theme() == theme.FORMO
    assert not theme.apply_theme(app)
    assert not _window_is_dark(app)


@pytest.mark.parametrize("mode", theme.THEMES)
def test_supported_modes_set_the_palette(app, mode):
    assert theme.apply_theme(app, mode) is False
    assert app.palette().color(QPalette.Window) == QColor(theme.formo_colours(mode)["window"])


def test_palettes_define_the_shades_stylesheets_use():
    # palette(mid)/palette(midlight) in the tray and the sidebar handle; a
    # role left unset would come from the platform theme instead.
    for mode in theme.THEMES:
        pal = theme.sheet_palette(mode)
        for role in (QPalette.Light, QPalette.Midlight, QPalette.Mid,
                     QPalette.Dark, QPalette.Shadow):
            assert pal.isBrushSet(QPalette.Active, role)
        text = pal.color(QPalette.WindowText).lightness()
        window = pal.color(QPalette.Window).lightness()
        assert text < window


def test_charcoal_header_uses_the_warm_white_base(app):
    lbl = QLabel("hint")
    theme.style(lbl, "color:{muted}; font-size:11px;")
    theme.apply_theme(app, theme.FORMO)
    warm_palette = app.palette()
    warm_style = lbl.styleSheet()
    theme.apply_theme(app, theme.FORMO_CHARCOAL)
    assert app.palette() == warm_palette
    assert lbl.styleSheet() == warm_style and "{muted}" not in warm_style
    assert app.styleSheet() == theme.app_sheet(theme.FORMO_CHARCOAL)
    assert "#393632" in app.styleSheet()


def test_a_sheet_with_palette_refs_repaints_after_a_switch(app):
    # The tray headers stayed light grey on the light theme until the sheet
    # was re-polished: the text colour is resolved once, at polish time.
    theme.apply_theme(app, theme.FORMO_CHARCOAL)
    host = QWidget()
    btn = QToolButton(host)
    btn.setText("Capas")
    btn.setStyleSheet("QToolButton { border-bottom: 1px solid palette(mid); }")
    host.show()
    app.processEvents()
    assert btn.palette().color(QPalette.ButtonText) == app.palette().color(QPalette.ButtonText)
    theme.apply_theme(app, theme.LIGHT)
    app.processEvents()
    assert btn.palette().color(QPalette.ButtonText) == app.palette().color(QPalette.ButtonText)
    host.close()


def test_tagged_icons_are_redrawn_in_the_new_ink(app):
    theme.apply_theme(app, theme.FORMO_CHARCOAL)
    host = QWidget()
    btn = QToolButton(host)
    from views.icons import tool_icon
    btn.setIcon(tool_icon("select"))
    btn.setProperty("icon_key", "select")
    before = btn.icon().cacheKey()
    theme.apply_theme(app, theme.LIGHT)
    assert btn.icon().cacheKey() != before
    host.close()


@pytest.mark.parametrize("mode", ["dark", "slate", "studio", "solarized", "campbell", "sand", "system", "unknown"])
def test_retired_theme_settings_fall_back_to_warm_white(app, mode):
    QSettings().setValue("General/theme", mode)
    assert theme.saved_theme() == theme.FORMO
    theme.apply_theme(app)
    assert app.palette().color(QPalette.Window) == QColor(theme.FORMO_LIGHT_COLOURS["window"])
    theme.apply_theme(app, theme.FORMO_CHARCOAL)
    theme.apply_theme(app, mode)
    assert app.palette().color(QPalette.Window) == QColor(theme.FORMO_LIGHT_COLOURS["window"])
    assert app.styleSheet() == theme.app_sheet(theme.FORMO)


def test_a_pinned_mode_ignores_the_desktop(app):
    theme.save_theme(theme.LIGHT)
    app.styleHints().setColorScheme(Qt.ColorScheme.Dark)
    theme.apply_theme(app)
    assert not _window_is_dark(app)
