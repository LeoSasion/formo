"""FORMO · 方墨 desktop workspace, backed by the model window's live commands."""
from __future__ import annotations

from PySide6.QtCore import QSettings, QSize, Qt
from PySide6.QtWidgets import (
    QApplication, QDockWidget, QGridLayout, QHBoxLayout, QLabel, QMainWindow,
    QMenu, QSizePolicy, QToolBar,
    QToolButton, QWidget,
)

from core.branding import APP_NAME
from core.i18n import tr
from views.formo_icons import formo_icon
from views.icons import tool_icon, toolbar_icon_px
from views import theme


_ORIGINAL_CANVAS = (0.946, 0.935, 0.917)


def button(label, *, icon=None, menu=None, slot=None):
    control = QToolButton()
    control.setAutoRaise(True)
    control.setText(tr(label))
    control.setAccessibleName(tr(label))
    control.setToolTip(tr(label))
    control.setFocusPolicy(Qt.StrongFocus)
    control.setToolButtonStyle(Qt.ToolButtonTextBesideIcon)
    if icon is not None:
        control.setIcon(tool_icon(icon))
        control.setProperty("foldline_icon", icon)
    if menu is not None:
        control.setMenu(menu)
        control.setPopupMode(QToolButton.InstantPopup)
    if slot is not None:
        control.clicked.connect(slot)
    return control


class FormoWorkspace:
    def __init__(self, window):
        self.window = window
        self.header = QToolBar(tr("Project"), window)
        self.header.setObjectName("foldline_header")
        self.header.setMovable(False)
        self.header.setAllowedAreas(Qt.TopToolBarArea)
        self.header.setStyleSheet(
            "QToolBar {border:0; border-bottom:1px solid palette(midlight); padding:0;}"
            "QToolButton, QLabel {font-size:14px;}"
            "QToolButton {border:0; padding:5px 8px; border-radius:3px;}"
            "QToolButton::menu-indicator {width:0;}"
            "QToolButton#foldline_brand {font-size:19px; font-weight:600;}"
            "QToolButton#model_mode {border:1px solid palette(midlight);"
            "background:palette(base); font-weight:bold;}"
        )
        row = QWidget()
        row.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Preferred)
        grid = QGridLayout(row)
        grid.setContentsMargins(12, 5, 12, 5)
        grid.setColumnStretch(0, 1)
        grid.setColumnStretch(2, 1)
        left, modes, right = QHBoxLayout(), QHBoxLayout(), QHBoxLayout()
        for column, part in enumerate((left, modes, right)):
            grid.addLayout(part, 0, column)
            part.setSpacing(6)
        menus = QMenu(row)
        # Share the actual top-level menus, including menus added by plugins.
        menus.aboutToShow.connect(lambda: self._fill_menus(menus))
        brand = button(APP_NAME, menu=menus)
        brand.setObjectName("foldline_brand")
        brand.setIcon(tool_icon("foldline"))
        brand.setIconSize(QSize(25, 25))
        brand.setToolTip(tr("Main menu"))
        left.addWidget(brand)
        projects = QMenu(row)
        projects.aboutToShow.connect(lambda: self._fill_projects(projects))
        self.project = button("Project", menu=projects)
        self.project.setMaximumWidth(235)
        left.addWidget(self.project)
        self.state = QLabel()
        left.addWidget(self.state)
        left.addStretch()
        model = button("Model", icon="view_iso", slot=window._show_model)
        model.setObjectName("model_mode")
        modes.addWidget(model)
        modes.addWidget(button("Present", icon="present", slot=window._act_clean_screen.trigger))
        right.addStretch()
        search = button("Search", icon="zoom", slot=window._on_command_search)
        search.setToolButtonStyle(Qt.ToolButtonIconOnly)
        right.addWidget(search)
        share = QMenu(row)
        copy_path = share.addAction(tr("Copy saved file path"))
        copy_path.triggered.connect(self._copy_path)
        share.aboutToShow.connect(lambda: copy_path.setEnabled(
            window._current_path is not None and not window.is_empty()))
        share.addAction(tr("Export shareable 3D model (.glb)…"),
                        window._on_export_glb)
        self.share = button("Share", icon="share_model", menu=share)
        self.export = button("Export", icon="file_export", menu=window._export_menu)
        right.addWidget(self.share)
        right.addWidget(self.export)
        self.header.addWidget(row)
        window.addToolBar(Qt.TopToolBarArea, self.header)
        self.header.hide()
        # Top toolbar rows span the whole window. A top dock lives inside
        # the side toolbar, but still spans the viewport and the inspector.
        self.commands = QDockWidget(tr("Commands"), window)
        self.commands.setObjectName("foldline_command_row")
        self.commands.setAllowedAreas(Qt.TopDockWidgetArea)
        self.commands.setFeatures(QDockWidget.NoDockWidgetFeatures)
        title = QWidget(self.commands)
        title.setFixedHeight(0)
        self.commands.setTitleBarWidget(title)
        self.command_tools = QToolBar(tr("Commands"), self.commands)
        self.command_tools.setMovable(False)
        self.command_tools.setIconSize(QSize(22, 22))
        self.command_tools.setStyleSheet(
            "QToolBar {padding:4px 10px; spacing:5px; border-bottom:1px solid palette(midlight);}"
            "QToolButton {padding:4px 6px;}")
        for action, icon in ((window._act_new, "new_file"), (window._act_open, "open_folder")):
            action.setIcon(tool_icon(icon))
            window._icon_actions.append((action, icon))
        groups = ((window._act_new, window._act_open, window._act_save_tb),
                  (window._undo_action, window._redo_action),
                  tuple(window._tool_actions[k] for k in ("offset", "flip", "section", "scale")),
                  (window._act_camera_settings, window._act_zoom_extents),
                  (window._view_actions["iso"], window._view_actions["top"]))
        self._tool_buttons = {}
        action_icons = dict(window._icon_actions)
        for group in groups:
            if self.command_tools.actions():
                self.command_tools.addSeparator()
            for action in group:
                self._add_tool(self.command_tools, action, action_icons[action])
        self.commands.setWidget(self.command_tools)
        # MainWindow reserves the top-area enum as a routing key for floating
        # side panels. Seat this fixed row in Qt's actual top dock area.
        QMainWindow.addDockWidget(window, Qt.TopDockWidgetArea, self.commands)
        self.commands.hide()

        self.rail = QToolBar(tr("Modeling tools"), window)
        self.rail.setObjectName("foldline_tools")
        self.rail.setAllowedAreas(Qt.LeftToolBarArea | Qt.RightToolBarArea)
        self.rail.setMovable(False)
        self.rail.setToolButtonStyle(Qt.ToolButtonTextUnderIcon)
        self.rail.setIconSize(QSize(25, 25))
        self.rail.setStyleSheet(
            "QToolBar {padding:5px 3px; spacing:3px; border-right:1px solid palette(midlight);}"
            "QToolButton {min-width:64px; min-height:50px; padding:2px; font-size:13px;}"
            "QToolButton:checked {background:#f8decb; color:#923706; border:1px solid #da9b73;}")
        self.rail_lead = QWidget()
        self.rail_lead_action = self.rail.addWidget(self.rail_lead)
        for key, name in (("select","Select"), ("line","Line"), ("rectangle","Rectangle"),
                          ("pushpull","Extrude"), ("move","Move"), ("rotate","Rotate"),
                          ("tape","Measure"), ("orbit","Orbit")):
            action = (window._nav_actions if key == "orbit" else window._tool_actions)[key]
            self._add_tool(self.rail, action, key, tr(name))
        self._base_header = self.header.styleSheet()
        self._base_rail = self.rail.styleSheet()
        self._base_commands = self.command_tools.styleSheet()
        self._metrics = None
        self.refresh_icons()
        window.addToolBar(Qt.LeftToolBarArea, self.rail)
        self.rail.hide()
        self.quick_views = QWidget()
        layout = QHBoxLayout(self.quick_views)
        layout.setContentsMargins(6, 0, 0, 0)
        layout.setSpacing(2)
        for key, label in (("iso", "Perspective"), ("top", "Plan"), ("front", "Elevation")):
            layout.addWidget(button(label, slot=lambda _on, k=key: self.orient(k)))
        layout.addWidget(button("+", slot=window._add_scene_from_tabs))
        layout.addStretch()
        window._doc_area.layout().insertWidget(1, self.quick_views)
        self.quick_views.hide()
        self.active = False
        self.inspector = None
        self.shortcut_actions = []
        from views.orientation_cube import OrientationCube
        self.cube = OrientationCube(window._doc_area, self.orient)

    def _add_tool(self, bar, action, key, caption=None):
        bar.addAction(action)
        btn = bar.widgetForAction(action)
        if caption and key in ("select", "line", "rectangle", "pushpull"):
            btn.setProperty("drawingTool", True)
        self._tool_buttons[btn] = (action, key, caption)
        # Qt recopies the shared action's icon and text when its state changes.
        action.changed.connect(lambda: self._refresh_button(btn))

    def _refresh_button(self, btn):
        action, key, caption = self._tool_buttons[btn]
        light_ink = bool(caption and theme.charcoal_chrome())
        btn.setIcon(formo_icon(key, light_ink=light_ink))
        if caption:
            btn.setText(caption)

    def refresh_icons(self):
        charcoal = theme.charcoal_chrome()
        for btn in self._tool_buttons:
            self._refresh_button(btn)
        for btn in self.header.findChildren(QToolButton):
            if btn.objectName() == "foldline_brand":
                btn.setIcon(formo_icon("foldline"))
                btn.setIconSize(QSize(40, 40))
                continue
            key = btn.property("foldline_icon")
            if key:
                model = btn.objectName() == "model_mode"
                btn.setIcon(formo_icon("model" if model else key, light_ink=charcoal and not model))
                btn.setIconSize(QSize(26, 26))
        if hasattr(self, "active"):
            self.update_metrics()

    def update_metrics(self):
        win = self.window
        # At the reference window size eight tools share the left edge.
        # Short windows condense the same strip before Qt needs its overflow.
        width = max(54, min(98, round(win.width() * .077) - 31)) if self.active else 64
        height = max(38, min(86, (win.height() - 192) // 8 - 8)) if self.active else 50
        lead = max(0, min(12, (win.height() - 740) // 12)) if self.active else 0
        pad = max(2, min(10, (win.height() - 680) // 25)) if self.active else 2
        default_rail_px = max(27, min(48, (win.height() - 330) // 12)) if self.active else 25
        charcoal = theme.charcoal_chrome()
        metrics = (self.active, theme.formo_warm_chrome(), charcoal, width, height, lead, pad, default_rail_px)
        if metrics == self._metrics:
            return
        previous = self._metrics
        self._metrics = metrics
        self.rail_lead.setFixedHeight(lead)
        self.rail_lead_action.setVisible(lead > 0)
        self.rail.setStyleSheet(self._base_rail + (
            "QToolBar {padding:21px 12px 6px;}"
            f"QToolButton {{min-width:{width}px; min-height:{height - pad - 6}px;"
            f"padding:{pad // 2}px 2px 1px;"
            "font-family:'Segoe UI'; font-size:19px;}"
            f'QToolButton[drawingTool="true"] {{min-height:{height - pad - 4}px;'
            f"padding:{pad}px 2px {pad * 3 // 5}px;}}"
            "QToolButton:checked {background:#fddecc; color:#bf3b06; font-weight:600;"
            "border:1px solid transparent; border-radius:6px;}"
            if self.active else ""))
        # Use a larger drawing at the default icon setting; explicit user
        # sizes are shared with the rest of the application.
        if QSettings().contains("ui/toolbar_icon_px"):
            rail_px = command_px = toolbar_icon_px()
        else:
            rail_px, command_px = default_rail_px, 36 if self.active else 22
        self.rail.setIconSize(QSize(rail_px, rail_px))
        self.command_tools.setIconSize(QSize(command_px, command_px))
        if previous is not None and previous[:3] == metrics[:3]:
            return
        self.project.setMaximumWidth(285 if self.active else 235)
        header_style = self._base_header
        if self.active:
            header_style += (
                "QToolButton, QLabel {font-family:'Segoe UI'; font-size:20px;}"
                "QToolButton {padding:4px 10px;} QToolButton#foldline_brand {font-size:29px; font-weight:700;}")
        if charcoal:
            header_style += "QToolBar {border-bottom-color:transparent;}"
        self.header.setStyleSheet(header_style)
        self.command_tools.setStyleSheet(self._base_commands + (
            "QToolBar {padding:7px; spacing:12px;} QToolButton {padding:5px 13px;}"
            if self.active else ""))
        win._scene_tabs.tabs.setMinimumHeight(44 if self.active else 0)
        win.statusBar().setMinimumHeight(48 if self.active else 0)
        tab_font = "font-family:'Segoe UI'; font-size:20px;" if self.active else "font-size:14px;"
        win._scene_tabs.tabs.setStyleSheet(
            f"QTabBar {{{tab_font}}}"
            f"QTabBar::tab {{border:0; background:transparent; padding:3px {22 if self.active else 16}px;}}"
            "QTabBar::tab:selected {font-weight:bold;}" if self.active else "")
        font, row = (18, 31) if self.active else (13, 24)
        win.project_browser.outliner.tree.setStyleSheet(
            f"QTreeView {{border:0; background:palette(window); font-size:{font}px;}}"
            f"QTreeView::item {{height:{row}px;}}"
            "QTreeView::item:selected {background:#fddecc; color:#993708;}" if self.active else "")
        if self.inspector is not None:
            self.inspector.set_formo_layout(self.active)
            win.project_browser.outliner.layout().setStretchFactor(self.inspector, 3 if self.active else 2)
        if self.active and theme.formo_warm_chrome():
            # Switching appearance can also be the first thing done in a new
            # window. Adopt the calibrated canvas only for untouched defaults.
            for doc in win.documents():
                if win._doc_is_blank(doc):
                    style = doc.viewport.scene.display_style
                    if (not style.sky and style.ground is False
                            and style.background == _ORIGINAL_CANVAS and not style.ground_grid):
                        style.background = theme.FORMO_CANVAS
                        style.ground_grid = True
                        doc.viewport.update()

    def preferred_panel_width(self):
        return max(300, min(390, round(self.window.width() * .23)))

    def style_new_scene(self):
        if self.active:
            style = self.window.viewport.scene.display_style
            style.sky = False
            style.ground = False
            if theme.formo_warm_chrome():
                style.background = theme.FORMO_CANVAS
                style.ground_grid = True
            else:
                style.background = _ORIGINAL_CANVAS

    def sync_cube(self):
        win = self.window
        vp = win.viewport
        if (self.active and not win.is_empty() and win._workspace is None
                and not win._act_clean_screen.isChecked() and vp.isVisible()
                and win._active_view() is vp):
            self.cube.follow(vp)
        else:
            self.cube.hide()

    def refresh_shortcuts(self):
        from views.clean_screen import keep_shortcuts_alive, release_shortcuts
        release_shortcuts(self.window, self.shortcut_actions)
        self.shortcut_actions = keep_shortcuts_alive(self.window) if self.active else []

    def _copy_path(self):
        path = self.window._current_path
        if path is not None:
            QApplication.clipboard().setText(str(path))

    def _fill_menus(self, menu):
        menu.clear()
        menu.addActions(self.window.menuBar().actions())

    def _fill_projects(self, menu):
        win = self.window
        menu.clear()
        for doc in win.documents():
            item = menu.addAction(doc.display_name())
            item.setCheckable(True)
            item.setChecked(doc is win.active_document())
            item.triggered.connect(lambda _on, d=doc: win.activate_document(d))
        menu.addSeparator()
        menu.addActions([win._act_new, win._act_open, win._act_save_tb])
        if not win.is_empty():
            menu.addAction(tr("Close project"), lambda: win.close_document(win.active_document()))

    def orient(self, key):
        self.window._set_projection("perspective" if key == "iso" else "parallel")
        self.window._on_standard_view(key)

    def update_document(self):
        win = self.window
        doc = win.active_document()
        empty = win.is_empty()
        title = (win._workspace.title() if win._workspace is not None
                 else doc.display_name())
        label = tr("Project") if empty else title
        self.project.setToolTip(label)
        available = self.project.maximumWidth() - 40
        self.project.setText(self.project.fontMetrics().elidedText(label, Qt.ElideMiddle, available) + "  ▾")
        self.state.setText("" if empty else tr("Unsaved") if
                           win._is_dirty() or doc.path is None else "✓ " + tr("Saved"))
        self.export.setEnabled(not empty)
        self.share.setEnabled(not empty)
        if self.active:
            if self.inspector is not None:
                self.inspector.queue_refresh()
            if self._document_count != len(win._documents) or self._empty != empty:
                self._document_count = len(win._documents)
                self._empty = empty
                win._sync_project_tabs_bar()

    def set_active(self, on, *, restore_visibility=True):
        win = self.window
        self.active = on
        self._document_count = 0
        self._empty = False
        if restore_visibility:
            for bar in (self.header, self.commands, self.rail):
                bar.setVisible(on)
        win.menuBar().setVisible(not on)
        layout = win._doc_area.layout()
        layout.removeWidget(win._scene_tabs)
        if on:
            layout.insertWidget(layout.indexOf(win._doc_stack), win._scene_tabs)
            win._scene_tabs.setMinimumHeight(32)
        else:
            layout.addWidget(win._scene_tabs)
            win._scene_tabs.setMinimumHeight(0)
        self.quick_views.hide()
        if not on:
            self.cube.hide()
        browser = win.project_browser
        if on and self.inspector is None:
            from views.formo_inspector import SelectionInspector
            self.inspector = SelectionInspector(win)
            browser.outliner.layout().addWidget(self.inspector, 2)
        if self.inspector is not None:
            self.inspector.setVisible(on)
            browser.setWindowTitle(tr("Outliner") if on else tr("Browser"))
            browser.outliner.set_compact(on)
        self.update_metrics()
        win._sync_project_tabs_bar()
        win._refresh_scene_tabs()
        self.refresh_shortcuts()

    def arrange_toolbars(self):
        win = self.window
        for bar in win.toolbars.values():
            bar.hide()
        panels = win.findChild(QToolBar, "panels_toolbar")
        if panels is not None:
            panels.hide()
        win._photo_toolbar.hide()
        win.addToolBar(Qt.TopToolBarArea, self.header)
        win.addToolBar(Qt.LeftToolBarArea, self.rail)
        for bar in (self.header, self.commands, self.rail):
            bar.show()

    def arrange_panels(self):
        win = self.window
        for dock in win._sidebar_docks():
            dock.setVisible(dock is win.project_browser)
        win.project_browser.raise_()
        win.resizeDocks([win.project_browser], [self.preferred_panel_width()], Qt.Horizontal)
