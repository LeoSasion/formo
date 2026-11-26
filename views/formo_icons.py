"""Outline icons for the FORMO · 方墨 toolbars, on a 32-unit grid."""
from functools import lru_cache

from PySide6.QtCore import QPointF, QRectF, Qt
from PySide6.QtGui import QColor, QIcon, QPainter, QPainterPath, QPen, QPixmap, QPolygonF


# Each sequence is a continuous pen stroke. Open corners and arrowheads
# stay distinct on small screens and when a tool is checked.
_STROKES = {
    "select": [
        [(9, 4), (24, 16), (17, 17), (21, 25), (18, 27), (14, 19), (10, 24), (9, 4)],
    ],
    "line": [[(6, 26), (26, 6)]],
    "rectangle": [[(5, 7), (27, 7), (27, 25), (5, 25), (5, 7)]],
    "pushpull": [
        [(4, 14), (11, 11)], [(21, 11), (28, 14), (16, 18), (4, 14), (4, 26),
         (16, 31), (28, 26), (28, 14)], [(16, 18), (16, 31)],
        [(16, 14), (16, 1)], [(12, 5), (16, 1), (20, 5)],
    ],
    "move": [
        [(5, 16), (27, 16)], [(16, 5), (16, 27)], [(8, 13), (5, 16), (8, 19)],
        [(24, 13), (27, 16), (24, 19)], [(13, 8), (16, 5), (19, 8)],
        [(13, 24), (16, 27), (19, 24)],
    ],
    "rotate": [[(22, 16), (26, 20), (29, 15)]],
    "tape": [
        [(5, 11), (5, 21)], [(27, 11), (27, 21)], [(7, 16), (25, 16)],
        [(11, 13), (7, 16), (11, 19)], [(21, 13), (25, 16), (21, 19)],
    ],
    "new_file": [[(7, 4), (18, 4), (25, 11), (25, 28), (7, 28), (7, 4)],
                 [(18, 4), (18, 11), (25, 11)]],
    "open_folder": [[(3, 25), (3, 7), (12, 7), (15, 10), (26, 10), (26, 13)],
                    [(3, 25), (8, 13), (30, 13), (25, 25), (3, 25)]],
    "save": [[(5, 5), (22, 5), (27, 10), (27, 27), (5, 27), (5, 5)],
             [(10, 5), (10, 13), (22, 13), (22, 5)],
             [(10, 26), (10, 18), (22, 18), (22, 26)], [(18, 6), (18, 10)]],
    "undo": [[(11, 4), (5, 10), (11, 16)]],
    "redo": [[(21, 4), (27, 10), (21, 16)]],
    "offset": [[(4, 9), (22, 9), (22, 23), (4, 23), (4, 9)],
               [(10, 14), (28, 14), (28, 28), (10, 28), (10, 14)]],
    "flip": [[(12, 8), (3, 25), (12, 25)], [(16, 4), (16, 28)],
             [(20, 8), (29, 25), (20, 25)]],
    "section": [[(5, 26), (5, 5), (26, 5), (26, 26), (5, 26)],
                [(9, 26), (26, 9)], [(17, 26), (26, 17)], [(23, 26), (26, 23)]],
    "scale": [[(5, 9), (5, 27), (23, 27)], [(8, 24), (26, 6)],
              [(19, 6), (26, 6), (26, 13)]],
    "camera_settings": [[(3, 10), (10, 10), (12, 6), (20, 6), (23, 10),
                         (29, 10), (29, 26), (3, 26), (3, 10)]],
    "zoom_extents": [[(4, 11), (4, 4), (11, 4)], [(21, 4), (28, 4), (28, 11)],
                     [(28, 21), (28, 28), (21, 28)], [(11, 28), (4, 28), (4, 21)]],
    "view_iso": [[(16, 3), (28, 10), (28, 23), (16, 30), (4, 23), (4, 10), (16, 3)],
                 [(4, 10), (16, 17), (28, 10)], [(16, 17), (16, 30)]],
    "view_top": [[(5, 5), (27, 5), (27, 27), (5, 27), (5, 5)],
                 [(10, 19), (16, 10), (22, 19)], [(16, 11), (16, 23)]],
    "foldline": [[(2, 15), (24, 2), (30, 6), (30, 26), (11, 26), (2, 30), (2, 15)],
                 [(2, 30), (8, 22), (30, 6)], [(24, 2), (24, 10)]],
    "model": [[(2, 25), (11, 10), (15, 13), (19, 6), (30, 25), (2, 25)],
              [(11, 10), (20, 25)], [(15, 13), (22, 25)]],
    "present": [[(8, 5), (26, 16), (8, 27), (8, 5)]],
    "zoom": [[(21, 21), (29, 29)]],
    "share_model": [[(25, 9), (25, 19)], [(20, 14), (30, 14)]],
    "file_export": [[(4, 17), (4, 27), (28, 27), (28, 17)], [(16, 20), (16, 4)],
                    [(9, 11), (16, 4), (23, 11)]],
}


def _draw(p, key, ink):
    for stroke in _STROKES.get(key, ()):
        p.drawPolyline(QPolygonF([QPointF(x, y) for x, y in stroke]))
    if key == "rotate":
        p.drawArc(QRectF(6, 6, 20, 20), 310 * 16, -331 * 16)
    elif key == "orbit":
        p.drawArc(QRectF(4, 8, 24, 18), 83 * 16, 326 * 16)
        p.setBrush(ink)
        p.drawEllipse(QPointF(23, 9), 2.2, 2.2)
    elif key in ("undo", "redo"):
        if key == "redo":
            p.translate(32, 0)
            p.scale(-1, 1)
        path = QPainterPath(QPointF(5, 10))
        path.lineTo(16, 10)
        path.cubicTo(30, 10, 30, 27, 14, 27)
        path.lineTo(11, 27)
        p.drawPath(path)
    elif key == "camera_settings":
        p.drawEllipse(QPointF(16, 17.5), 5.2, 5.2)
    elif key == "zoom":
        p.drawEllipse(QPointF(13, 13), 10, 10)
    elif key == "share_model":
        p.drawEllipse(QPointF(12, 9), 5, 5)
        path = QPainterPath(QPointF(22, 27))
        path.lineTo(2, 27)
        path.cubicTo(2, 14, 21, 14, 22, 27)
        p.drawPath(path)


@lru_cache(maxsize=None)
def formo_icon(key, light_ink=False):
    """Render above the largest supported toolbar size for crisp HiDPI edges."""
    icon = QIcon()
    for state, colour in ((QIcon.Off, "#faf7f2" if light_ink else "#191817"),
                          (QIcon.On, "#923706" if light_ink else "#cc4108")):
        ink = QColor("#e95419" if key == "foldline" else colour)
        pixmap = QPixmap(192, 192)
        pixmap.fill(Qt.transparent)
        p = QPainter(pixmap)
        p.setRenderHint(QPainter.Antialiasing)
        p.scale(6, 6)
        width = 1.35 if key in ("select", "line", "rectangle", "pushpull", "move",
                                "rotate", "tape", "orbit", "foldline") else 1.75
        p.setPen(QPen(ink, width, Qt.SolidLine, Qt.RoundCap, Qt.RoundJoin))
        _draw(p, key, ink)
        p.end()
        icon.addPixmap(pixmap, QIcon.Normal, state)
    return icon
