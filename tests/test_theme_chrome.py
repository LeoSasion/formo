# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Shared chrome for all three supported appearances."""
from __future__ import annotations

import os

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

import pytest
from PySide6.QtCore import QSize, Qt
from PySide6.QtGui import QColor, QPalette
from PySide6.QtWidgets import QApplication, QMainWindow, QToolBar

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
def test_each_theme_sets_its_palette_and_sheet(app, mode):
    theme.apply_theme(app, mode)
    window = app.palette().color(QPalette.Window)
    assert window == QColor(theme.formo_colours(mode)["window"])
    sheet = app.styleSheet()
    for selector in ("QToolBar", "QMenuBar", "QStatusBar",
                     "QDockWidget::title", "QScrollBar"):
        assert selector in sheet


@pytest.mark.parametrize("mode", [theme.FORMO_CHARCOAL, theme.LIGHT])
def test_switching_away_from_warm_white_replaces_the_sheet(app, mode):
    theme.apply_theme(app, theme.FORMO)
    assert "QPushButton" in app.styleSheet()
    theme.apply_theme(app, mode)
    assert app.styleSheet() == theme.app_sheet(mode)


def _grip_pixels(app, mode, vertical=False):
    theme.apply_theme(app, mode)
    win = QMainWindow()
    tb = QToolBar(win)
    tb.setMovable(True)
    win.addToolBar(Qt.LeftToolBarArea if vertical else Qt.TopToolBarArea, tb)
    tb.addAction("a")
    win.resize(300, 300)
    win.show()
    app.processEvents()
    img = tb.grab().toImage()
    win.close()
    w, h = (img.width(), 12) if vertical else (12, img.height())
    return [img.pixelColor(x, y) for x in range(w) for y in range(h)]


@pytest.mark.parametrize("mode", theme.THEMES)
@pytest.mark.parametrize("vertical", [False, True])
def test_every_theme_has_the_grey_grip_line(app, mode, vertical):
    # Round 5: the one-line grip in every theme, its grey matched to each.
    grip = QColor(theme.GRIP_COLOURS[mode])
    px = _grip_pixels(app, mode, vertical)
    line = [c for c in px if c == grip]
    assert len(line) >= 8           # a line, not a dot
    # ... and only one: the line is 1 px across.
    assert len(line) <= max(len(px) // 12 + 2, 40)


def test_the_floating_title_style_draws_the_same_grip():
    from views.floating_toolbar import _GripStyle
    assert issubclass(_GripStyle, theme.ChromeStyle)


def test_grips_are_a_quiet_step_off_their_toolbar():
    for mode in theme.THEMES:
        pal = theme.sheet_palette(mode)
        grip = QColor(theme.GRIP_COLOURS[mode]).lightness()
        window = pal.color(QPalette.Window).lightness()
        assert 10 <= abs(grip - window) <= 80, mode


def _chrome_sizes(app, mode):
    from PySide6.QtWidgets import QToolButton
    from views.icons import tool_icon
    theme.apply_theme(app, mode)
    win = QMainWindow()
    win.menuBar().addMenu("File")
    tb = QToolBar(win)
    tb.setIconSize(QSize(24, 24))
    win.addToolBar(tb)
    act = tb.addAction(tool_icon("select"), "")
    act.setCheckable(True)
    win.resize(400, 300)
    win.show()
    app.processEvents()
    btn = tb.widgetForAction(act)
    assert isinstance(btn, QToolButton)
    sizes = (win.menuBar().height(), tb.height(), btn.size().toTuple())
    win.close()
    return sizes


def test_themes_use_the_same_chrome_sizes(app):
    assert len({_chrome_sizes(app, mode) for mode in theme.THEMES}) == 1


def test_a_sheet_set_by_someone_else_is_left_alone(app):
    foreign = "QLabel { color: red; }"
    app.setStyleSheet(foreign)
    theme.apply_theme(app, theme.FORMO)
    assert app.styleSheet() == foreign
    theme.apply_theme(app, theme.FORMO_CHARCOAL)
    assert app.styleSheet() == foreign


def test_the_sheet_follows_the_accent(app):
    theme.save_accent("blue")
    theme.apply_theme(app, theme.FORMO)
    assert "53, 132, 228" in app.styleSheet()
    theme.save_accent("green")
    theme.apply_accent(app)
    assert "46, 160, 67" in app.styleSheet()
    assert "53, 132, 228" not in app.styleSheet()


def test_the_sheet_template_is_fully_filled():
    sheet = theme.sheet_for(theme.FORMO)
    # Every placeholder resolved; only the rules' own braces remain.
    assert "{accent_rgb}" not in sheet
    assert sheet.count("{") == sheet.count("}")
    for name in theme.FORMO_LIGHT_COLOURS:
        assert "{" + name + "}" not in sheet


def test_the_overflow_chevron_still_shows(app):
    """The toolbar's «more tools» button is narrow: the buttons' padding
    and border once left its chevron no room at all."""
    from views.icons import style_overflow_button
    theme.apply_theme(app, theme.FORMO)
    win = QMainWindow()
    tb = QToolBar(win)
    tb.setIconSize(QSize(24, 24))
    win.addToolBar(tb)
    for i in range(30):
        tb.addAction(f"a{i}")
    style_overflow_button(tb)
    win.resize(220, 120)
    win.show()
    app.processEvents()
    from PySide6.QtWidgets import QToolButton
    ext = tb.findChild(QToolButton, "qt_toolbar_ext_button")
    assert ext is not None and ext.isVisible()
    img = ext.grab().toImage()
    # The accent-coloured chevron needs room to draw at full weight.
    accent = theme.accent_color()
    pixels = (img.pixelColor(x, y) for x in range(img.width()) for y in range(img.height()))
    ink = sum(1 for pixel in pixels if pixel.alpha() > 128
              and abs(pixel.red() - accent.red()) + abs(pixel.green() - accent.green())
              + abs(pixel.blue() - accent.blue()) <= 6)
    win.close()
    assert ink >= 15


def _rule(sheet: str, selector: str) -> str:
    """The body of the first rule whose selector list starts with
    ``selector``."""
    at = sheet.index(selector + " ") if selector + " " in sheet \
        else sheet.index(selector)
    return sheet[sheet.index("{", at):sheet.index("}", at) + 1]


def test_the_active_tool_is_not_painted_in_the_accent():
    # Round 2 of the user's test: the active toolbar tool keeps its quiet outline.
    theme.save_accent("blue")
    sheet = theme.sheet_for(theme.FORMO)
    body = _rule(sheet, "QToolBar QToolButton:checked")
    assert "53, 132, 228" not in body
    assert "border-color: " + theme.FORMO_LIGHT_COLOURS["active"] in body
    assert "background: transparent" in body


def test_panel_tabs_keep_ingetrazo_s_own_look():
    # Rounds 2-4: flat names read as one tab, boxes looked too far apart;
    # the user chose FORMO · 方墨's original tabs, only recoloured.
    assert "QTabBar" not in theme.sheet_for(theme.FORMO)


def test_the_grip_is_one_thin_line():
    # Round 3: one grey line instead of two columns of dots, to save width.
    from PySide6.QtWidgets import QStyle
    style = theme.ChromeStyle("Fusion")
    assert style.pixelMetric(QStyle.PM_ToolBarHandleExtent)         == theme.ChromeStyle.GRIP_EXTENT < 9
    assert "QToolBar::handle" not in theme.app_sheet(theme.FORMO)


def test_neutral_accents_are_offered():
    # Round 6: white and light grey, for a sober chrome.
    keys = [k for k, _l, _c in theme.ACCENTS]
    assert "white" in keys and "light_grey" in keys
    assert theme.accent_color("white").lightness() > 230
    grey = theme.accent_color("light_grey")
    assert 160 < grey.lightness() < 215
    assert abs(grey.red() - grey.blue()) < 16      # a grey, not a tint


@pytest.mark.parametrize("mode", theme.THEMES)
def test_the_active_tool_is_only_a_thin_outline(app, mode):
    """Round 12: the active tool is a thin quiet outline with nothing
    inside, as FORMO · 方墨 always had it (a fill, round 7, was too loud)."""
    from views.icons import tool_icon
    theme.apply_theme(app, mode)
    win = QMainWindow()
    tb = QToolBar(win)
    tb.setIconSize(QSize(24, 24))
    win.addToolBar(tb)
    act = tb.addAction(tool_icon("select"), "")
    act.setCheckable(True)
    act.setChecked(True)
    win.resize(300, 120)
    win.show()
    app.processEvents()
    btn = tb.widgetForAction(act)
    img = btn.grab().toImage()
    bar = tb.grab().toImage()
    win.close()
    outline = QColor(theme.ACTIVE_COLOURS[mode])
    mid_y = img.height() // 2
    edge = img.pixelColor(0, mid_y)
    assert abs(edge.lightness() - outline.lightness()) <= 12, (mode,
                                                               edge.name())
    # Inside, clear of the icon: the bar's own background, no fill.
    inside = img.pixelColor(3, mid_y)
    background = bar.pixelColor(bar.width() - 2, bar.height() // 2)
    # (Transparent where the stylesheet leaves the bar to show through;
    # the bar's background where Qt paints it.)
    assert inside.alpha() < 10 or abs(
        inside.lightness() - background.lightness()) <= 8, (
        mode, inside.name(), background.name())


@pytest.mark.parametrize("mode", theme.THEMES)
def test_icons_are_inked_in_a_soft_grey(app, mode):
    """Round 7: the icons' lines were the text colour, near white or near
    black; now a very light or very dark grey, a step softer."""
    from views.icons import _ink
    theme.apply_theme(app, mode)
    ink = _ink()
    assert ink == QColor(theme.ICON_INKS[mode])
    text = app.palette().color(QPalette.WindowText)
    window = app.palette().color(QPalette.Window)
    # Softer than the text, still far from the background.
    assert abs(ink.lightness() - window.lightness()) \
        < abs(text.lightness() - window.lightness())
    assert abs(ink.lightness() - window.lightness()) > 100
    assert 25 < ink.lightness() < 230


def test_cursors_keep_the_full_contrast_ink(app):
    from views.icons import _text_ink
    theme.apply_theme(app, theme.FORMO_CHARCOAL)
    assert _text_ink() == app.palette().color(QPalette.WindowText)


def test_light_is_a_soft_grey_not_white():
    """Round 9: Light gets the same care: a soft light grey with quiet
    frames, fields almost white, text and icons a very dark grey."""
    pal = theme.light_palette()
    window = pal.color(QPalette.Window)
    assert 215 < window.lightness() < 240           # light, not white
    assert pal.color(QPalette.Base).lightness() > window.lightness()
    text = pal.color(QPalette.WindowText)
    assert 20 < text.lightness() < 60               # very dark, not black
    # The active tool's outline: a quiet grey, darker than the window.
    active = QColor(theme.ACTIVE_COLOURS[theme.LIGHT])
    assert active.lightness() < window.lightness() - 30


@pytest.mark.parametrize("mode", theme.THEMES)
def test_tool_group_separators_are_a_single_line(app, mode):
    theme.apply_theme(app, mode)
    win = QMainWindow()
    tb = QToolBar(win)
    tb.setMovable(False)
    win.addToolBar(tb)
    tb.addAction("a")
    sep = tb.addSeparator()
    tb.addAction("b")
    win.resize(300, 100)
    win.show()
    app.processEvents()
    geo = tb.actionGeometry(sep)
    img = tb.grab(geo).toImage()
    win.close()
    border = QColor(theme.formo_colours(mode)["border"])
    # Only one column differs from the surrounding toolbar surface.
    def column(x):
        return [img.pixelColor(x, y).rgb() for y in range(img.height())]
    lines = [x for x in range(img.width()) if column(x) != column(0)]
    assert len(lines) == 1
    assert border.rgb() in column(lines[0])


def test_light_icons_are_a_mid_dark_grey():
    # Round 10: grey lines in Light, as in the user's reference.
    ink = QColor(theme.ICON_INKS[theme.LIGHT])
    assert 70 < ink.lightness() < 110


def _ink_pixels(icon, size=48) -> int:
    img = icon.pixmap(size, size).toImage()
    return sum(1 for x in range(img.width()) for y in range(img.height())
               if img.pixelColor(x, y).alpha() > 128)


def test_fine_tool_lines_remain_lighter_than_solid_regions(app):
    from views import icons
    assert 0 < _ink_pixels(icons.tool_icon("line")) < _ink_pixels(icons.tool_icon("solid_union"))


@pytest.mark.parametrize("key", ["overflow_h", "overflow_v"])
def test_overflow_marks_are_visible_at_16_px(app, key):
    from views import icons
    assert _ink_pixels(icons.tool_icon(key), 16) > 0


def test_cursor_drawing_is_independent_of_panel_frame_weight(app, monkeypatch):
    from views import icons
    before = icons.tool_cursor("move").pixmap().toImage()
    assert not before.isNull()
    monkeypatch.setattr(icons, "ICON_STROKE", 0.25)
    icons.letter_icon("Panel")
    icons.clear_cursor_cache()
    assert icons.tool_cursor("move").pixmap().toImage() == before


@pytest.mark.parametrize("mode", theme.THEMES)
def test_row_marks_keep_ingetrazo_s_original_look(app, mode):
    """Rounds 13-16: re-inking the eye and the padlock read worse than the
    original, in Light and in Dark; they keep the palette's text ink."""
    from views.outliner import _ink
    theme.apply_theme(app, mode)
    assert _ink() == app.palette().color(QPalette.Text)


def test_light_text_keeps_the_original_ink():
    """Round 17: the Browser's and the Layers drop-down's eye and padlock
    are drawn in the text colour; a lighter text washed them out."""
    pal = theme.light_palette()
    assert pal.color(QPalette.Text) == QColor(20, 22, 26)
    assert pal.color(QPalette.WindowText) == QColor(20, 22, 26)
