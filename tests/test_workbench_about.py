import threading

import pytest

from core import update_check
from core.branding import DOCUMENTATION_URL
from core.version import __version__
from scripts import workbench_about


def test_shared_about_metadata_and_web_capabilities(monkeypatch):
    monkeypatch.setattr(update_check, "LATEST_API", "configured-release-fixture")
    monkeypatch.setattr(update_check, "store_managed", lambda: False)
    desktop = workbench_about.snapshot(True)
    web = workbench_about.snapshot(False)
    assert desktop["version"] == web["version"] == __version__
    assert desktop["docs"] == web["docs"] == DOCUMENTATION_URL
    assert desktop["releases"] == web["releases"] == update_check.RELEASES_PAGE
    assert desktop["update_available"] and not web["update_available"]
    assert desktop["runtime"]["os"] and "os" not in web["runtime"]


def test_desktop_check_deduplicates_and_uses_existing_release_parser(monkeypatch):
    started, release = threading.Event(), threading.Event()
    version = str(int(__version__.split(".")[0]) + 1)
    url = f"{update_check.RELEASES_PAGE}/tag/v{version}"

    def fetch():
        started.set()
        assert release.wait(5)
        return update_check.parse_release({"tag_name": f"v{version}", "html_url": url})

    monkeypatch.setattr(update_check, "LATEST_API", "configured-release-fixture")
    monkeypatch.setattr(update_check, "store_managed", lambda: False)
    monkeypatch.setattr(update_check, "fetch_latest", fetch)
    check = workbench_about.Updates()
    assert check.start() == {"state": "checking"}
    assert started.wait(5)
    assert check.start() == {"state": "checking"}
    release.set()
    for worker in threading.enumerate():
        if worker.name == "formo-workbench-update":
            worker.join(5)
    assert check.status() == {"state": "available", "version": version,
                              "date": "", "notes": "", "url": url}
    monkeypatch.setattr(update_check, "LATEST_API", "")
    with pytest.raises(ValueError, match="configured update check"):
        check.start()
