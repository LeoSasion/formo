"""Model edits, navigation and persisted layout in the desktop workspace."""
from pathlib import Path

import pytest
from PySide6.QtCore import QCoreApplication, QEvent, QPoint, QSettings, Qt
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication, QMainWindow, QToolBar, QToolButton

from core.branding import APP_NAME
from views.headless import open_quietly
from views.main_window import MainWindow


SAMPLE = Path(__file__).resolve().parents[1] / "qa/foldline/Courtyard Pavilion.igz"


@pytest.fixture
def workspace():
    st = QSettings()
    before = {key: st.value(key) for key in st.allKeys()}
    st.clear()
    windows = []

    def create():
        window = MainWindow(defer_extensions=True, default_workspace="foldline")
        windows.append(window)
        window.show()
        QApplication.processEvents()
        return window

    yield create
    for window in reversed(windows):
        window._saved_version = window.viewport.scene.version
        window.close()
        window.deleteLater()
        QCoreApplication.sendPostedEvents(window, QEvent.DeferredDelete)
    st.clear()
    for key, value in before.items():
        st.setValue(key, value)


def test_legacy_and_foldline_layouts_round_trip(workspace):
    win = workspace()
    assert win.foldline.active and win.foldline.header.isVisible()
    assert win.viewport.scene.display_style.sky is False
    win.foldline.commands.hide()
    win.workspace_profiles.apply("original")
    assert win.menuBar().isVisible() and win.foldline.rail.isHidden()
    win.workspace_profiles.apply("foldline")
    assert win.foldline.commands.isHidden()
    win.close()
    reopened = workspace()
    assert reopened.foldline.active and reopened.foldline.commands.isHidden()
    reopened.restore_default_toolbars()
    assert reopened.foldline.commands.isVisible()


def test_start_restores_selected_workspace_over_generic_layout(workspace):
    win = workspace()
    win.foldline.rail.show()
    win.foldline.commands.show()
    win.close()
    other = QMainWindow()
    QSettings().setValue("ui/window_state", other.saveState())
    reopened = workspace()
    assert reopened.foldline.rail.isVisible()
    assert reopened.foldline.commands.isVisible()


@pytest.mark.skipif(QApplication.platformName() != "windows", reason="Windows caption geometry")
def test_windows_caption_stays_with_the_window_across_layouts(workspace):
    win = workspace()
    for profile in ("foldline", "original", "cad", "bim", "simple"):
        win.workspace_profiles.apply(profile)
        QApplication.processEvents()
        header = win.foldline.header
        assert header.isVisible() and header.mapTo(win, QPoint()).y() == 0
        assert all(button.isVisible() for button in win.foldline._window_buttons.values())
        # A native caption would put the client origin below the frame.
        assert abs(win.mapToGlobal(QPoint()).y() - win.frameGeometry().top()) <= 1
    win._act_clean_screen.setChecked(True)
    win._act_clean_screen.setChecked(False)
    assert win.foldline.header.isVisible()


def test_inspector_edits_model_and_undo(workspace):
    win = workspace()
    assert open_quietly(win, SAMPLE)
    scene = win.viewport.scene
    group = next(g for g in scene.groups if g.name == "Canopy")
    scene.selection.add(group)
    view = win.foldline.inspector
    view.refresh()
    field = view.dimensions[2]
    assert field.text() == "180 mm"
    field.selectAll()
    QTest.keyClicks(field, "24 cm")
    QTest.keyClick(field, Qt.Key_Return)
    assert field.text() == "240 mm" and win._is_dirty()
    win._on_undo()
    view.refresh()
    assert field.text() == "180 mm"
    view.choices[0].click()
    assert group.material["mat"] == "Stone"
    win._on_undo()
    assert group.material["mat"] == "Ash"
    view.name.selectAll()
    QTest.keyClicks(view.name, "Upper canopy")
    QTest.keyClick(view.name, Qt.Key_Return)
    assert group.name == "Upper canopy"
    scene.selection.clear()
    view.refresh()
    assert view.fields.isHidden()


def test_rail_meets_header_and_commands_span_to_inspector(workspace):
    win = workspace()
    ui = win.foldline
    for width in (1050, 1480):
        win.resize(width, 850)
        QApplication.processEvents()
        rail = ui.rail.geometry()
        start = ui.command_tools.mapTo(win, QPoint(0, 0))
        assert rail.top() == ui.header.geometry().bottom() + 1 == start.y()
        assert rail.right() + 1 == start.x()
        assert start.x() + ui.command_tools.width() == win.width()
        assert win.project_browser.y() >= start.y() + ui.command_tools.height()
    win._act_clean_screen.setChecked(True)
    assert not ui.command_tools.isVisible()
    win._act_clean_screen.setChecked(False)
    assert ui.command_tools.isVisible()


def test_narrow_titlebar_keeps_the_brand_and_command_buttons_visible(workspace):
    win = workspace()
    assert open_quietly(win, SAMPLE)
    ui = win.foldline
    for width, compact in ((1672, False), (1280, True), (1672, False)):
        win.resize(width, 800)
        QApplication.processEvents()
        assert ui.brand.text() == APP_NAME
        assert ui.brand.width() >= ui.brand.sizeHint().width()
        assert ui.project.text().startswith(SAMPLE.name)
        assert ui.project.width() >= ui.project.sizeHint().width()
        expected = Qt.ToolButtonIconOnly if compact else Qt.ToolButtonTextBesideIcon
        for button in (ui.share, ui.export):
            assert button.toolButtonStyle() == expected
            assert button.isVisible() and button.toolTip()
        for action in ui.command_tools.actions():
            if not action.isSeparator():
                assert ui.command_tools.widgetForAction(action).isVisible()


def test_settings_icons_open_native_panels_in_the_right_sidebar(workspace):
    win = workspace()
    win.resize(1672, 941)
    QApplication.processEvents()
    ui = win.foldline
    assert win.panels_toolbar.isHidden()
    assert win.panels_toolbar.toggleViewAction() not in win.createPopupMenu().actions()
    for key, dock in ui.settings_docks.items():
        panel = win._model_settings[key][1]
        assert win.dockWidgetArea(dock) == Qt.RightDockWidgetArea
        assert dock.isAncestorOf(panel)
        bar, index = next((bar, i) for bar in win._dock_tab_bars() if bar.isVisible()
                          for i in range(bar.count()) if win._dock_of_tab(bar, i) is dock)
        assert bar.tabToolTip(index) == dock.windowTitle()
        assert not bar.tabIcon(index).isNull()
        QTest.mouseClick(bar, Qt.LeftButton, pos=win._real_tab_rect(bar, index).center())
        QApplication.processEvents()
        assert panel.isVisible() and not panel.visibleRegion().isEmpty()

    win.show_shadows_panel()
    assert not win.shadows_panel.visibleRegion().isEmpty()
    win._act_clean_screen.setChecked(True)
    assert not win.shadows_panel.isVisible()
    win._act_clean_screen.setChecked(False)
    win.set_tray_shown(ui.settings_docks["fog"], False)
    win.close()
    reopened = workspace()
    assert reopened.foldline.settings_docks["fog"].isHidden()
    assert not reopened.foldline.settings_docks["shadows"].isHidden()

    reopened.workspace_profiles.apply("original")
    assert not reopened.panels_toolbar.isHidden()
    assert reopened.foldline.settings_docks["shadows"].isHidden()
    action = reopened._shadows_button.menu().actions()[0]
    assert action.defaultWidget().isAncestorOf(reopened.shadows_panel)


def test_an_old_formo_layout_cannot_show_the_standalone_panels_toolbar(workspace):
    win = workspace()
    win.workspace_profiles.apply("original")
    legacy = QMainWindow()
    legacy.addToolBar(QToolBar("Panels", legacy, objectName="panels_toolbar"))
    QSettings().setValue("workspace_profiles/foldline/state", legacy.saveState())
    win.workspace_profiles.apply("foldline")
    assert win.panels_toolbar.isHidden()
    assert win.foldline.settings_docks["shadows"].isVisible()


def test_foldline_tool_icons_follow_actions_and_respect_size_preference(workspace):
    from views import theme
    from views.formo_icons import formo_icon

    app = QApplication.instance()
    previous = theme.saved_theme()
    try:
        theme.apply_theme(app, theme.FORMO)
        win = workspace()
        assert open_quietly(win, SAMPLE)
        ui = win.foldline
        win.resize(1670, 941)
        app.processEvents()
        extrude = ui.rail.widgetForAction(win._tool_actions["pushpull"])
        assert ui.rail.iconSize().width() == 48
        assert ui.command_tools.iconSize().width() == 36
        extrude.click()
        assert extrude.isChecked() and extrude.icon().cacheKey() == formo_icon("pushpull").cacheKey()
        save = ui.command_tools.widgetForAction(win._act_save_tb)
        win._act_save_tb.setEnabled(False)
        assert not save.isEnabled() and save.icon().cacheKey() == formo_icon("save").cacheKey()
        win._act_save_tb.setEnabled(True)
        win.resize(1050, 720)
        app.processEvents()
        assert ui.rail.widgetForAction(win._nav_actions["orbit"]).isVisible()
        win.set_toolbar_icon_size(32)
        win.resize(1670, 941)
        app.processEvents()
        assert ui.rail.iconSize().width() == ui.command_tools.iconSize().width() == 32
        theme.apply_theme(app, theme.FORMO_CHARCOAL)
        assert save.icon().cacheKey() == formo_icon("save").cacheKey()
        assert extrude.icon().cacheKey() == formo_icon("pushpull").cacheKey()
        theme.apply_theme(app, theme.LIGHT)
        assert save.icon().cacheKey() == formo_icon("save").cacheKey()
        assert extrude.icon().cacheKey() == formo_icon("pushpull").cacheKey()
    finally:
        theme.apply_theme(app, previous)


@pytest.mark.parametrize("visible", [False, True])
def test_old_command_toolbar_visibility_is_migrated(workspace, visible):
    win = workspace()
    old = QMainWindow()
    row = QToolBar("Commands", old)
    row.setObjectName("foldline_commands")
    old.addToolBar(row)
    row.setVisible(visible)
    win.foldline.commands.setVisible(not visible)
    assert win.restoreState(old.saveState())
    assert win.foldline.commands.isVisible() == visible
    assert win.dockWidgetArea(win.foldline.commands) == Qt.TopDockWidgetArea


def test_orientation_cube_controls_real_camera(workspace):
    win = workspace()
    cube = win.foldline.cube
    cube.follow(win.viewport)
    face = next(poly for key, _, _, poly in cube.faces if key == "front")
    QTest.mouseClick(cube, Qt.LeftButton, pos=face.boundingRect().center().toPoint())
    assert win.viewport.camera.perspective is False
    cube.follow(win.viewport)
    assert [key for key, _, _, _ in cube.faces] == ["front"]


def test_optional_charcoal_theme_round_trip(workspace):
    from PySide6.QtGui import QPalette
    from views import theme
    from views.preferences_dialog import PreferencesDialog

    app = QApplication.instance()
    previous = theme.saved_theme()
    theme.apply_theme(app, theme.FORMO)
    win = workspace()
    assert open_quietly(win, SAMPLE)
    style = win.viewport.scene.display_style
    background = style.background
    shared_widgets = (win.foldline.rail, win.foldline.commands, win.project_browser, win.statusBar())
    shared_colours = [widget.palette().color(QPalette.Window) for widget in shared_widgets]
    try:
        dialog = PreferencesDialog(win)
        assert dialog._titlebar_brightness.currentData() == theme.TITLE_LIGHT
        dialog._titlebar_brightness.setCurrentIndex(dialog._titlebar_brightness.findData(theme.TITLE_DARK))
        dialog.accept()
        app.processEvents()
        assert theme.saved_appearance() == theme.Appearance(theme.TITLE_DARK)
        assert win.foldline.header.palette().color(QPalette.Window).lightness() < 100
        assert [widget.palette().color(QPalette.Window) for widget in shared_widgets] == shared_colours
        header = win.project_browser.titleBarWidget()
        assert header.palette().color(QPalette.Window).lightness() > 180
        assert header.label.palette().color(QPalette.WindowText).lightness() < 100
        assert win.viewport.scene.display_style.background == background and not win._is_dirty()
        # Startup and a fresh settings dialog both read the saved preference.
        theme.apply_theme(app)
        other = workspace()
        picker = PreferencesDialog(other)
        assert picker._titlebar_brightness.currentData() == theme.TITLE_DARK
        picker._titlebar_brightness.setCurrentIndex(picker._titlebar_brightness.findData(theme.TITLE_LIGHT))
        picker._window_temperature.setValue(6500)
        picker.reject()
        assert theme.saved_appearance() == theme.Appearance(theme.TITLE_DARK)
        picker = PreferencesDialog(other)
        picker._titlebar_brightness.setCurrentIndex(picker._titlebar_brightness.findData(theme.TITLE_LIGHT))
        picker.accept()
        app.processEvents()
        for window in (win, other):
            assert window.foldline.rail.palette().color(QPalette.Window).lightness() > 180
    finally:
        theme.apply_theme(app, previous)


def test_theme_switch_uses_one_workspace_layout(workspace):
    from views import theme

    app = QApplication.instance()
    previous = theme.saved_theme()
    try:
        theme.apply_theme(app, theme.FORMO)
        win = workspace()
        assert open_quietly(win, SAMPLE)
        win.resize(1672, 941)
        ui = win.foldline
        outliner = win.project_browser.outliner
        extrude = ui.rail.widgetForAction(win._tool_actions["pushpull"])
        extrude.click()
        canopy = next(group for group in win.viewport.scene.groups if group.name == "Canopy")
        win.viewport.scene.selection.add(canopy)
        ui.inspector.refresh()
        model = ui.header.findChild(QToolButton, "model_mode")
        tabs = win._scene_tabs.tabs
        status = win.statusBar()
        widgets = (ui.header, model, ui.command_tools, ui.rail, extrude,
                   tabs, win.viewport, outliner.search, outliner.tree,
                   ui.inspector.name, ui.inspector.material, *ui.inspector.choices,
                   status, status.model_tab, status.tabs, win._vcb_value)

        QTest.qWait(350)
        assert ui.inspector.name.isVisible() and ui.inspector.name.text() == "Canopy"
        bounds = [(widget.mapTo(win, QPoint()), widget.size()) for widget in widgets]
        for mode in (*theme.THEMES[1:], theme.FORMO):
            theme.apply_theme(app, mode)
            QTest.qWait(350)
            assert bounds == [(widget.mapTo(win, QPoint()), widget.size()) for widget in widgets], mode
            assert model.toolButtonStyle() == Qt.ToolButtonTextBesideIcon and not model.icon().isNull()
            assert tabs.underline_rect().height() == 4
            assert outliner._search_icon.isVisible() and extrude.isChecked()
    finally:
        theme.apply_theme(app, previous)


def test_theme_switch_preserves_shared_canvas_defaults_and_user_styles(workspace):
    from views import theme
    app = QApplication.instance()
    previous = theme.saved_theme()
    try:
        theme.apply_theme(app, theme.FORMO_CHARCOAL)
        win = workspace()
        style = win.viewport.scene.display_style
        assert style.background == theme.FORMO_CANVAS
        assert style.ground_grid and not style.sky
        theme.apply_theme(app, theme.Appearance(temperature=6500))
        assert win.viewport._effective_style().background == theme.canvas_colour() != style.background
        style.background = (.2, .4, .7)
        style.ground_grid = False
        for mode in theme.THEMES:
            theme.apply_theme(app, mode)
            assert style.background == (.2, .4, .7) and not style.ground_grid
            assert win.viewport._effective_style().background == (.2, .4, .7)
    finally:
        theme.apply_theme(app, previous)


def test_preferences_accent_repaints_selection(workspace):
    from PySide6.QtGui import QColor
    from views import theme
    from views.preferences_dialog import PreferencesDialog

    app = QApplication.instance()
    previous_theme, previous_accent = theme.saved_theme(), theme.saved_accent()
    try:
        theme.apply_theme(app, theme.FORMO_CHARCOAL)
        win = workspace()
        assert open_quietly(win, SAMPLE)
        ui = win.foldline
        tree = win.project_browser.outliner.tree
        extrude = ui.rail.widgetForAction(win._tool_actions["pushpull"])
        extrude.click()
        original_icon = extrude.icon().cacheKey()
        style = win.viewport.scene.display_style
        document_colour = style.modeling_colors.copy()

        settings = PreferencesDialog(win)
        settings._accent.setCurrentIndex(settings._accent.findData("red"))
        settings.accept()
        app.processEvents()

        assert theme.saved_accent() == "red" and extrude.isChecked()
        accent = theme.selection_accent()
        assert extrude.icon().cacheKey() != original_icon
        assert accent.fill in ui.rail.styleSheet() and accent.fill in tree.styleSheet()
        assert tree.selection_marker == QColor(accent.marker)
        assert win._scene_tabs.tabs.underline_color == QColor(accent.line)
        assert win.viewport._modeling_color("selected") == theme.modeling_accent()
        assert style.modeling_colors == document_colour
        style.modeling_colors["selected"] = (.2, .3, .4)
        assert win.viewport._modeling_color("selected") == (.2, .3, .4)
    finally:
        theme.save_accent(previous_accent)
        theme.apply_accent(app)
        theme.apply_theme(app, previous_theme)
