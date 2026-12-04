"""Selection fields and document swatches below the model browser."""
from __future__ import annotations

from itertools import islice

from views.icons import tool_icon
from PySide6.QtCore import QRect, QSize, Qt, QTimer
from PySide6.QtGui import QIcon, QPainter, QPen
from PySide6.QtWidgets import (QFormLayout, QHBoxLayout, QLabel, QLineEdit,
                               QSizePolicy, QToolButton, QVBoxLayout, QWidget)

from core.group import Group, frame_axes, group_frame, oriented_bounds, placement_points
from core.group_scale import group_scale, scale_command
from core.history import RenameGroupCommand
from core.i18n import tr
from core.units import format_length, model_units_of, parse
from views import theme
from views.formo_icons import disclosure_icon
from views.icons import mark_pixmap
from views.outliner import MaterialPopup, _paint_icon
from views.tray import _Section
from views.ui_fonts import set_measurement_font


def _material_swatch(paint, size, ink):
    swatch = _paint_icon(paint, size - 6)
    pixmap = mark_pixmap(size)
    painter = QPainter(pixmap)
    swatch.paint(painter, QRect(3, 3, size - 6, size - 6))
    painter.setPen(QPen(ink, 0.65))
    painter.setBrush(Qt.NoBrush)
    painter.drawRect(QRect(3, 3, size - 7, size - 7))
    painter.end()
    return QIcon(pixmap)


class _SwatchButton(QToolButton):
    """Paint the selection behind the caption of the native tool button."""

    selection = None

    def paintEvent(self, event):  # noqa: N802
        if self.isChecked() and self.selection is not None:
            metrics = self.fontMetrics()
            width = min(self.width(), metrics.horizontalAdvance(self.text()) + 12)
            caption = QRect(0, 0, width, metrics.height() + 2)
            caption.moveCenter(self.rect().center())
            caption.moveBottom(self.rect().bottom() - 2)
            painter = QPainter(self)
            self.selection.paint(painter, caption, self.layoutDirection())
            painter.end()
        super().paintEvent(event)


class SelectionInspector(QWidget):
    def __init__(self, window):
        super().__init__()
        self.window = window
        self.group = None
        self._geometry_key = None
        self._paint = None
        self._swatch_key = None
        self.setObjectName("foldline_inspector")
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(5)
        entity = QWidget()
        col = QVBoxLayout(entity)
        col.setContentsMargins(12, 7, 0, 8)
        self.summary = QLabel()
        self.summary.setWordWrap(True)
        col.addWidget(self.summary)
        self.fields = QWidget()
        form = QFormLayout(self.fields)
        form.setContentsMargins(0, 0, 0, 0)
        form.setVerticalSpacing(6)
        form.setHorizontalSpacing(66)
        form.setFieldGrowthPolicy(QFormLayout.AllNonFixedFieldsGrow)
        self.name = QLineEdit()
        self.name.editingFinished.connect(self._rename)
        form.addRow(tr("Name"), self.name)
        self.dimensions = []
        for axis, caption in enumerate(("Width", "Depth", "Height")):
            edit = QLineEdit()
            set_measurement_font(edit)
            edit.editingFinished.connect(lambda k=axis: self._resize(k))
            form.addRow(tr(caption), edit)
            self.dimensions.append(edit)
        self.material = QToolButton()
        self.material.setObjectName("foldline_material")
        self.material.setToolButtonStyle(Qt.ToolButtonTextBesideIcon)
        self.material.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Fixed)
        self.material.clicked.connect(self._choose_material)
        form.addRow(tr("Material"), self.material)
        col.addWidget(self.fields)
        self._entity_section = _Section(tr("Entity info"), entity, settings_key="FoldlineEntity",
                                        full_width=True)
        layout.addWidget(self._entity_section)
        swatches = QWidget()
        self.row = QHBoxLayout(swatches)
        self.row.setContentsMargins(11, 8, 0, 8)
        self.row.setSpacing(6)
        self.choices = []
        for index in range(4):
            b = _SwatchButton()
            b.setObjectName("formo_swatch")
            b.setAutoRaise(True)
            b.setCheckable(True)
            b.setToolButtonStyle(Qt.ToolButtonTextUnderIcon)
            b.setIconSize(QSize(62, 62))
            b.clicked.connect(lambda _on, i=index: self._pick(i))
            self.row.addWidget(b)
            self.choices.append(b)
        self.more = QToolButton()
        self.more.setIcon(tool_icon("panel_options"))
        self.more.setAccessibleName(tr("Material library"))
        self.more.setToolTip(tr("Material library"))
        self.more.clicked.connect(self._show_library)
        self.row.addWidget(self.more)
        self.row.addStretch()
        self._material_section = _Section(tr("Materials"), swatches, settings_key="FoldlineMaterials",
                                          full_width=True)
        layout.addWidget(self._material_section)
        layout.addStretch()
        # Selection changes can arrive while the GL viewport paints. Lay out
        # fields after that frame, collapsing a burst to one refresh.
        self.timer = QTimer(self)
        self.timer.setSingleShot(True)
        self.timer.timeout.connect(self.refresh)
        self.refresh_colours()

    def refresh_colours(self):
        self.accent = theme.selection_accent()
        rtl = self.isRightToLeft()
        chevron = disclosure_icon(rtl)
        self._entity_section.set_disclosure_icon(chevron)
        self._material_section.set_disclosure_icon(chevron)
        for button in self.choices:
            button.selection = self.accent
        self.setStyleSheet(
            "QLabel, QLineEdit, QToolButton {font-size:18px;}"
            "QLineEdit {min-height:24px;}"
            "QToolButton#section_toggle {font-size:21px;}"
            "QToolButton#foldline_material {text-align:left; padding:3px 6px;}"
            "QLineEdit, QToolButton#foldline_material {background:transparent;"
            "border:1px solid transparent; border-radius:0;"
            f"border-bottom-color:{theme.formo_colours()['edge']};}}"
            "QLineEdit:focus, QToolButton#foldline_material:focus "
            f"{{border-color:{self.accent.marker};}}"
            "QToolButton#formo_swatch {padding:1px 0; border:1px solid transparent;"
            f"background:transparent; {theme.FORMO_SELECTION_BORDER}}}")
        self.queue_refresh()

    def queue_refresh(self):
        if self.isVisible() and not self.timer.isActive():
            self.timer.start(0)

    def showEvent(self, event):
        super().showEvent(event)
        self.queue_refresh()

    def _selected_group(self):
        scene = self.window.viewport.scene
        if len(scene.selection) == 1:
            item = next(iter(scene.selection))
            if isinstance(item, Group) and scene.entity_selectable(item):
                return item
        return None

    def refresh(self):
        win = self.window
        scene = win.viewport.scene
        group = self._selected_group()
        changed = self.group is not group
        self.group = group
        self.fields.setVisible(group is not None)
        self.summary.setVisible(group is None)
        if group is None:
            self.summary.setText(win.tray.entity_info._describe(list(scene.selection)))
        else:
            if changed or not self.name.isModified():
                self.name.setText(group.name)
            key = (scene, scene.content_version, group)
            if key != self._geometry_key:
                axes = frame_axes(group_frame(group))[1:]
                _, lo, hi = oriented_bounds(group.mesh, axes, placement_points(group))
                self.lengths = tuple(float(b - a) for a, b in zip(lo, hi))
                self._geometry_key = key
            units = model_units_of(scene)
            for field, metres in zip(self.dimensions, self.lengths):
                field.setEnabled(metres > 1e-9)
                if changed or not field.isModified():
                    field.setText(format_length(metres, units["length"], units["precision"]))
            paint = group.material or {}
            self.material.setText((paint.get("mat") or tr("Default")) + "  ▾")
            if self._paint != paint:
                self._paint = dict(paint)
                self.material.setIcon(_paint_icon(paint))
        materials = list(islice(scene.materials.values(), len(self.choices)))
        ink = theme.icon_ink()
        swatch_key = (ink, [(m.name, m.face_attrs()) for m in materials])
        if self._swatch_key != swatch_key:
            self._swatch_key = swatch_key
            for i, b in enumerate(self.choices):
                b.setVisible(i < len(materials))
                if i < len(materials):
                    m = materials[i]
                    b.setText(b.fontMetrics().elidedText(
                        m.name, Qt.ElideRight, b.iconSize().width() + 14))
                    b.setToolTip(m.name)
                    b.setIcon(_material_swatch(m.face_attrs(), b.iconSize().width(), ink))
        current = (group.material or {}).get("mat") if group else None
        for b, mat in zip(self.choices, materials):
            b.setChecked(current == mat.name)

    def _rename(self):
        if not self.name.isModified():
            return
        self.name.setModified(False)
        g = self._selected_group()
        name = self.name.text().strip()
        if g is not None and g is self.group and name and name != g.name:
            self.window.viewport.history.execute(RenameGroupCommand(g, name))
            self.window.viewport.notify_scene_changed()
        self.refresh()

    def _resize(self, axis):
        field = self.dimensions[axis]
        if not field.isModified():
            return
        field.setModified(False)
        g = self._selected_group()
        if g is not None and g is self.group:
            vp = self.window.viewport
            parsed = parse(field.text(), unit=model_units_of(vp.scene)["length"])
            if parsed.ok and parsed.value > 0 and self.lengths[axis] > 1e-9:
                scales = list(group_scale(g))
                scales[axis] *= parsed.value / self.lengths[axis]
                cmd = scale_command(g, scales)
                if cmd is not None:
                    vp.history.execute(cmd)
                    vp.notify_scene_changed()
            else:
                vp.flash_status(parsed.message() or tr("Enter a positive length."), 3000)
        self.refresh()

    def _pick(self, index):
        mats = list(self.window.viewport.scene.materials.values())
        if index >= len(mats):
            return
        mat = mats[index]
        group = self._selected_group()
        if group is None:
            self.window.tray.materials._use_material(mat)
        else:
            self.window.project_browser.outliner.paint_groups([group], material=mat.face_attrs())
        self.refresh()

    def _choose_material(self):
        from tools.paint import PaintTool
        group = self._selected_group()
        if group is None:
            return
        def apply(paint):
            if self._selected_group() is group:
                self.window.project_browser.outliner.paint_groups(
                    [group], material=paint, clear=paint is None)
                self.refresh()
        popup = MaterialPopup(self, self.window.viewport.scene, PaintTool.recent,
                              group.material, apply)
        popup.popup_at(self.material.mapToGlobal(self.material.rect().bottomLeft()))

    def _show_library(self):
        # The full native tray includes in-model, recent and library materials.
        self.window.tray.show()
        self.window.tray.raise_()
