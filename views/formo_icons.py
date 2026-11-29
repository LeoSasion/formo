"""Icons for the FORMO workspace, using the shared glyph library."""
from functools import lru_cache

from PySide6.QtCore import QSize
from PySide6.QtGui import QIcon
from views import glyphs

PANEL_ICONS = frozenset(("panel_browser", "panel_ai", "panel_render", "panel_solid_inspector",
                         "styles", "fog", "shadows", "dimension_style"))


def formo_icon(key, light_ink=False, *, brand_ink="#e95419", selected_ink=None):
    normal = brand_ink if key == "foldline" else "#faf7f2" if light_ink else "#191817"
    return glyphs.icon(key, normal, selected_ink or ("#923706" if light_ink else "#cc4108"))


@lru_cache(maxsize=2)
def disclosure_icon(rtl):
    icon = QIcon()
    collapsed = "chevron_left" if rtl else "chevron_right"
    for key, state in ((collapsed, QIcon.Off), ("chevron_down", QIcon.On)):
        pixmap = formo_icon(key).pixmap(QSize(64, 64))
        icon.addPixmap(pixmap, QIcon.Normal, state)
    return icon
