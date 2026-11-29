"""Generate the file association icons from the same glyphs as the application."""
from gen_app_icon import QApplication, ICONS, png, write_ico


def build():
    app = QApplication.instance() or QApplication([])
    for ext, mime in (("igz", "application-x-formo"), ("skp", "application-vnd.sketchup.skp"),
                      ("dae", "model-vnd.collada+xml")):
        images = {}
        for size in (16, 24, 32, 48, 64, 128, 256, 512):
            data = png("file_" + ext, size)
            images[size] = data
            path = ICONS / "hicolor" / f"{size}x{size}" / "mimetypes"
            path.mkdir(parents=True, exist_ok=True)
            (path / f"{mime}.png").write_bytes(data)
        write_ico(ICONS / "mimetypes" / f"formo-{ext}.ico", images)


if __name__ == "__main__":
    build()
