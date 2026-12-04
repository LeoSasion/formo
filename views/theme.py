"""Window colour temperature, title bar brightness, and selection accents."""

from __future__ import annotations

from functools import lru_cache
from typing import NamedTuple

from PySide6.QtCore import QRect, QRectF, QSettings, Qt
from PySide6.QtGui import QColor, QGuiApplication, QPainter, QPalette, QPen
from PySide6.QtWidgets import QProxyStyle, QStyle

LIGHT = "light"
FORMO = "foldline"
FORMO_CHARCOAL = "foldline_charcoal"
THEMES = (FORMO, FORMO_CHARCOAL, LIGHT)
_KEY = "theme"          # a General setting: core.general_settings (#266)
TITLE_LIGHT, TITLE_DARK = "light", "dark"
MIN_TEMPERATURE, MAX_TEMPERATURE = 3500, 8500
WARM_TEMPERATURE, NEUTRAL_TEMPERATURE, COOL_TEMPERATURE = 5000, 6000, 7000


class Appearance(NamedTuple):
    titlebar: str = TITLE_LIGHT
    temperature: int = WARM_TEMPERATURE


_TITLE_KEY = "titlebar_brightness"
_TEMPERATURE_KEY = "window_temperature_kelvin"
_LEGACY_APPEARANCES = {
    FORMO: Appearance(), FORMO_CHARCOAL: Appearance(TITLE_DARK),
    LIGHT: Appearance(TITLE_LIGHT, COOL_TEMPERATURE),
}

# The one accent both themes share — selection and the FORMO · 方墨 blue.
_HIGHLIGHT = QColor(42, 93, 143)

# ---- accent colour of the icons and toolbars --------------------------------
# Preferences ▸ General ▸ Accent colour (#393, Peter Mican by e-mail; Marco
# 12-10: «the orange suits Ubuntu, maybe not other systems»). It paints the
# icons, selection marks and docking hints. Orange is the default.
ORANGE, SYSTEM_ACCENT = "orange", "system"
ACCENTS = (
    (ORANGE, "FORMO · 方墨 orange", (243, 115, 41)),
    ("blue", "Blue", (53, 132, 228)),
    ("green", "Green", (46, 160, 67)),
    ("red", "Red", (224, 27, 36)),
    ("purple", "Purple", (145, 65, 172)),
    ("yellow", "Yellow", (229, 165, 10)),
    # Neutral accents, for a sober chrome (the user's request, 0.6.1).
    ("white", "White", (245, 245, 245)),
    ("light_grey", "Light grey", (184, 188, 194)),
    (SYSTEM_ACCENT, "Same as the system", None),
)
_ACCENT_KEY = "accent"  # a General setting, like the theme
# The desktop's accent, read before apply_theme replaces the palette with
# FORMO · 方墨's own (Windows 11, macOS and the portals hand it to Qt there).
_system_accent: QColor | None = None


def saved_accent() -> str:
    from core import general_settings
    name = str(general_settings.value(_ACCENT_KEY, ORANGE) or ORANGE)
    return name if any(name == key for key, _l, _c in ACCENTS) else ORANGE


def save_accent(name: str) -> None:
    from core import general_settings
    general_settings.set_value(
        _ACCENT_KEY,
        name if any(name == key for key, _l, _c in ACCENTS) else ORANGE)


def accent_color(name: str | None = None) -> QColor:
    """The accent in force (or ``name``'s)."""
    name = saved_accent() if name is None else name
    if name == SYSTEM_ACCENT:
        if _system_accent is not None and _system_accent.isValid():
            return QColor(_system_accent)
        return QColor(_HIGHLIGHT)
    for key, _label, rgb in ACCENTS:
        if key == name and rgb is not None:
            return QColor(*rgb)
    return QColor(*ACCENTS[0][2])


def _remember_system_accent(app) -> None:
    global _system_accent
    if _system_accent is None:
        role = getattr(QPalette.ColorRole, "Accent", QPalette.Highlight)
        _system_accent = QColor(app.palette().color(role))


def _supported_theme(mode: str) -> str:
    return mode if mode in THEMES else FORMO


def saved_theme() -> str:
    from core import general_settings
    mode = str(general_settings.value(_KEY, FORMO) or FORMO)
    return _supported_theme(mode)


def save_theme(mode: str) -> None:
    from core import general_settings
    general_settings.set_value(_KEY, _supported_theme(mode))
    save_appearance(_LEGACY_APPEARANCES[_supported_theme(mode)])


def saved_appearance() -> Appearance:
    from core import general_settings
    legacy = _LEGACY_APPEARANCES[saved_theme()]
    title = general_settings.value(_TITLE_KEY, legacy.titlebar)
    raw = general_settings.value(_TEMPERATURE_KEY)
    temperature = legacy.temperature
    try:
        if raw is not None:
            temperature = int(raw)
        else:
            # The original scale ran from -100 (cool) to 100 (warm).
            old = general_settings.value("window_temperature")
            if old is not None:
                temperature = NEUTRAL_TEMPERATURE - int(old) * 10
                temperature = max(WARM_TEMPERATURE, min(COOL_TEMPERATURE, temperature))
    except (TypeError, ValueError, OverflowError):
        pass
    temperature = max(MIN_TEMPERATURE, min(MAX_TEMPERATURE, temperature))
    return Appearance(title if title in (TITLE_LIGHT, TITLE_DARK) else legacy.titlebar,
                      temperature)


def save_appearance(appearance: Appearance) -> None:
    from core import general_settings
    settings = QSettings()
    general_settings.set_value(_TITLE_KEY, appearance.titlebar, settings)
    general_settings.set_value(_TEMPERATURE_KEY, appearance.temperature, settings)


def _appearance(mode=None) -> Appearance:
    if isinstance(mode, str):
        return _LEGACY_APPEARANCES[_supported_theme(mode)]
    return mode or _applied or saved_appearance()


def light_palette() -> QPalette:
    # A bright, faintly cool light grey instead of Fusion's white and grey:
    # fields almost white, frames and lines a quiet light grey, text a very
    # dark grey (0.6.1, after a light ribbon the user showed).
    window = QColor(0xed, 0xee, 0xf0)
    # The text keeps FORMO · 方墨's own near black: the rows' eye, padlock and
    # target are drawn in it, and a lighter grey washed them out at 16 px
    # (the Browser, the Layers drop-down).
    text = QColor(20, 22, 26)
    disabled = QColor(0xa0, 0xa3, 0xa8)
    p = QPalette()
    p.setColor(QPalette.Window, window)
    p.setColor(QPalette.WindowText, text)
    p.setColor(QPalette.Base, QColor(0xfb, 0xfb, 0xfc))
    p.setColor(QPalette.AlternateBase, QColor(0xf4, 0xf5, 0xf6))
    p.setColor(QPalette.Text, text)
    p.setColor(QPalette.PlaceholderText, QColor(0x80, 0x84, 0x8a))
    p.setColor(QPalette.Button, QColor(0xe5, 0xe7, 0xea))
    p.setColor(QPalette.ButtonText, text)
    p.setColor(QPalette.BrightText, QColor(200, 30, 30))
    p.setColor(QPalette.ToolTipBase, QColor(0xf8, 0xf8, 0xf9))
    p.setColor(QPalette.ToolTipText, text)
    p.setColor(QPalette.Highlight, _HIGHLIGHT)
    p.setColor(QPalette.HighlightedText, QColor(255, 255, 255))
    p.setColor(QPalette.Link, QColor(26, 110, 190))
    p.setColor(QPalette.Light, QColor(0xf8, 0xf8, 0xf9))
    p.setColor(QPalette.Midlight, QColor(0xda, 0xdc, 0xe0))
    p.setColor(QPalette.Mid, QColor(0xcc, 0xcf, 0xd4))
    p.setColor(QPalette.Dark, QColor(0xb2, 0xb6, 0xbc))
    p.setColor(QPalette.Shadow, QColor(0x7a, 0x7e, 0x85))
    for role in (QPalette.WindowText, QPalette.Text, QPalette.ButtonText,
                 QPalette.HighlightedText):
        p.setColor(QPalette.Disabled, role, disabled)
    return p


FORMO_LIGHT_COLOURS = {
    "deep": "#faf9f7", "window": "#f6f5f2",
    "raised": "#f5f4f2", "button": "#faf9f7", "border": "#deddd8",
    "edge": "#b8b5af", "thumb": "#c8c5be", "grip": "#d4d1cb",
    "text": "#181716", "bright": "#101010", "muted": "#655f58",
    "disabled": "#938a80", "active": "#bd4c16",
}
COOL_LIGHT_COLOURS = {
    "deep": "#fbfbfc", "window": "#edeef0", "raised": "#edeef0",
    "button": "#f4f5f6", "border": "#dadce0", "edge": "#cccfd4",
    "thumb": "#cccfd4", "grip": "#c8cbd0", "active": "#a7aeb8",
    "text": "#14161a", "bright": "#14161a", "muted": "#5a6472",
    "disabled": "#a0a3a8",
}
FORMO_CANVAS = (244 / 255, 244 / 255, 242 / 255)
FORMO_SELECTION_MARKER_PX = 3
FORMO_SELECTION_BORDER = (
    f"border-left:{FORMO_SELECTION_MARKER_PX}px solid transparent;"
    f"border-right:{FORMO_SELECTION_MARKER_PX}px solid transparent;"
)
SHEET_THEMES = {FORMO: FORMO_LIGHT_COLOURS, FORMO_CHARCOAL: FORMO_LIGHT_COLOURS,
                LIGHT: COOL_LIGHT_COLOURS}

# This scheme keeps the document and form surfaces light. Dark areas are
# explicitly scoped so popups and shared command buttons keep their own ink.
FORMO_TYPE = """
QStatusBar QLabel { font-size:18px; }
QLabel#dock_header_name { font-size:20px; }
"""

# The centre pixel is the line. The full separator stays draggable.
FORMO_SEPARATOR = """
QMainWindow::separator:vertical {{
    background: qlineargradient(x1:0, y1:0, x2:1, y2:0,
        stop:0 {window}, stop:0.333 {window}, stop:0.334 {grip},
        stop:0.666 {grip}, stop:0.667 {window}, stop:1 {window});
}}
"""

def _warm_palette() -> QPalette:
    c = {key: QColor(value) for key, value in FORMO_LIGHT_COLOURS.items()}
    p = QPalette()
    p.setColor(QPalette.Window, c["window"])
    p.setColor(QPalette.WindowText, c["text"])
    p.setColor(QPalette.Base, c["deep"])
    p.setColor(QPalette.AlternateBase, c["window"])
    p.setColor(QPalette.Text, c["text"])
    p.setColor(QPalette.PlaceholderText, c["disabled"])
    p.setColor(QPalette.Button, c["raised"])
    p.setColor(QPalette.ButtonText, c["text"])
    p.setColor(QPalette.BrightText, QColor(200, 30, 30))
    p.setColor(QPalette.ToolTipBase, c["button"])
    p.setColor(QPalette.ToolTipText, c["bright"])
    p.setColor(QPalette.Highlight, QColor("#a63f0d"))
    p.setColor(QPalette.HighlightedText, QColor(255, 255, 255))
    p.setColor(QPalette.Link, QColor("#a63f0d"))
    p.setColor(QPalette.Light, c["border"])
    p.setColor(QPalette.Midlight, c["border"])
    p.setColor(QPalette.Mid, c["raised"])
    p.setColor(QPalette.Dark, c["deep"])
    p.setColor(QPalette.Shadow, QColor("#c4bcb2"))
    for role in (QPalette.WindowText, QPalette.Text, QPalette.ButtonText,
                 QPalette.HighlightedText):
        p.setColor(QPalette.Disabled, role, c["disabled"])
    return p


def _temperature_colour(temperature: int, warm: QColor, cool: QColor, *, surface=False) -> QColor:
    # Keep the original curve across 5000–7000 K, including its neutral grey.
    warm_side = temperature <= NEUTRAL_TEMPERATURE
    endpoint = warm if warm_side else cool
    grey = warm.lightness() if surface else round((warm.lightness() + cool.lightness()) / 2)
    centre = endpoint.lightness() if surface else grey
    distance = abs(temperature - NEUTRAL_TEMPERATURE)
    standard_span = COOL_TEMPERATURE - NEUTRAL_TEMPERATURE
    weight = min(distance, standard_span) / standard_span
    channels = [grey + (channel - centre) * weight for channel in endpoint.getRgb()[:3]]
    if surface and distance > standard_span:
        # At a lightness of 244 the approved endpoint colours are #fcf4ec and #ecf4fc.
        chroma = min(8, grey, 255 - grey)
        if not warm_side:
            chroma = -chroma
        target = (grey + chroma, grey, grey - chroma)
        extension = (distance - standard_span) / (MAX_TEMPERATURE - COOL_TEMPERATURE)
        channels = [start + (end - start) * extension for start, end in zip(channels, target)]
    return QColor(*(max(0, min(255, round(channel))) for channel in channels))


def sheet_palette(mode=None) -> QPalette:
    temperature = _appearance(mode).temperature
    warm = _warm_palette()
    if temperature == WARM_TEMPERATURE:
        return warm
    cool = light_palette()
    result = QPalette(warm)
    surfaces = (QPalette.Window, QPalette.Base, QPalette.AlternateBase,
                QPalette.Button, QPalette.ToolTipBase)
    for group in (QPalette.Active, QPalette.Inactive, QPalette.Disabled):
        for role in QPalette.ColorRole:
            if role.value >= QPalette.NColorRoles.value or role == QPalette.NoRole:
                continue
            if role in (QPalette.Highlight, QPalette.HighlightedText, QPalette.Link,
                        QPalette.LinkVisited, QPalette.BrightText,
                        getattr(QPalette.ColorRole, "Accent", QPalette.Highlight)):
                continue
            result.setColor(group, role, _temperature_colour(
                temperature, warm.color(group, role), cool.color(group, role),
                surface=role in surfaces))
    return result


#: Shared chrome. Only type selectors and sub-controls: a widget that
#: sets its own stylesheet (the colour swatches, the measurements box…)
#: still wins. The grip is not here: :class:`ChromeStyle` draws it.
#: ``{accent_rgb}`` is Preferences ▸ Accent colour; the doubled braces are
#: literal ones for :meth:`str.format`.
CHROME_SHEET = """
QMainWindow::separator {{ background: {deep}; width: 3px; height: 3px; }}
QMenuBar {{ background: {deep}; }}
QMenuBar::item {{ background: transparent; padding: 3px 8px 2px 8px;
    border-radius: 3px; }}
QMenuBar::item:selected {{ background: rgba({accent_rgb}, 46);
    color: {bright}; }}
QMenu {{ background: {raised}; border: 1px solid {edge}; }}
QMenu::separator {{ height: 1px; background: {border}; margin: 4px 8px; }}
QMenu::item:selected {{ background: rgba({accent_rgb}, 70); color: {bright}; }}
QToolBar {{ background: {raised}; border: none; padding: 4px;
    spacing: 0; }}
QToolBar::separator {{ background: {border}; width: 1px; height: 1px;
    margin: 5px 4px; }}
QToolBar QToolButton {{ background: transparent;
    border: 1px solid transparent; border-radius: 4px;
    padding: 1px 1px 1px 2px; }}
QToolBar QToolButton:hover:!checked:!pressed {{ background: transparent;
    border-color: transparent; }}
QToolBar QToolButton:checked, QToolBar QToolButton:pressed {{
    background: transparent; border-color: {active}; border-radius: 3px; }}
QToolBar QToolButton[popupMode="1"] {{ padding-right: 13px; }}
QToolBar QToolButton::menu-button {{ border: none; width: 12px; }}
QToolBar QToolButton#qt_toolbar_ext_button {{ padding: 0; border: none;
    border-radius: 3px; }}
QDockWidget::title {{ background: {raised}; padding: 5px 8px;
    border-bottom: 1px solid {border}; }}
QStatusBar {{ background: {deep}; border-top: 1px solid {border}; }}
QStatusBar::item {{ border: none; }}
QPushButton {{ background: {button}; border: 1px solid {edge};
    border-radius: 4px; padding: 4px 12px; }}
QPushButton:hover {{ border-color: rgba({accent_rgb}, 190); }}
QPushButton:pressed, QPushButton:checked {{
    background: rgba({accent_rgb}, 70); }}
QPushButton:disabled {{ color: {disabled}; border-color: {border}; }}
QLineEdit {{ background: {deep}; border: 1px solid {edge};
    border-radius: 4px; padding: 3px 6px; }}
QLineEdit:focus {{ border-color: rgb({accent_rgb}); }}
QToolTip {{ background: {button}; color: {bright};
    border: 1px solid {edge}; padding: 4px 6px; }}
QScrollBar:vertical {{ background: transparent; width: 11px; margin: 0; }}
QScrollBar:horizontal {{ background: transparent; height: 11px; margin: 0; }}
QScrollBar::handle {{ background: {thumb}; border-radius: 4px; margin: 2px; }}
QScrollBar::handle:vertical {{ min-height: 28px; }}
QScrollBar::handle:horizontal {{ min-width: 28px; }}
QScrollBar::handle:hover {{ background: {edge}; }}
QScrollBar::add-line, QScrollBar::sub-line {{ width: 0; height: 0; }}
QScrollBar::add-page, QScrollBar::sub-page {{ background: none; }}
"""


#: The grip's grey on each theme's toolbar: a step off the background,
#: like the dots it replaces.
GRIP_COLOURS = {key: colours["grip"] for key, colours in SHEET_THEMES.items()}


@lru_cache(maxsize=201)
def _temperature_colours(temperature: int) -> dict[str, str]:
    return {key: _temperature_colour(temperature, QColor(value),
                                     QColor(COOL_LIGHT_COLOURS[key]),
                                     surface=key in ("deep", "window", "raised", "button")).name()
            for key, value in FORMO_LIGHT_COLOURS.items()}


def formo_colours(mode=None) -> dict[str, str]:
    """The colours used by the shared workspace controls."""
    return _temperature_colours(_appearance(mode).temperature)


def sheet_for(mode: str) -> str:
    """:data:`CHROME_SHEET` with ``mode``'s shades and the accent in force."""
    accent = accent_color()
    return CHROME_SHEET.format(
        accent_rgb=f"{accent.red()}, {accent.green()}, {accent.blue()}",
        **formo_colours(mode))


def app_sheet(mode) -> str:
    """The shared Qt chrome with the chosen theme's colours and accents."""
    appearance = _appearance(mode)
    colours = formo_colours(appearance)
    sheet = (sheet_for(appearance) + FORMO_TYPE + FORMO_SEPARATOR.format(**colours)
             + f"QStatusBar {{ background: {colours['raised']}; }}")
    if appearance.titlebar == TITLE_DARK:
        background = _temperature_colour(appearance.temperature, QColor("#393632"),
                                         QColor("#33363b"), surface=True).name()
        sheet += (f"QToolBar#formo_titlebar {{ background: {background}; }}"
                  "QToolBar#formo_titlebar QLabel, QToolBar#formo_titlebar QToolButton"
                  " { color: #faf7f2; }")
    return sheet


def canvas_colour() -> tuple[float, float, float]:
    temperature = _appearance().temperature
    if temperature == WARM_TEMPERATURE:
        return FORMO_CANVAS
    colour = _temperature_colour(temperature, QColor("#f4f4f2"), QColor("#f1f3f7"), surface=True)
    return tuple(channel / 255 for channel in colour.getRgb()[:3])


#: The active tool's outline on each theme: a thin, quiet grey border and
#: nothing inside, as FORMO · 方墨 always had it — Fusion's bright edge read
#: too heavy, a fill too loud (the user, 0.6.1).
ACTIVE_COLOURS = {key: colours["active"] for key, colours in SHEET_THEMES.items()}


def active_tool_colour() -> QColor:
    """The active tool's outline for the theme in force."""
    return QColor(formo_colours()["active"])


#: The icons' ink on each theme: a very light or very dark grey, softer
#: than the text — pure white or black lines glared (the user, 0.6.1).
ICON_INKS = {FORMO: "#322e2a", FORMO_CHARCOAL: "#322e2a", LIGHT: "#55595f"}


def icon_ink() -> QColor:
    """The icons' ink for the theme in force."""
    return _temperature_colour(_appearance().temperature, QColor(ICON_INKS[FORMO]),
                               QColor(ICON_INKS[LIGHT]))


def grip_colour() -> QColor:
    """The grip's grey for the theme in force."""
    return QColor(formo_colours()["grip"])


def _in_toolbar(widget) -> bool:
    from PySide6.QtWidgets import QToolBar, QToolButton
    return (isinstance(widget, QToolButton)
            and isinstance(widget.parentWidget(), QToolBar))


class ChromeStyle(QProxyStyle):
    """Fusion, with the toolbars' grip drawn as one thin grey line instead
    of two columns of dots — narrower and quieter, in every theme (the
    user's choice). Drawn by the style, not a stylesheet: see
    :func:`app_sheet`. views/floating_toolbar.py builds on it."""

    #: Room the grip takes along the bar (Fusion's dots take 9 px).
    GRIP_EXTENT = 7
    #: Gap between the line's ends and the bar's edges.
    GRIP_INSET = 6

    def pixelMetric(self, metric, option=None, widget=None):
        if metric == QStyle.PM_ToolBarExtensionExtent:
            return 20  # Room for the reviewed 16 px overflow glyph.
        if metric == QStyle.PM_ToolBarHandleExtent:
            return self.GRIP_EXTENT
        return super().pixelMetric(metric, option, widget)

    #: Corner radius of the active tool's outline.
    ACTIVE_RADIUS = 3

    _ARROWS = {QStyle.PE_IndicatorArrowDown: "chevron_down",
                  QStyle.PE_IndicatorArrowUp: "chevron_up",
                  QStyle.PE_IndicatorArrowLeft: "chevron_left",
                  QStyle.PE_IndicatorArrowRight: "chevron_right"}

    def standardIcon(self, which, option=None, widget=None):
        if which == QStyle.SP_LineEditClearButton:
            from views.icons import tool_icon
            return tool_icon("window_close")
        return super().standardIcon(which, option, widget)

    def drawPrimitive(self, element, option, painter, widget=None):
        mark = self._ARROWS.get(element)
        if element == QStyle.PE_IndicatorCheckBox and not option.state & QStyle.State_NoChange:
            mark = "check_on" if option.state & QStyle.State_On else "check_off"
        if mark:
            from views.glyphs import draw
            rect = QRectF(option.rect)
            size = min(rect.width(), rect.height(), 20)
            bounds = QRectF(0, 0, size, size)
            bounds.moveCenter(rect.center())
            draw(painter, mark, bounds, option.palette.buttonText().color(), small=size <= 16)
            return
        if (element == QStyle.PE_PanelButtonTool
                and option.state & QStyle.State_On
                and _in_toolbar(widget)):
            # The active (checked) tool: a thin outline, nothing inside.
            painter.save()
            painter.setRenderHint(QPainter.Antialiasing, True)
            painter.setPen(QPen(active_tool_colour(), 1.0))
            painter.setBrush(Qt.NoBrush)
            painter.drawRoundedRect(QRectF(option.rect).adjusted(
                0.5, 0.5, -0.5, -0.5), self.ACTIVE_RADIUS, self.ACTIVE_RADIUS)
            painter.restore()
            return
        if element == QStyle.PE_IndicatorToolBarSeparator:
            # Between groups of tools: the grip's thin grey line, so every
            # line on a bar is one and the same.
            r, inset = option.rect, self.GRIP_INSET
            if option.state & QStyle.State_Horizontal:
                line = QRect(r.center().x(), r.top() + inset,
                             1, max(1, r.height() - 2 * inset))
            else:
                line = QRect(r.left() + inset, r.center().y(),
                             max(1, r.width() - 2 * inset), 1)
            painter.fillRect(line, grip_colour())
            return
        if element != QStyle.PE_IndicatorToolBarHandle:
            super().drawPrimitive(element, option, painter, widget)
            return
        r, inset = option.rect, self.GRIP_INSET
        if option.state & QStyle.State_Horizontal:   # a horizontal bar
            line = QRect(r.center().x(), r.top() + inset,
                         1, max(1, r.height() - 2 * inset))
        else:
            line = QRect(r.left() + inset, r.center().y(),
                         max(1, r.width() - 2 * inset), 1)
        painter.fillRect(line, grip_colour())


def _luminance(colour: QColor) -> float:
    """Relative luminance (0 black … 1 white), as the web's contrast
    guidelines reckon it."""
    def lin(c: float) -> float:
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4
    return (0.2126 * lin(colour.redF()) + 0.7152 * lin(colour.greenF())
            + 0.0722 * lin(colour.blueF()))


class SelectionAccent(NamedTuple):
    line: str
    fill: str
    marker: str

    def style(self, leading: str) -> str:
        """Fill and leading marker for a control with reserved side borders."""
        return (f"background:{self.fill}; color:palette(text); border-radius:0;"
                f"border-{leading}-color:{self.marker};")

    def paint(self, painter, rect, direction) -> None:
        """Draw the same selection behind a custom-painted control."""
        painter.fillRect(rect, QColor(self.fill))
        marker = QRect(rect)
        marker.setWidth(min(rect.width(), FORMO_SELECTION_MARKER_PX))
        if direction == Qt.RightToLeft:
            marker.moveRight(rect.right())
        painter.fillRect(marker, QColor(self.marker))


_ORANGE_ACCENT = QColor(*ACCENTS[0][2]).name()


def selection_accent() -> SelectionAccent:
    return _selection_colours(accent_color().name())


def modeling_accent() -> tuple[float, float, float] | None:
    base = accent_color().name()
    if base == _ORANGE_ACCENT:
        return None  # Keep the modeling tools' existing orange defaults.
    return QColor(_selection_colours(base).line).getRgbF()[:3]


@lru_cache(maxsize=16)
def _selection_colours(base: str) -> SelectionAccent:
    if base == _ORANGE_ACCENT:
        return SelectionAccent("#ee5d19", "#fce1cf", "#b72e07")
    accent = QColor(base)
    # Composite over a shared paper colour so the rail and tree tint match.
    paper = QColor("#faf9f7").getRgb()[:3]
    fill = QColor(*(round(.82 * bg + .18 * ink)
                    for bg, ink in zip(paper, accent.getRgb()[:3])))

    def ink_on(colour, background, contrast):
        target = (_luminance(background) + .05) / contrast - .05
        while _luminance(colour) > target:
            colour = colour.darker(110)
        return colour

    line = ink_on(accent, QColor("#edeef0"), 3).name()
    marker = ink_on(accent, fill, 4.5).name()
    return SelectionAccent(line, fill.name(), marker)


def text_on(background: QColor) -> QColor:
    """The text colour that reads on ``background``: black on a light one
    (the White and Light grey accents, a pale system accent), else white."""
    if _luminance(background) >= 0.45:
        return QColor(0, 0, 0)
    return QColor(255, 255, 255)


def tokens() -> dict[str, str]:
    """Colours a stylesheet template may name, for the palette in force:
    ``accent_text`` is the text to write on an ``accent_rgb`` background."""
    app = QGuiApplication.instance()
    dark = (app is None
            or app.palette().color(QPalette.Window).lightness() < 128)
    accent = accent_color()
    muted = "#8a94a0" if dark else "#5a6472"
    return {"muted": muted,
            "accent_rgb": f"{accent.red()}, {accent.green()}, "
                          f"{accent.blue()}",
            "accent_text": text_on(accent).name()}


# ---- stylesheet templates that follow the theme ----------------------------

_styled: dict[int, tuple[object, str]] = {}


def style(widget, template: str) -> None:
    """``widget.setStyleSheet(template.format(**tokens()))``, and again on
    every theme change for as long as the widget lives."""
    widget.setStyleSheet(template.format(**tokens()))
    key = id(widget)
    if key not in _styled:
        widget.destroyed.connect(lambda *_a, k=key: _styled.pop(k, None))
    _styled[key] = (widget, template)


def _restyle() -> None:
    t = tokens()
    for widget, template in list(_styled.values()):
        try:
            widget.setStyleSheet(template.format(**t))
        except RuntimeError:            # C++ side already gone
            pass


def _repolish(app) -> None:
    """Qt resolves a stylesheet's ``palette(mid)`` — and the text colour of
    any widget that has a stylesheet — once, at polish time; a later
    ``setPalette`` does not reach them (the tray headers stayed light grey on
    the light theme). Re-setting the sheet re-polishes the widget and its
    children with the palette now in force."""
    from PySide6.QtWidgets import QWidget
    for top in app.topLevelWidgets():
        # Walk the live tree, not allWidgets(): that flat set can still list
        # a widget whose C++ half is gone (the test suite managed it with
        # dialogs whose parent was collected), and wrapping it segfaults.
        for w in [top, *top.findChildren(QWidget)]:
            sheet = w.styleSheet()
            if sheet:
                w.setStyleSheet(sheet)


def _reinherit_palettes(app) -> None:
    """Make every widget take the palette in force again. Once Slate's sheet
    had come and gone, Qt left hundreds of widgets — the Properties and
    Layers tabs among them — holding the palette of that moment and deaf
    to every later theme change: Slate → Dark → Light kept Dark's panels
    (and at times the menu bar) in Light. Parents before children, so each
    inherits the corrected one; a widget with a palette or a stylesheet of
    its own (a colour swatch, the search list) is left as it is."""
    from PySide6.QtWidgets import QWidget
    blank = QPalette()

    def walk(w) -> None:
        if (not w.testAttribute(Qt.WA_SetPalette) and not w.styleSheet()):
            w.setPalette(blank)
        for child in w.children():
            if isinstance(child, QWidget):
                walk(child)

    for top in app.topLevelWidgets():
        walk(top)


def _redraw_icons(app) -> None:
    """The programmatic icons are painted in the palette's ink when built;
    anything tagged with an ``icon_key`` property gets repainted. (The main
    window keeps its own list — see MainWindow._refresh_toolbar_icons.)

    A menu is a top-level widget of its own, and with PySide 6.11.1 asking
    one for its QActions leaves the wrappers of OTHER widgets dead: after an
    accent change the next Open failed in the Styles/Shadows panels («C++
    object already deleted») or F3's menu walk segfaulted (extension bench,
    15-10). Its actions are reached anyway from the window that owns it."""
    from PySide6.QtGui import QAction
    from PySide6.QtWidgets import QAbstractButton, QMenu, QTabWidget
    from views.icons import tool_icon
    for top in app.topLevelWidgets():
        actions = [] if isinstance(top, QMenu) else top.findChildren(QAction)
        for obj in actions + top.findChildren(QAbstractButton):
            key = obj.property("icon_key")
            if key:
                obj.setIcon(tool_icon(str(key)))
        if isinstance(top, QMenu):
            continue
        foldline = getattr(top, "foldline", None)
        if foldline is not None:
            foldline.refresh_icons()
        # Tabs whose page names its icon (the composer's side panels).
        for tabs in top.findChildren(QTabWidget):
            for i in range(tabs.count()):
                page = tabs.widget(i)
                key = page.property("tab_icon_key") if page else None
                if key:
                    tabs.setTabIcon(i, tool_icon(str(key)))


# ---- applying ---------------------------------------------------------------

def apply_accent(app) -> None:
    """Repaint what wears the accent after Preferences changed it."""
    from views import icons, outliner
    from views.viewport import Viewport
    icons.clear_cursor_cache()
    # The Browser's and the Layers tab's row and button icons are kept per
    # palette, and the accent is not in the palette: drawn again.
    outliner.clear_icon_cache()
    if _applied:
        _set_app_sheet(app, app_sheet(_applied))
    _restyle()
    _redraw_icons(app)
    accent = modeling_accent()
    for top in app.topLevelWidgets():
        refresh = getattr(top, "_refresh_toolbar_icons", None)
        if callable(refresh):
            refresh()
        viewports = [top] if isinstance(top, Viewport) else top.findChildren(Viewport)
        for viewport in viewports:
            viewport.set_selection_accent(accent)
        top.update()


# The app-wide sheet this module last set. Another one (an extension's) is
# never replaced or cleared: only ours is ours to change.
_app_sheet = ""
_app_style = None                       # the app's ChromeStyle, kept alive
_applied = None                         # the appearance apply_theme last set


def charcoal_header() -> bool:
    return _appearance().titlebar == TITLE_DARK


def formo_header_ink() -> str:
    return "#faf7f2" if charcoal_header() else "#252421"


def _set_app_sheet(app, sheet: str) -> None:
    global _app_sheet
    current = app.styleSheet()
    if current not in ("", _app_sheet) or current == sheet:
        return
    app.setStyleSheet(sheet)
    _app_sheet = sheet


def apply_theme(app, mode: str | Appearance | None = None) -> bool:
    """Apply the two appearance settings to the running windows."""
    appearance = saved_appearance() if mode is None else _appearance(mode)
    _remember_system_accent(app)
    app.styleHints().setColorScheme(Qt.ColorScheme.Light)
    global _app_style
    # A nonempty Qt stylesheet wraps the installed base in QStyleSheetStyle.
    # Replacing its live base on each palette change can leave child widgets
    # repolishing through a deleted style.
    from shiboken6 import isValid
    current_style = app.style()
    wrapped = current_style.metaObject().className() == "QStyleSheetStyle"
    if not isinstance(current_style, ChromeStyle) and not (
            wrapped and _app_style is not None and isValid(_app_style)):
        _app_style = ChromeStyle("Fusion")
        app.setStyle(_app_style)
    global _applied
    _applied = appearance
    app.setPalette(sheet_palette(appearance))
    _set_app_sheet(app, app_sheet(appearance))
    _reinherit_palettes(app)
    _restyle()
    _repolish(app)
    _redraw_icons(app)
    from views.viewport import Viewport
    colour = canvas_colour()
    for top in app.topLevelWidgets():
        viewports = [top] if isinstance(top, Viewport) else top.findChildren(Viewport)
        for viewport in viewports:
            viewport.set_canvas_colour(colour)
    return False
