"""Product identity and migration from the upstream Qt preferences."""
from __future__ import annotations

APP_NAME = "FORMO · 方墨"
APP_SLUG = "formo"
APP_ORGANIZATION = "FORMO"
UPSTREAM_REPOSITORY = "https://github.com/ingelibre/ingetrazo"
DOCUMENTATION_URL = "https://ingetrazo-docs.pages.dev/"
COPYRIGHT_NOTICE = "Copyright © 2026 Marco Sumari Tellez and IngeTrazo contributors."
LEGACY_APP_NAME = "IngeTrazo"


def configure_qt_identity() -> None:
    """Select the new settings namespace and import existing preferences once."""
    from PySide6.QtCore import QCoreApplication, QSettings

    QCoreApplication.setOrganizationName(APP_ORGANIZATION)
    QCoreApplication.setApplicationName(APP_NAME)
    current = QSettings()
    marker = "migration/original_preferences"
    if not current.value(marker, False, type=bool):
        previous = QSettings(LEGACY_APP_NAME, LEGACY_APP_NAME)
        for key in previous.allKeys():
            if not current.contains(key):
                current.setValue(key, previous.value(key))
        current.setValue(marker, True)
        current.sync()
