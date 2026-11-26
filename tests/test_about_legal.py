"""The About dialog presents the product and its GPL legal notices."""
from PySide6.QtWidgets import QLabel

from core.branding import APP_NAME, COPYRIGHT_NOTICE
from views.about_dialog import AboutDialog


def test_about_keeps_attribution_in_legal_notice():
    dialog = AboutDialog(None, "1.2.3")
    try:
        assert APP_NAME in dialog.windowTitle()
        paragraphs = [label.text() for label in dialog.findChildren(QLabel)]
        assert [p for p in paragraphs if COPYRIGHT_NOTICE in p] == [
            p for p in paragraphs if "GPL-3.0-or-later" in p]
        assert any(COPYRIGHT_NOTICE in p and "LICENSE" in p for p in paragraphs)
        assert not any("Created by" in p or "With contributions from" in p for p in paragraphs)
    finally:
        dialog.close()
