"""Clickable standard views, oriented by the live model camera."""
from PySide6.QtCore import QPoint, QPointF, Qt
from PySide6.QtGui import QPainter, QPolygonF, QVector3D
from PySide6.QtWidgets import QWidget

from core.i18n import tr


class OrientationCube(QWidget):
    # Corner indices use one bit per axis: X=1, Y=2, Z=4.
    FACES = (
        ("top", "Top", (0, 0, 1), (4, 5, 7, 6)),
        ("bottom", "Bottom", (0, 0, -1), (0, 2, 3, 1)),
        ("front", "Front", (0, -1, 0), (0, 1, 5, 4)),
        ("back", "Back", (0, 1, 0), (2, 6, 7, 3)),
        ("right", "Right", (1, 0, 0), (1, 3, 7, 5)),
        ("left", "Left", (-1, 0, 0), (0, 4, 6, 2)),
    )

    def __init__(self, parent, orient):
        super().__init__(parent)
        self.orient = orient
        self.faces = []
        self.basis = None
        self.setFixedSize(84, 84)
        self.setCursor(Qt.PointingHandCursor)
        self.setToolTip(tr("Click a face for its standard view"))
        self.setAccessibleName(tr("View orientation"))
        self.hide()

    def follow(self, viewport):
        origin = viewport.mapTo(self.parentWidget(), QPoint(viewport.width() - self.width() - 20, 11))
        if self.pos() != origin:
            self.move(origin)
        if self.isHidden():
            self.show()
            self.raise_()
        matrix = viewport.camera.view_matrix()
        basis = tuple(matrix.row(i).toVector3D().toTuple() for i in range(3))
        if self.basis == basis:
            return
        self.basis = basis
        corners = []
        for index in range(8):
            corner = QVector3D(*(1 if index & bit else -1 for bit in (1, 2, 4)))
            point = matrix.mapVector(corner)
            corners.append(QPointF(42 + 24 * point.x(), 42 - 24 * point.y()))
        self.faces.clear()
        for key, label, normal, indices in self.FACES:
            facing = matrix.mapVector(QVector3D(*normal)).z()
            if facing > 0.0001:
                polygon = QPolygonF([corners[i] for i in indices])
                self.faces.append((key, label, facing, polygon))
        self.update()

    def paintEvent(self, event):
        painter = QPainter(self)
        painter.setRenderHint(QPainter.Antialiasing)
        font = painter.font()
        font.setPixelSize(11)
        painter.setFont(font)
        for key, label, facing, polygon in self.faces:
            pal = self.palette()
            shade = pal.base() if key == "top" else pal.button() if key in ("front", "back") else pal.midlight()
            painter.setBrush(shade)
            painter.setPen(pal.text().color())
            painter.drawPolygon(polygon)
            if facing > 0.32:
                painter.drawText(polygon.boundingRect(), Qt.AlignCenter, tr(label))
        painter.end()

    def mousePressEvent(self, event):
        if event.button() == Qt.LeftButton:
            for key, _, _, polygon in self.faces:
                if polygon.containsPoint(event.position(), Qt.OddEvenFill):
                    self.orient(key)
                    return
        super().mousePressEvent(event)
