"""FORMO · 方墨 desktop workspace, backed by the model window's live commands."""
from __future__ import annotations

from PySide6.QtCore import QSettings, QSize, Qt, QTimer
from PySide6.QtGui import QColor
from PySide6.QtWidgets import (
    QApplication, QDockWidget, QGridLayout, QHBoxLayout, QLabel, QMainWindow,
    QMenu, QSizePolicy, QToolBar,
    QToolButton, QVBoxLayout, QWidget,
)

from core.branding import APP_NAME
from core.i18n import tr
from views.formo_icons import formo_icon
from views.icons import tool_icon, toolbar_icon_px
from views.ui_fonts import BRAND
from views import theme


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
        # Toolbars are user-dockable. Keep the caption above their entire area.
        title_region = QWidget(window)
        title_layout = QVBoxLayout(title_region)
        title_layout.setContentsMargins(0, 0, 0, 0)
        title_layout.setSpacing(0)
        menu_bar = window.menuBar()
        self.header = QToolBar(tr("Project"), title_region)
        # Old Qt layouts contain a dockable toolbar named "foldline_header".
        self.header.setObjectName("formo_titlebar")
        self.header.setMovable(False)
        self.header.setFloatable(False)
        self.header.setStyleSheet(
            "QToolBar {border:0; border-bottom:1px solid palette(midlight); padding:0;}"
            "QToolButton, QLabel {font-size:14px;}"
            "QToolButton {border:0; padding:5px 8px; border-radius:3px;}"
            "QToolButton::menu-indicator {width:0;}"
            f"QToolButton#foldline_brand {{font-family:'{BRAND}'; font-size:19px; font-weight:400;}}"
            "QToolButton#model_mode {border:1px solid palette(midlight);"
            "background:palette(base); font-weight:bold;}"
        )
        row = QWidget()
        row.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Preferred)
        self._header_grid = grid = QGridLayout(row)
        grid.setContentsMargins(12, 5, 12, 5)
        grid.setColumnStretch(0, 1)
        grid.setColumnStretch(2, 1)
        left, modes, right = QHBoxLayout(), QHBoxLayout(), QHBoxLayout()
        self._header_dividers = []
        for column, part in enumerate((left, modes, right)):
            grid.addLayout(part, 0, column)
            part.setSpacing(6)
        right.setSpacing(9)
        menus = QMenu(row)
        # Share the actual top-level menus, including menus added by plugins.
        menus.aboutToShow.connect(lambda: self._fill_menus(menus))
        self.brand = brand = button(APP_NAME, menu=menus)
        brand.setObjectName("foldline_brand")
        brand.setIcon(tool_icon("foldline"))
        brand.setIconSize(QSize(25, 25))
        brand.setSizePolicy(QSizePolicy.Fixed, QSizePolicy.Fixed)
        brand.setToolTip(tr("Main menu"))
        left.addWidget(brand)
        self._header_divider(left, padding=4)
        projects = QMenu(row)
        projects.aboutToShow.connect(lambda: self._fill_projects(projects))
        self.project = button("Project", menu=projects)
        self.project.setMaximumWidth(235)
        left.addWidget(self.project)
        self.state_mark = QLabel()
        left.addWidget(self.state_mark)
        self.state = QLabel()
        left.addWidget(self.state)
        left.addStretch()
        self._header_divider(modes, padding=4)
        model = button("Model", icon="model", slot=window._show_model)
        model.setObjectName("model_mode")
        model.setToolButtonStyle(Qt.ToolButtonTextBesideIcon)
        modes.addWidget(model)
        present = button("Present", icon="present", slot=window._act_clean_screen.trigger)
        present.setToolButtonStyle(Qt.ToolButtonTextBesideIcon)
        modes.addWidget(present)
        right.addStretch()
        search = button("Search", icon="search", slot=window._on_command_search)
        search.setToolButtonStyle(Qt.ToolButtonIconOnly)
        right.addWidget(search)
        self._header_divider(right, padding=10)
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
        self._header_divider(right, padding=3)
        right.addWidget(self.export)
        self._window_buttons = {}
        if window._windows_titlebar is not None:
            self._header_divider(right, padding=3)
            controls = QHBoxLayout()
            controls.setSpacing(0)
            for role, title, action in (
                    ("minimize", "Minimize", window.showMinimized),
                    ("maximize", "Maximize", self._toggle_maximized),
                    ("close", "Close", window.close)):
                control = button(title, slot=action)
                control.setObjectName(f"window_{role}")
                control.setToolButtonStyle(Qt.ToolButtonIconOnly)
                control.setIconSize(QSize(19, 19))
                control.setFixedSize(41, 42)
                controls.addWidget(control)
                self._window_buttons[role] = control
            right.addLayout(controls)
        self.header.addWidget(row)
        title_layout.addWidget(self.header)
        title_layout.addWidget(menu_bar)
        self.header.hide()
        window.setMenuWidget(title_region)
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
            "QToolButton {min-height:50px; padding:2px; font-size:13px;}")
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
        self.settings_docks = {}
        for key, (caption, panel, _) in window._model_settings.items():
            dock = QDockWidget(caption, window)
            dock.setObjectName("formo_settings_" + key)
            window.set_dock_icon(dock, key)
            body = QWidget(dock)
            layout = QVBoxLayout(body)
            layout.setContentsMargins(0, 0, 0, 0)
            if key != "styles":
                layout.addStretch()
            dock.setWidget(body)
            dock.hide()
            self.settings_docks[key] = dock
        self.inspector = None
        self.shortcut_actions = []
        from views.orientation_cube import OrientationCube
        self.cube = OrientationCube(window._doc_area, self.orient)

    def _header_divider(self, layout, *, padding):
        divider = QWidget()
        divider.setFixedSize(2 * padding + 1, 34)
        line = QWidget(divider)
        line.setGeometry(padding, 0, 1, divider.height())
        line.setStyleSheet("background:palette(midlight);")
        line.setAttribute(Qt.WA_StyledBackground)
        layout.addWidget(divider)
        divider.hide()
        self._header_dividers.append(divider)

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
        btn.setIcon(formo_icon(key))
        if caption:
            btn.setText(caption)

    def refresh_icons(self):
        self.accent = theme.selection_accent()
        charcoal = theme.charcoal_header()
        for btn in self._tool_buttons:
            self._refresh_button(btn)
        for btn in self.header.findChildren(QToolButton):
            if btn.objectName() == "foldline_brand":
                btn.setIcon(formo_icon("foldline", brand_ink=theme.formo_header_ink()))
                continue
            key = btn.property("foldline_icon")
            if key:
                btn.setIcon(formo_icon(key, light_ink=charcoal))
                btn.setIconSize(QSize(26, 26))
        self.sync_window_buttons()
        if hasattr(self, "active"):
            self.update_metrics()
            if self.inspector is not None:
                self.inspector.refresh_colours()
            if self.active:
                self.window.project_browser.outliner.refresh_search_palette()
            self.window._refresh_vcb()

    def _toggle_maximized(self):
        if self.window.isMaximized():
            self.window.showNormal()
        else:
            self.window.showMaximized()

    def sync_window_buttons(self):
        if not self._window_buttons:
            return
        charcoal = theme.charcoal_header()
        maximized = self.window.isMaximized()
        for role, btn in self._window_buttons.items():
            icon = "restore" if role == "maximize" and maximized else role
            btn.setIcon(formo_icon(f"window_{icon}", light_ink=charcoal))
        maximize = self._window_buttons["maximize"]
        label = tr("Restore" if maximized else "Maximize")
        maximize.setToolTip(label)
        maximize.setAccessibleName(label)

    def update_metrics(self):
        win = self.window
        compact = self.active and win.width() < 1450
        # At the reference window size eight tools share the left edge.
        # Short windows condense the same strip before Qt needs its overflow.
        height = max(38, min(86, (win.height() - 192) // 8 - 8)) if self.active else 50
        lead = max(0, min(12, (win.height() - 740) // 12)) if self.active else 0
        pad = max(2, min(10, (win.height() - 680) // 25)) if self.active else 2
        default_rail_px = max(27, min(48, (win.height() - 330) // 12)) if self.active else 25
        charcoal = theme.charcoal_header()
        accent = self.accent
        metrics = (self.active, charcoal, accent, compact, height, lead, pad, default_rail_px)
        if metrics == self._metrics:
            return
        previous = self._metrics
        self._metrics = metrics
        self.rail_lead.setFixedHeight(lead)
        self.rail_lead_action.setVisible(lead > 0)
        leading = "right" if self.rail.isRightToLeft() else "left"
        selected = accent.style(leading)
        selection_border = theme.FORMO_SELECTION_BORDER
        tool_selection = f"QToolButton:checked {{{selected}}}"
        self.rail.setStyleSheet(self._base_rail + (
            "QToolBar {padding:25px 12px 6px; spacing:1px;}"
            f"QToolButton {{min-height:{height - pad - 8}px;"
            f"padding:{pad // 2}px 0 1px; font-size:20px; font-weight:500;"
            f"border:1px solid transparent; {selection_border}}}"
            f'QToolButton[drawingTool="true"] {{min-height:{height - pad - 4}px;'
            f"padding:{pad}px 0 {pad * 3 // 5}px;}}"
            "QToolButton:pressed:!checked {background:transparent; border-color:transparent;}"
            + tool_selection
            if self.active else ""))
        # Use a larger drawing at the default icon setting; explicit user
        # sizes are shared with the rest of the application.
        if QSettings().contains("ui/toolbar_icon_px"):
            rail_px = command_px = toolbar_icon_px()
        else:
            rail_px, command_px = default_rail_px, 36 if self.active else 22
        self.rail.setIconSize(QSize(rail_px, rail_px))
        self.command_tools.setIconSize(QSize(command_px, command_px))
        # Qt reapplies stylesheet widths when changing the palette. Let the
        # widgets own their shared width so longer captions still fit afterwards.
        rail_buttons = [btn for btn in self._tool_buttons if btn.parentWidget() is self.rail]
        rail_minimum = 107 if self.active else 70
        rail_button_width = max(rail_minimum, *(btn.sizeHint().width() for btn in rail_buttons))
        for btn in rail_buttons:
            btn.setFixedWidth(rail_button_width)
        if previous is not None and previous[:4] == metrics[:4]:
            return
        self.project.setMaximumWidth(285 if self.active else 235)
        self.project.setMinimumWidth(110 if self.active else 0)
        for action in (self.share, self.export):
            action.setToolButtonStyle(Qt.ToolButtonIconOnly if compact
                                      else Qt.ToolButtonTextBesideIcon)
        brand_px = 32 if compact else 40
        self.brand.setIconSize(QSize(brand_px, brand_px))
        header_style = self._base_header
        if self.active:
            trailing = "left" if leading == "right" else "right"
            text_px, brand_text_px = (18, 23) if compact else (20, 30)
            header_style += (
                f"QToolButton, QLabel {{font-size:{text_px}px;}}"
                "QToolButton {padding:4px 10px;}"
                f"QToolButton#foldline_brand {{font-size:{brand_text_px}px;"
                f"padding-{leading}:14px; padding-{trailing}:4px;}}"
                "QToolButton#model_mode {background:transparent; border-color:transparent;"
                f"border-radius:0; border-bottom:2px solid {theme.formo_header_ink()};}}")
        if charcoal:
            header_style += "QToolBar {border-bottom-color:transparent;}"
        if self._window_buttons:
            hover = "#514e48" if charcoal else "#deddda"
            close_hover = "#81333c" if charcoal else "#f7dada"
            header_style += (
                "QToolButton#window_minimize, QToolButton#window_maximize,"
                " QToolButton#window_close {padding:0; border:1px solid transparent;}"
                "QToolButton#window_minimize:hover, QToolButton#window_maximize:hover,"
                f" QToolButton#window_close:hover {{background:{hover};}}"
                f"QToolButton#window_close:hover {{background:{close_hover};}}"
                "QToolButton#window_minimize:focus, QToolButton#window_maximize:focus,"
                f" QToolButton#window_close:focus {{border-color:{theme.formo_header_ink()};}}")
        self._header_grid.setContentsMargins(12, 4 if self.active else 5, 12, 3 if self.active else 5)
        # Let the project use its preferred width before the right-side spacer expands.
        self._header_grid.setColumnStretch(0, 0 if compact else 1)
        inset = 8 if self.active else 0
        margins = (0, 0, inset, 0) if self.state.isRightToLeft() else (inset, 0, 0, 0)
        self.state.setContentsMargins(*margins)
        for divider in self._header_dividers:
            divider.setVisible(self.active)
        self.header.setStyleSheet(header_style)
        self.brand.setMinimumWidth(self.brand.sizeHint().width())
        win._schedule_dock_tabs()
        QTimer.singleShot(0, win, win._place_sidebar_handle)
        if hasattr(win, "_vcb_value"):
            win._refresh_vcb()
        command_style = self._base_commands
        if self.active:
            spacing, padding = (7, 7) if compact else (12, 13)
            command_style += (f"QToolBar {{padding:7px; spacing:{spacing}px;}}"
                              f"QToolButton {{padding:5px {padding - 2}px;"
                              f"{selection_border}}}" + tool_selection)
        self.command_tools.setStyleSheet(command_style)
        win._scene_tabs.bottom_border = self.active
        win._scene_tabs.update()
        tabs = win._scene_tabs.tabs
        tabs.setMinimumHeight(44 if self.active else 0)
        tabs.set_formo_selection(self.command_tools if self.active else None)
        tab_selection = (
            f"QTabBar::tab {{ {selection_border} }}"
            f"QTabBar::tab:selected {{ {selected} }}"
            if self.active else "")
        project_tabs = win._project_tabs.tabs
        project_tabs.set_formo_selection(self.command_tools if self.active else None)
        project_tabs.setStyleSheet(tab_selection)
        win._project_tabs.views_button.setStyleSheet(
            f"QToolButton {{ {selection_border} }}{tool_selection}" if self.active else "")
        win._layout_picker.selection = accent if self.active else None
        status = win.statusBar()
        status.setMinimumHeight(48 if self.active else 0)
        sheet_tabs = (
            "QTabBar::tab {font-size:16px; padding:5px 10px; min-height:22px;"
            "background:palette(base); border:1px solid palette(midlight); border-radius:3px;}"
            "QTabBar::tab:selected {font-weight:500; color:palette(text);}"
            if self.active else "")
        status.tabs.setStyleSheet(sheet_tabs)
        status.model_tab.setStyleSheet(sheet_tabs + (
            f"QTabBar::tab {{margin-{leading}:9px;}}" if self.active else ""))
        tab_font = 20 if self.active else 14
        tabs.setStyleSheet(
            f"QTabBar {{font-size:{tab_font}px;}}"
            "QTabBar::tab {border:0; background:transparent; padding:3px 19px;}"
            "QTabBar::tab:selected {font-weight:bold;}" + tab_selection
            if self.active else "")
        outliner = win.project_browser.outliner
        edge = "right" if outliner.tree.isRightToLeft() else "left"
        outliner.tree.selection_marker = QColor(accent.marker) if self.active else None
        outliner.tree.setStyleSheet(
            "QTreeView {border:0; background:palette(window); font-size:18px;}"
            f"QTreeView::item {{height:31px; padding-{edge}:8px;}}"
            "QTreeView::item:hover:!selected {background:transparent;}"
            f"QTreeView::item:selected {{background:{accent.fill}; color:palette(text);}}"
            "QTreeView::branch:selected {background:palette(window);}"
            if self.active else "")
        if self.inspector is not None:
            outliner.layout().setStretchFactor(self.inspector, 3 if self.active else 2)

    def preferred_panel_width(self):
        return max(300, min(400, round(self.window.width() * .24)))

    def style_new_scene(self):
        if self.active:
            style = self.window.viewport.scene.display_style
            style.sky = False
            style.ground = False
            style.background = theme.FORMO_CANVAS
            style.ground_grid = True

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
        dirty = not empty and (win._is_dirty() or doc.path is None)
        self.state_mark.setVisible(not empty)
        if not empty:
            state_key = "state_dirty" if dirty else "state_saved"
            self.state_mark.setPixmap(formo_icon(state_key, light_ink=theme.charcoal_header()).pixmap(16, 16))
        self.state.setText("" if empty else tr("Unsaved") if dirty else tr("Saved"))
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
            for bar in (self.commands, self.rail):
                bar.setVisible(on)
        self.header.setVisible(on or win._windows_titlebar is not None)
        win.menuBar().setVisible(not on)
        self._place_settings_widgets(on)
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
        win.panels_toolbar.hide()
        win._photo_toolbar.hide()
        win.addToolBar(Qt.LeftToolBarArea, self.rail)
        for bar in (self.header, self.commands, self.rail):
            bar.show()

    def _place_settings_widgets(self, on):
        win = self.window
        if on:
            win.panels_toolbar.hide()
            if win._styles_window is not None:
                win._styles_window.hide()
        for key, (_, panel, legacy_layout) in win._model_settings.items():
            dock = self.settings_docks[key]
            if on:
                dock.widget().layout().insertWidget(0, panel)
            else:
                host = dock.parentWidget()
                if isinstance(host, QMainWindow):
                    host.removeDockWidget(dock)
                dock.setParent(win)
                if legacy_layout is not None:
                    legacy_layout.addWidget(panel)
                elif win._styles_window is not None:
                    win._styles_window.layout().addWidget(panel)

    def seat_settings_docks(self):
        win = self.window
        area = Qt.RightDockWidgetArea
        anchor = next((d for d in (win.project_browser, *win._side_docks(area))
                       if win.dockWidgetArea(d) == area), None)
        for dock in self.settings_docks.values():
            if win.dockWidgetArea(dock) != Qt.NoDockWidgetArea:
                continue
            win.addDockWidget(area, dock)
            if anchor is None:
                anchor = dock
            else:
                win.tabifyDockWidget(anchor, dock)

    def arrange_panels(self):
        win = self.window
        self.seat_settings_docks()
        settings = set(self.settings_docks.values())
        for dock in win._sidebar_docks():
            dock.setVisible(dock is win.project_browser or dock in settings)
        win.project_browser.raise_()
        win.resizeDocks([win.project_browser], [self.preferred_panel_width()], Qt.Horizontal)
