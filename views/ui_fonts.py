"""Packaged fonts for the application interface."""
from PySide6.QtGui import QFont, QFontDatabase

from core.paths import app_root


LATIN = "Inter"
HAN = "Source Han Sans CN"
BRAND = "Source Han Serif CN"

_FILES = (
    "Inter-Regular.ttf",
    "Inter-Medium.ttf",
    "Inter-Bold.ttf",
    "SourceHanSansCN-Regular.otf",
    "SourceHanSansCN-Medium.otf",
    "SourceHanSerifCN-Regular.otf",
)


def apply_ui_fonts(app):
    """Use the bundled Latin and Han faces before the system fallback."""
    directory = app_root() / "resources" / "fonts"
    loaded = set()
    for name in _FILES:
        font_id = QFontDatabase.addApplicationFont(str(directory / name))
        if font_id >= 0:
            loaded.update(QFontDatabase.applicationFontFamilies(font_id))
    families = [family for family in (LATIN, HAN) if family in loaded]
    if families:
        font = app.font()
        font.setFamilies(list(dict.fromkeys(families + font.families())))
        font.setWeight(QFont.Weight.Normal)
        app.setFont(font)


def set_measurement_font(widget, weight=QFont.Weight.Normal):
    """Keep digits aligned while a size or a coordinate changes."""
    font = widget.font()
    font.setFamilies(list(dict.fromkeys([LATIN, HAN, *font.families()])))
    font.setWeight(weight)
    font.setFeature(QFont.Tag.fromString("tnum"), 1)
    widget.setFont(font)
