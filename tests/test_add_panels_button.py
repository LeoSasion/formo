# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Panel choices live in the sidebar's options menu."""
from __future__ import annotations

from PySide6.QtCore import QPoint, Qt
from PySide6.QtWidgets import QApplication, QLabel, QToolButton

_app = QApplication.instance() or QApplication([])


def _window():
    from views.main_window import MainWindow
    win = MainWindow()
    win.resize(1400, 900)
    win.show()
    _app.processEvents()
    win._style_dock_tabs()
    _app.processEvents()
    return win


def _close(win):
    win._saved_version = win.viewport.scene.version
    win.hide()


def _bar_on_screen(win):
    """Qt keeps spare tab bars around: the one on screen, in the window."""
    return next(tb for tb in win._dock_tab_bars() if tb.isVisible()
                and win.rect().contains(tb.mapTo(win, QPoint(0, 0))))


def _options(bar):
    return bar.findChild(QToolButton, "panel_options_button")


def test_the_options_button_is_the_panel_picker(monkeypatch):
    win = _window()
    bar = _bar_on_screen(win)
    menus = []
    monkeypatch.setattr(win, "_popup_menu", lambda menu, _pos: menus.append(menu))
    _options(bar).click()
    assert not any(button.text() == "+" for button in bar.findChildren(QToolButton))
    assert len(menus) == 1
    assert any(action.isCheckable() and action.text() == win.project_browser.windowTitle()
               for action in menus[0].actions())
    _close(win)


def test_options_stay_at_the_end_when_the_tabs_scroll():
    win = _window()
    from views.extension_api import ExtensionApp
    app = ExtensionApp(win, "many_panels")
    for i in range(20):
        app.add_panel(f"Panel {i}", QLabel(str(i)), name=str(i))
    win._show_all_trays()
    win.resizeDocks([win.tray], [220], Qt.Horizontal)
    _app.processEvents()
    win._style_dock_tabs()
    _app.processEvents()
    bar = _bar_on_screen(win)
    options = _options(bar)
    arrows = [b for b in bar.findChildren(QToolButton) if b is not options and b.isVisible()]
    assert arrows
    assert all(arrow.geometry().right() < options.x() for arrow in arrows)
    assert max(arrow.geometry().right() for arrow in arrows) == options.x() - 1
    assert options.geometry().right() == bar.width() - 1
    _close(win)


def test_a_tray_alone_has_options_next_to_its_title():
    win = _window()
    win.move_dock(win.project_browser, Qt.LeftDockWidgetArea)
    _app.processEvents()
    _app.processEvents()
    header = win.project_browser.titleBarWidget()
    assert header.tab is not None and header.options.isVisible()
    assert not any(button.text() == "+" for button in header.findChildren(QToolButton))
    win.move_dock(win.project_browser, Qt.RightDockWidgetArea)
    _close(win)
