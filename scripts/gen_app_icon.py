"""Generate desktop application icons from the shared FORMO glyph library."""
import struct
import sys
from pathlib import Path

from PySide6.QtCore import QBuffer, QIODevice
from PySide6.QtGui import QColor
from PySide6.QtWidgets import QApplication

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from views import glyphs

ICONS = ROOT / "resources" / "icons"


def png(key, size):
    pm = glyphs.pixmap(key, size, QColor("#252525"))
    buffer = QBuffer()
    buffer.open(QIODevice.WriteOnly)
    if not pm.save(buffer, "PNG"):
        raise RuntimeError(f"Could not encode {key} at {size} px")
    return bytes(buffer.data())


def write_ico(path, images):
    images = {s: data for s, data in images.items() if s <= 256}
    offset = 6 + 16 * len(images)
    entries = bytearray()
    for size, data in images.items():
        entries.extend(struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0,
                                   1, 32, len(data), offset))
        offset += len(data)
    path.write_bytes(struct.pack("<HHH", 0, 1, len(images)) + entries
                     + b"".join(images.values()))


def main():
    app = QApplication.instance() or QApplication([])
    images = {s: png("foldline", s) for s in (16, 32, 48, 64, 128, 256, 512)}
    for size, data in images.items():
        (ICONS / f"formo_{size}.png").write_bytes(data)
    (ICONS / "formo_master.png").write_bytes(png("foldline", 1024))
    (ICONS / "formo.svg").write_text(
        glyphs.svg_data("foldline", "#252525", False).decode(), encoding="utf-8")
    write_ico(ICONS / "formo.ico", images)
    chunks = bytearray()
    for tag, size in ((b"icp4", 16), (b"icp5", 32), (b"icp6", 64),
                      (b"ic07", 128), (b"ic08", 256), (b"ic09", 512)):
        data = images[size]
        chunks.extend(tag + struct.pack(">I", len(data) + 8) + data)
    (ICONS / "formo.icns").write_bytes(b"icns" + struct.pack(">I", len(chunks) + 8) + chunks)


if __name__ == "__main__":
    main()
