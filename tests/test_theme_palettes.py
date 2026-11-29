# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Palette data, theme selection and localisation for the three appearances."""
from __future__ import annotations

import json
import sys
from pathlib import Path

import pytest
from PySide6.QtGui import QColor, QGuiApplication, QPalette
from PySide6.QtWidgets import QApplication

_inst = QGuiApplication.instance()
if _inst is None:
    _app = QApplication(sys.argv[:1])
elif not isinstance(_inst, QApplication):
    pytest.skip("a non-widget QGuiApplication is already active",
                allow_module_level=True)

from views import theme  # noqa: E402

@pytest.fixture
def app():
    a = QApplication.instance()
    before_theme, before_accent = theme.saved_theme(), theme.saved_accent()
    a.setStyleSheet("")
    theme._app_sheet = ""
    yield a
    theme.save_theme(before_theme)
    theme.save_accent(before_accent)
    a.setStyleSheet("")
    theme._app_sheet = ""
    theme.apply_theme(a, before_theme)


@pytest.mark.parametrize("mode", theme.THEMES)
def test_each_palette_applies_its_own_colours(app, mode):
    colours = theme.formo_colours(mode)
    theme.apply_theme(app, mode)
    pal = app.palette()
    assert pal.color(QPalette.Window) == QColor(colours["window"])
    assert pal.color(QPalette.Base) == QColor(colours["deep"])
    assert pal.color(QPalette.WindowText).lightness() < pal.color(QPalette.Window).lightness() - 120
    assert app.styleSheet() == theme.app_sheet(mode)
    assert colours["raised"] in app.styleSheet()
    assert theme.grip_colour() == QColor(colours["grip"])
    assert theme.active_tool_colour() == QColor(colours["active"])
    assert theme.icon_ink() == QColor(theme.ICON_INKS[mode])
    theme.save_theme(mode)
    assert theme.saved_theme() == mode


def test_appearance_controls_have_translated_names(app):
    from views.main_window import MainWindow
    from views.preferences_dialog import PreferencesDialog
    win = MainWindow()
    try:
        dlg = PreferencesDialog(win)
        offered = dlg._titlebar_brightness
        assert offered.count() == 2
        dlg.deleteLater()
    finally:
        win._saved_version = win.viewport.scene.version
        win.close()
    root = Path(__file__).resolve().parent.parent / "i18n"
    for locale in ("zh-CN", "zh-TW"):
        cat = json.loads((root / f"{locale}.json").read_text(encoding="utf-8"))
        for label in ("Title bar brightness:", "Window colour temperature:", "Light", "Dark"):
            assert cat.get(label), (locale, label)


@pytest.mark.parametrize("legacy,expected", [
    (theme.FORMO, theme.Appearance()),
    (theme.FORMO_CHARCOAL, theme.Appearance(theme.TITLE_DARK)),
    (theme.LIGHT, theme.Appearance(temperature=7000)),
])
def test_legacy_appearance_migrates_into_two_settings(app, legacy, expected):
    from PySide6.QtCore import QSettings
    settings = QSettings()
    settings.remove("General/window_temperature_kelvin")
    settings.remove("General/titlebar_brightness")
    settings.remove("General/window_temperature")
    settings.setValue("General/theme", legacy)
    assert theme.saved_appearance() == expected


@pytest.mark.parametrize("old,degrees", [
    (100, 5000), (0, 6000), (-100, 7000), (-55, 6550), (200, 5000), (-200, 7000),
])
def test_previous_temperature_values_keep_their_tint(app, old, degrees):
    from PySide6.QtCore import QSettings
    settings = QSettings()
    previous = settings.value("General/window_temperature")
    try:
        settings.remove("General/window_temperature_kelvin")
        settings.setValue("General/window_temperature", old)
        assert theme.saved_appearance().temperature == degrees
        for chosen in (3500, 6251, 8500):
            theme.save_appearance(theme.Appearance(temperature=chosen))
            assert theme.saved_appearance().temperature == chosen
    finally:
        if previous is None:
            settings.remove("General/window_temperature")
        else:
            settings.setValue("General/window_temperature", previous)


def test_temperature_changes_surface_tint_without_changing_lightness():
    surfaces = [QColor(theme.formo_colours(theme.Appearance(temperature=t))["window"])
                for t in (7000, 6000, 5000)]
    cool, neutral, warm = surfaces
    assert cool.blue() > cool.red() and warm.red() > warm.blue()
    assert neutral.red() == neutral.green() == neutral.blue()
    assert max(c.lightness() for c in surfaces) - min(c.lightness() for c in surfaces) <= 1
    assert theme.sheet_palette(theme.Appearance(theme.TITLE_DARK, 6350)) == theme.sheet_palette(
        theme.Appearance(theme.TITLE_LIGHT, 6350))


@pytest.mark.parametrize("temperature,raised", [
    (3500, "#fcf4ec"), (5000, "#f5f4f2"), (5250, "#f5f4f2"),
    (6000, "#f4f4f4"), (6550, "#f3f3f5"), (7000, "#f2f3f5"), (8500, "#ecf4fc"),
])
def test_expanded_range_keeps_the_original_titlebar_colours(temperature, raised):
    colours = theme.formo_colours(theme.Appearance(temperature=temperature))
    assert colours["raised"] == raised


@pytest.mark.parametrize("mode", theme.THEMES)
def test_menu_hover_has_readable_text(app, mode):
    theme.apply_theme(app, mode)
    sheet = app.styleSheet()
    bright = theme.formo_colours(mode)["bright"]
    rule = sheet[sheet.index("QMenuBar::item:selected"):]
    rule = rule[:rule.index("}")]
    assert "color: " + bright in rule
    # And an item of an open menu: a tint under it, the same text — Qt left
    # it white with nothing under it on the sheet's menu background.
    rule = sheet[sheet.index("QMenu::item:selected"):]
    rule = rule[:rule.index("}")]
    assert "background: rgba(" in rule
    assert "color: " + bright in rule
