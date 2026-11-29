# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Reviewed icons retain their authored proportions, padding and small-size variant."""
import pytest
from PySide6.QtGui import QColor
from PySide6.QtWidgets import QApplication

from views import glyphs, icons


@pytest.fixture(scope="module")
def qapp():
    return QApplication.instance() or QApplication([])


@pytest.mark.parametrize("size", [16, 32])
def test_icons_fit_their_canvas_at_both_sizes(qapp, size):
    for key in glyphs.GLYPHS:
        image = glyphs.pixmap(key, size, QColor("black"))
        box = icons.ink_bounds(image)
        assert box is not None, key
        # Shapes reaching the rim are allowed. A solid border on a whole
        # side indicates clipped artwork or an accidentally filled canvas.
        img = image.toImage()
        for edge in ([(x, 0) for x in range(size)], [(x, size-1) for x in range(size)],
                     [(0, y) for y in range(size)], [(size-1, y) for y in range(size)]):
            assert any(img.pixelColor(x, y).alpha() < 128 for x, y in edge), key


def test_small_file_glyph_uses_its_legible_lettering(qapp):
    icon = glyphs.icon("file_skp", "#222222")
    assert icon.pixmap(16, 16).toImage() == glyphs.pixmap("file_skp", 16, QColor("#222222")).toImage()
    assert glyphs.svg_data("file_skp", "#222222", True) != glyphs.svg_data("file_skp", "#222222", False)


def test_glyphs_share_geometry_and_cached_icons(qapp):
    for alias, original in glyphs.ALIASES.items():
        assert glyphs.svg_data(alias, "#222222", False) == glyphs.svg_data(original, "#222222", False)
    assert icons.tool_icon("pushpull").cacheKey() == icons.tool_icon("pushpull").cacheKey()


def test_a_hidden_menu_arrow_cannot_paint_across_the_titlebar(qapp):
    from PySide6.QtCore import QRectF, Qt
    from PySide6.QtGui import QPainter, QPixmap
    pm = QPixmap(120, 28)
    pm.fill(Qt.transparent)
    painter = QPainter(pm)
    glyphs.draw(painter, "chevron_down", QRectF(), QColor("black"))
    painter.end()
    assert icons.ink_bounds(pm) is None


def test_the_default_toolbar_icon_is_small(qapp, tmp_path, monkeypatch):
    """20 px by default now that the drawings fill it: the bars are
    narrower and the icons read as large as the old 24 px ones."""
    from PySide6.QtCore import QSettings
    from views import icons as mod
    QSettings.setPath(QSettings.IniFormat, QSettings.UserScope, str(tmp_path))
    QSettings.setDefaultFormat(QSettings.IniFormat)
    st = QSettings()
    st.remove("ui/toolbar_icon_px")
    st.remove("ui/large_toolbar_icons")
    assert mod.default_toolbar_icon_px() == 20
    assert mod.toolbar_icon_px() == 20
