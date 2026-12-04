# SPDX-License-Identifier: GPL-3.0-or-later
"""Encode registered surface images for the workbench renderer."""
from base64 import b64encode
from functools import lru_cache
from hashlib import sha256
from pathlib import Path

from PySide6.QtCore import QBuffer, QIODevice, QSize, Qt
from PySide6.QtGui import QImageReader

from core.texture import image_has_cutout

MAX_TEXTURE_EDGE = 2048


def texture_asset(path):
    if not path:
        return None
    try:
        path = Path(path)
        stamp = path.stat()
        return _texture_asset(str(path), stamp.st_mtime_ns, stamp.st_size)
    except (OSError, TypeError, ValueError):
        return None


@lru_cache(maxsize=24)
def _texture_asset(path, _modified, _size):
    reader = QImageReader(path)
    size = reader.size()
    if not size.isValid():
        return None
    if max(size.width(), size.height()) > MAX_TEXTURE_EDGE:
        reader.setScaledSize(size.scaled(QSize(MAX_TEXTURE_EDGE, MAX_TEXTURE_EDGE),
                                         Qt.AspectRatioMode.KeepAspectRatio))
    image = reader.read()
    if image.isNull():
        return None
    buffer = QBuffer()
    if not buffer.open(QIODevice.OpenModeFlag.WriteOnly) or not image.save(buffer, "PNG"):
        return None
    data = bytes(buffer.data())
    return sha256(data).hexdigest(), {
        "png": b64encode(data).decode("ascii"),
        "alpha": image.hasAlphaChannel() and image_has_cutout(path),
    }
