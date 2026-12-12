# SPDX-License-Identifier: GPL-3.0-or-later
"""Product identity and on-demand release checks for the shared workbench."""

from dataclasses import asdict
import platform
import threading

from PySide6 import __version__ as pyside_version
from PySide6.QtCore import qVersion

from core import _native, update_check
from core.branding import COPYRIGHT_NOTICE, DOCUMENTATION_URL
from core.version import __version__
from views.about_dialog import _build, _os_name


def snapshot(desktop):
    return {
        "version": __version__,
        "docs": DOCUMENTATION_URL,
        "releases": update_check.RELEASES_PAGE,
        "copyright": COPYRIGHT_NOTICE,
        "update_available": desktop and bool(update_check.LATEST_API) and not update_check.store_managed(),
        "runtime": {"engine": _native.engine(), "qt": qVersion(), "pyside": pyside_version,
                    "python": platform.python_version(),
                    **({"os": _os_name(), "build": _build()} if desktop else {})},
    }


class Updates:
    def __init__(self):
        self._lock = threading.Lock()
        self._status = {"state": "idle"}

    def status(self):
        with self._lock:
            return self._status.copy()

    def start(self):
        if not update_check.LATEST_API or update_check.store_managed():
            raise ValueError("This installation does not have a configured update check.")
        with self._lock:
            if self._status["state"] == "checking":
                return self._status.copy()
            self._status = {"state": "checking"}
        threading.Thread(target=self._check, name="formo-workbench-update", daemon=True).start()
        return self.status()

    def _check(self):
        try:
            latest = update_check.fetch_latest()
            status = {"state": "available" if update_check.is_newer(latest.version) else "current",
                      **asdict(latest)}
        except update_check.UpdateCheckError as exc:
            status = {"state": "failed", "error": str(exc)}
        with self._lock:
            self._status = status
