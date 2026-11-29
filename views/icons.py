# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Shared toolbar icons, palette-aware cursors and toolbar size preferences."""
from __future__ import annotations


from views import glyphs

from PySide6.QtCore import QPointF, QRectF, Qt
from PySide6.QtGui import (
    QColor,
    QCursor,
    QIcon,
    QImage,
    QPainter,
    QPen,
    QPixmap,
)
from PySide6.QtWidgets import QApplication

# Frame weight for panels that use their initial as an icon.
ICON_STROKE = 0.65


def screen_dpr() -> float:
    """The screen's device pixel ratio (1.0 without an application): what a
    mark drawn at a fixed logical size must be multiplied by to be crisp."""
    app = QApplication.instance()
    if app is None:
        return 1.0
    # The window's ratio first: on a fractional screen (Wayland at 125 %)
    # the screen says 2.0 while the windows paint at 1.25, and a mark drawn
    # at 2.0 is scaled down by a non-whole factor -- blurred.
    # Native windows, not widgets: walking the top-level widgets met ones
    # being torn down and crashed.
    from PySide6.QtGui import QGuiApplication
    win = QGuiApplication.focusWindow()
    if win is None:
        win = next((w for w in QGuiApplication.topLevelWindows()
                    if w.isVisible()), None)
    if win is not None:
        return max(1.0, win.devicePixelRatio())
    return max(1.0, app.devicePixelRatio())


def mark_pixmap(width: int = 18, height: int | None = None) -> QPixmap:
    """A transparent pixmap of ``width`` x ``height`` logical px at the
    screen's pixel ratio, for the small marks drawn in logical coordinates
    (the rows' eye, padlock, swatches). A bare ``QPixmap(18, 18)`` is 18
    device pixels, which Qt stretches -- blurry -- on a scaled screen."""
    if height is None:
        height = width
    dpr = screen_dpr()
    pm = QPixmap(round(width * dpr), round(height * dpr))
    pm.setDevicePixelRatio(dpr)
    pm.fill(Qt.transparent)
    return pm


_PX = 48          # render size (QIcon scales down; big = crisp on HiDPI)


def _ink() -> QColor:
    """Icon ink colour — the theme's icon grey: a very light grey on the
    dark themes and a very dark one on the light, never pure white or
    black, so the icons read without glare (views/theme.py)."""
    if QApplication.instance() is not None:
        from views.theme import icon_ink
        return icon_ink()
    return QColor(40, 44, 52)


def _text_ink() -> QColor:
    """The palette's text colour: the cursors keep it, at full contrast
    over whatever the 3D view shows behind them."""
    app = QApplication.instance()
    if app is not None:
        c = app.palette().windowText().color()
        return QColor(c.red(), c.green(), c.blue())
    return QColor(40, 44, 52)


def _accent() -> QColor:
    """Endpoint dots / handles: FORMO · 方墨 orange unless Preferences ▸
    General ▸ Accent colour says otherwise (views.theme)."""
    from views.theme import accent_color
    return accent_color()


def solid_cursor(state: str):
    """The Solid Tools pointer: an arrow with a grey «×» badge over anything
    that is not a solid, and a «1» or «2» on an accent disc over a solid,
    for the pick it will be."""
    from PySide6.QtGui import QPainterPath
    key = ("solid", state)
    cached = _cursor_cache.get(key)
    if cached is not None:
        return cached
    size = 32
    pm = QPixmap(size, size)
    pm.fill(Qt.transparent)
    p = QPainter(pm)
    p.setRenderHint(QPainter.Antialiasing, True)
    arrow = QPainterPath()
    arrow.moveTo(1, 1)
    arrow.lineTo(1, 17)
    arrow.lineTo(5, 13)
    arrow.lineTo(8, 20)
    arrow.lineTo(10.5, 19)
    arrow.lineTo(7.5, 12)
    arrow.lineTo(13, 12)
    arrow.closeSubpath()
    p.setPen(QPen(Qt.white, 1.2))
    p.setBrush(Qt.black)
    p.drawPath(arrow)
    c = QPointF(22, 22)
    if state == "no":
        p.setPen(QPen(Qt.white, 1.2))
        p.setBrush(QColor(90, 94, 102))
        p.drawRoundedRect(QRectF(15, 15, 14, 14), 3, 3)
        p.setPen(QPen(Qt.white, 2.2))
        p.drawLine(QPointF(18.5, 18.5), QPointF(25.5, 25.5))
        p.drawLine(QPointF(25.5, 18.5), QPointF(18.5, 25.5))
    else:
        p.setPen(QPen(Qt.white, 1.2))
        p.setBrush(_accent())
        p.drawEllipse(c, 7.5, 7.5)
        p.setPen(Qt.white)
        font = p.font()
        font.setPixelSize(11)
        font.setBold(True)
        p.setFont(font)
        p.drawText(QRectF(14.5, 14.5, 15, 15), Qt.AlignCenter, state)
    p.end()
    cur = QCursor(pm, 1, 1)
    _cursor_cache[key] = cur
    return cur


def ink_bounds(pm: QPixmap) -> QRectF | None:
    """The box of the pixels a drawing left on ``pm`` (alpha above a
    faint antialiasing fringe), in pixel units; None when it is blank."""
    img = pm.toImage().convertToFormat(QImage.Format_ARGB32)
    w, h = img.width(), img.height()
    alpha = bytes(img.constBits())[3::4]          # BGRA in memory
    stride = img.bytesPerLine() // 4
    rows = [y for y in range(h)
            if max(alpha[y * stride:y * stride + w]) > 20]
    if not rows:
        return None
    cols = [x for x in range(w)
            if any(alpha[y * stride + x] > 20 for y in rows)]
    return QRectF(cols[0], rows[0], cols[-1] + 1 - cols[0],
                  rows[-1] + 1 - rows[0])


def tool_icon(key: str) -> QIcon:
    """Use the same reviewed geometry in actions, menus and dock panels."""
    return glyphs.icon(key, _ink().name(), _accent().name())


def letter_icon(name: str) -> QIcon:
    """Draw an initial for a panel that supplies no icon."""
    pm = QPixmap(_PX, _PX)
    pm.fill(Qt.transparent)
    p = QPainter(pm)
    p.setRenderHint(QPainter.Antialiasing, True)
    p.setPen(QPen(_ink(), 3.0 * ICON_STROKE, Qt.SolidLine, Qt.RoundCap, Qt.RoundJoin))
    p.drawRect(QRectF(6, 8, 36, 32))
    font = p.font()
    font.setPixelSize(20)
    p.setFont(font)
    letter = next((c for c in name if c.isalnum()), "?").upper()
    p.drawText(QRectF(9, 9, 30, 30), Qt.AlignCenter, letter)
    p.end()
    return QIcon(pm)


# ---- Tool cursors --------------------------------------------------------------
# The mouse pointer BECOMES the active tool — no crosshair. Each cursor's
# hotspot is the tool's natural action point: the pencil TIP
# for the drawing tools (whose cursor is a pencil with the shape as a small
# badge), the eraser's working corner, the paint bucket's spout, the centre
# of the move cross / protractor. Haloed so it reads over any background.
# "select" keeps the standard arrow; Offset has an arrow with a small badge.

_CURSOR_SIZE = 32   # logical cursor canvas (48-space icons scale onto it)
_cursor_cache: dict = {}


def clear_cursor_cache() -> None:
    """Forget the drawn cursors (the accent colour changed)."""
    _cursor_cache.clear()

# These tools share the pencil-tip hotspot.
_PENCIL_TOOLS = {
    "line", "freehand", "rectangle", "rectangle_center", "rotated_rect",
    "circle", "polygon", "arc", "arc3", "center_arc", "pie", "geopath",
}
_PENCIL_HOT = (6.0, 42.0)          # the tip, in 48-space

# Other tools: the icon itself is the cursor; hotspot = its action point,
# in the icon's 48-space (see each draw function's geometry).
_CURSOR_HOTSPOTS = {
    "move": (24, 24), "rotate": (24, 24), "scale": (24, 24),
    "flip": (24, 24),
    "pushpull": (24, 24), "offset": (3, 3), "followme": (24, 24),
    "fillet": (24, 24),
    "dimension": (12, 30),          # left end of the dimension line
    "text": (24, 24), "text3d": (24, 24),
    "paint": (39, 40),              # the spout / falling drop
    "eyedropper": (6, 42),      # the pipette's tip (drawn at 85 %)
    "eraser": (16, 38),             # the middle of the rubber's accent end
    "tape": (6, 34),               # the tape's end hook (now at the left)
    "protractor": (24, 24),         # the protractor's vertex
    "north": (24, 28),              # the compass centre
    "guide_point": (24, 24),        # the cross: where the point goes
    "terrain_grid": (8, 33),        # the first corner
    "terrain_deform": (24, 14),      # the top of the mound
    "terrain_stamp": (23, 31),       # the platform, under the house
    "terrain_drape": (10, 33),       # where the edge lands on the ground
    "terrain_contours": (22, 24),    # a point on a contour level
    "terrain_points": (19, 16),      # a survey point
    "terrain_height": (24, 14),      # the clicked line
    "orbit": (24, 24),              # camera navigation (wheel-drag / modes)
    "pan": (24, 24),
    "zoom": (21, 21),               # the magnifier's lens centre
    "zoom_window": (21, 22),
    "section": (24, 27),            # the plane's centre
    "section_box": (24, 24),
    "position_camera": (23, 44),    # the marker's tip: where the camera goes
    "walk": (24, 24),
    "look_around": (24, 26),        # the pupil
    "first_person": (24, 24),
}


def _silhouette(src: QPixmap, color: QColor) -> QPixmap:
    """The pixmap's alpha shape filled with ``color`` (for the halo)."""
    s = QPixmap(src.size())
    s.setDevicePixelRatio(src.devicePixelRatio())
    s.fill(Qt.transparent)
    p = QPainter(s)
    p.drawPixmap(0, 0, src)
    p.setCompositionMode(QPainter.CompositionMode_SourceIn)
    p.fillRect(s.rect(), color)
    p.end()
    return s


_POINTER_SHAPES = {
    Qt.ArrowCursor: ("arrow", 5, 3), Qt.CrossCursor: ("cross", 12, 12),
    Qt.OpenHandCursor: ("open_hand", 12, 12), Qt.ClosedHandCursor: ("closed_hand", 12, 12),
    Qt.PointingHandCursor: ("hand", 10, 3), Qt.SizeHorCursor: ("horizontal", 12, 12),
    Qt.SizeVerCursor: ("vertical", 12, 12), Qt.SizeFDiagCursor: ("down_right", 12, 12),
    Qt.SizeBDiagCursor: ("up_right", 12, 12), Qt.SizeAllCursor: ("move", 12, 12),
    Qt.WaitCursor: ("wait", 12, 12),
}


def platform_cursor(shape):
    """Apply the reviewed pointer to this widget; respect the user's cursor style."""
    from core import general_settings
    if shape not in _POINTER_SHAPES or general_settings.value("cursor_style", "tool") != "tool":
        return QCursor(shape)
    key, x, y = _POINTER_SHAPES[shape]
    dpr = screen_dpr()
    colour = _text_ink().name()
    slot = ("platform", key, colour, dpr)
    if slot not in _cursor_cache:
        image = glyphs.marker("pointer_" + key, colour, 24, dpr)
        _cursor_cache[slot] = QCursor(image, *cursor_hotspot((x, y), 1, dpr))
    return _cursor_cache[slot]


def cursor_hotspot(hot48, scale: float, dpr: float,
                   platform: str | None = None) -> tuple[int, int]:
    """The hotspot to hand QCursor for a cursor drawn at ``dpr``.

    Windows and Wayland read a pixmap cursor's hotspot in logical pixels
    and scale it with the pixmap themselves. X11 (xcb, which is also any
    Qt app under XWayland) hands it to the server as it comes, in the
    pixels of the image: at a scale of 2 the point that drew sat halfway
    to the pencil's tip, up and to the left of it. There it goes in the
    image's own pixels."""
    if platform is None:
        app = QApplication.instance()
        platform = app.platformName() if app is not None else ""
    k = dpr if platform == "xcb" else 1.0
    top = int(round(_CURSOR_SIZE * k)) - 1
    return (max(0, min(top, round(hot48[0] * scale * k))),
            max(0, min(top, round(hot48[1] * scale * k))))


def tool_cursor(key: str | None, plus: bool = False) -> QCursor | None:
    """A tool cursor, or ``None`` to keep the standard arrow (unknown keys,
    and Select). Offset keeps an arrow tip with its icon as a small badge.

    ``plus`` adds a little ``+``: on the Tape and the Protractor it
    is the ENTIRE interface of the Ctrl toggle — a plus beside the cursor
    means this measurement will leave a guide, no plus means it only
    measures. Without it the mode is invisible and you find out after the
    click (issue #29, @pacaeiro)."""
    if not key or key == "select":
        return None
    from core import general_settings as _gs
    style = str(_gs.value("cursor_style", "tool")).lower()
    if style == "crosshair":
        return QCursor(Qt.CrossCursor)
    if style == "arrow":
        return None
    pencil = key in _PENCIL_TOOLS
    hot48 = _PENCIL_HOT if pencil else _CURSOR_HOTSPOTS.get(key)
    if hot48 is None:
        return None
    ink = _text_ink()
    app = QApplication.instance()
    screen = app.primaryScreen() if app is not None else None
    dpr = screen.devicePixelRatio() if screen is not None else 1.0
    cache_key = (key, bool(plus), ink.rgb(), _accent().rgb(), round(dpr, 2))
    cached = _cursor_cache.get(cache_key)
    if cached is not None:
        return cached

    scale = _CURSOR_SIZE / float(_PX)
    art = QPixmap(int(_CURSOR_SIZE * dpr), int(_CURSOR_SIZE * dpr))
    art.setDevicePixelRatio(dpr)
    art.fill(Qt.transparent)
    p = QPainter(art)
    p.setRenderHint(QPainter.Antialiasing, True)
    p.scale(scale, scale)
    cursor_key = "cursor_" + key
    if cursor_key in glyphs.GLYPHS or cursor_key in glyphs.ALIASES:
        glyphs.draw(p, cursor_key, QRectF(0, 0, _PX, _PX), ink)
    elif key == "tape":
        p.save()
        p.translate(_PX, 0)
        p.scale(-1, 1)
        glyphs.draw(p, key, QRectF(0, 0, _PX, _PX), ink)
        p.restore()
    elif pencil:
        glyphs.draw(p, "cursor_line", QRectF(0, 0, _PX, _PX), ink)
        glyphs.draw(p, key, QRectF(22, 22, 25.44, 25.44), ink)
    else:
        glyphs.draw(p, key, QRectF(0, 0, _PX, _PX), ink)
    if plus:
        # The guide-mode plus, top-right so it never sits under the
        # hotspot. Drawn before the halo so it gets one too.
        ppen = QPen(ink, 4.0)
        ppen.setCapStyle(Qt.RoundCap)
        p.setPen(ppen)
        p.drawLine(34, 6, 44, 6)
        p.drawLine(39, 1, 39, 11)
    p.end()

    # Halo: a 1 px light (or dark, on dark themes) outline all around, so the
    # cursor stays legible over faces, sky and ground alike.
    halo_col = (QColor(255, 255, 255, 225) if ink.lightness() < 128
                else QColor(28, 32, 38, 225))
    halo = _silhouette(art, halo_col)
    out = QPixmap(art.size())
    out.setDevicePixelRatio(dpr)
    out.fill(Qt.transparent)
    p = QPainter(out)
    for dx in (-1, 0, 1):
        for dy in (-1, 0, 1):
            if dx or dy:
                p.drawPixmap(QPointF(float(dx), float(dy)), halo)
    p.drawPixmap(QPointF(0.0, 0.0), art)
    p.end()

    hx, hy = cursor_hotspot(hot48, scale, dpr)
    cursor = QCursor(out, hx, hy)
    _cursor_cache[cache_key] = cursor
    return cursor


# ---- Toolbar icon size ----------------------------------------------------
#: Sizes offered in Preferences ▸ General (pixels). The first version had
#: only a «large» toggle (32) on the toolbar's right-click menu — moved
#: here so it lives with the other settings and reaches the composer's
#: toolbars too. 32 is the factory default: what Marco settled on after
#: the icon pass of 2026-09-14 («configúralo por defecto para cualquier
#: persona que instale el programa»).
TOOLBAR_ICON_SIZES = ((20, "Small"), (24, "Normal"), (32, "Large"),
                      (40, "Extra large"))
DEFAULT_TOOLBAR_ICON_PX = 20


def default_toolbar_icon_px() -> int:
    """The size a profile that never chose gets: small (20 px). Large was
    the default for one release (Marco liked it on his 27" monitor) and
    looked clumsy on his laptop; normal (24 px) followed. Since the icons
    fill their buttons (_M) a 20 px icon reads as a 24 px one did and the
    bars take less room; Preferences keeps 20/24/32/40 for whoever wants
    more."""
    return DEFAULT_TOOLBAR_ICON_PX


def toolbar_icon_px() -> int:
    """The toolbar icon size in pixels from the settings, migrating the
    old «large icons» toggle on first read; a profile that never chose
    gets the size that fits its screen."""
    from PySide6.QtCore import QSettings
    st = QSettings()
    raw = st.value("ui/toolbar_icon_px")
    if raw is None or str(raw) == "":
        px = (32 if str(st.value("ui/large_toolbar_icons", "0")) == "1"
              else default_toolbar_icon_px())
    else:
        try:
            px = int(raw)
        except (TypeError, ValueError):
            px = DEFAULT_TOOLBAR_ICON_PX
    return (px if px in {s for s, _ in TOOLBAR_ICON_SIZES}
            else DEFAULT_TOOLBAR_ICON_PX)


def save_toolbar_icon_px(px: int) -> None:
    from PySide6.QtCore import QSettings
    st = QSettings()
    st.setValue("ui/toolbar_icon_px", int(px))
    st.remove("ui/large_toolbar_icons")


def style_overflow_button(tb) -> None:
    """The «more tools» button a toolbar grows when its icons do not fit
    (Qt's extension button) drawn in the program's style — a double
    chevron in the accent with a tooltip — instead of the style's faint
    stub, which on a small screen read as a grey blank (Marco, 2026-09-14).
    Qt resets the button's icon on every orientation change, so it is
    reapplied then."""
    from PySide6.QtCore import QSize
    from PySide6.QtWidgets import QToolButton
    from core.i18n import tr
    btn = tb.findChild(QToolButton, "qt_toolbar_ext_button")
    if btn is None:
        return

    def apply(*_a):
        vertical = tb.orientation() == Qt.Vertical
        btn.setIcon(glyphs.icon("overflow_v" if vertical else "overflow_h", _accent().name()))
        btn.setIconSize(QSize(16, 16))
        btn.setToolTip(tr("More tools of this bar"))
        btn.setCursor(Qt.PointingHandCursor)
    apply()
    tb.orientationChanged.connect(apply)
    tb.iconSizeChanged.connect(apply)
