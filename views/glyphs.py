"""Theme-aware rendering of the reviewed FORMO glyphs on their 24-unit grid."""
from functools import lru_cache
import json
from pathlib import Path

from PySide6.QtCore import QByteArray, QRectF, Qt
from PySide6.QtGui import QColor, QIcon, QPainter, QPixmap
from PySide6.QtSvg import QSvgRenderer

_catalog = json.loads((Path(__file__).resolve().parents[1] / "resources" / "icons"
                       / "glyphs.json").read_text(encoding="utf-8"))
GLYPHS = _catalog["glyphs"]
ALIASES = _catalog["aliases"]
_SMALL_VARIANTS = frozenset(key for key, variants in GLYPHS.items()
                            if variants[0] != variants[-1])


def svg_data(key, ink, small):
    versions = GLYPHS[ALIASES.get(key, key)]
    art = versions[-1 if small else 0]
    paper = "#272727" if QColor(ink).lightness() > 150 else "#ffffff"
    art = art.replace("var(--paper)", paper).replace("currentColor", ink)
    svg = (f'<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" '
           f'viewBox="0 0 24 24" fill="none" stroke="{ink}" stroke-width="1.55" '
           f'stroke-linecap="round" stroke-linejoin="round">{art}</svg>')
    return svg.encode()


@lru_cache(maxsize=768)
def _renderer(key, ink, small):
    return QSvgRenderer(QByteArray(svg_data(key, ink, small)))


def _drawing(key, ink, small):
    key = ALIASES.get(key, key)
    return _renderer(key, ink.name(), small and key in _SMALL_VARIANTS)


def draw(painter, key, bounds, ink, *, small=False):
    """Draw into an existing painter without changing its transform or ink."""
    if bounds.isEmpty():
        return
    painter.save()
    painter.setOpacity(painter.opacity() * ink.alphaF())
    _drawing(key, ink, small).render(painter, bounds)
    painter.restore()


def pixmap(key, size, ink):
    pm = QPixmap(size, size)
    pm.fill(Qt.transparent)
    if size <= 0:
        return pm
    p = QPainter(pm)
    opacity = ink.alphaF()
    if opacity != 1.0:
        p.setOpacity(opacity)
    _drawing(key, ink, size <= 16).render(p, QRectF(0, 0, size, size))
    p.end()
    return pm


def icon(key, colour, selected=None):
    return _icon(ALIASES.get(key, key), colour, selected)


@lru_cache(maxsize=512)
def _icon(key, colour, selected):
    result = QIcon()
    if key not in GLYPHS:
        return result
    for state, ink in ((QIcon.Off, colour), (QIcon.On, selected)):
        if not ink:
            continue
        color = QColor(ink)
        for size in (16, 18, 24, 32, 64, 128):
            result.addPixmap(pixmap(key, size, color), QIcon.Normal, state)
    return result


@lru_cache(maxsize=256)
def marker(key, colour, size, dpr):
    """Outline a viewport glyph once so it stays legible over model edges."""
    pixels = round(size * dpr)
    core = pixmap(key, pixels, QColor(colour))
    outline = "#282828" if QColor(colour).lightness() > 150 else "#ffffff"
    edge = pixmap(key, pixels, QColor(outline))
    pm = QPixmap(pixels, pixels)
    pm.fill(Qt.transparent)
    p = QPainter(pm)
    step = max(1, round(dpr))
    for x, y in ((-step, 0), (step, 0), (0, -step), (0, step)):
        p.drawPixmap(x, y, edge)
    p.drawPixmap(0, 0, core)
    p.end()
    pm.setDevicePixelRatio(dpr)
    return pm
