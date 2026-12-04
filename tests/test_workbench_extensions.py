# SPDX-License-Identifier: GPL-3.0-or-later
"""Desktop extension wire operations use an isolated copy of the real registry."""
import json
from threading import Thread
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from PySide6.QtCore import QSettings
import pytest

from core import extension_manager as manager
from scripts.formo_workbench import WorkbenchServer
from scripts.workbench_extensions import WorkbenchExtensions


def test_local_extension_lifecycle_and_browser_gate(tmp_path, monkeypatch):
    plugins = tmp_path / "plugins"
    monkeypatch.setattr(manager, "user_plugins_dir", lambda: plugins)
    monkeypatch.setattr(WorkbenchExtensions, "_settings", staticmethod(
        lambda: QSettings(str(tmp_path / "settings.ini"), QSettings.Format.IniFormat)))
    folder = tmp_path / "local"
    folder.mkdir()
    local = folder / "workbench_lifecycle.py"
    code = "def setup(app):\n    pass\n"
    local.write_text(code, encoding="utf-8")
    with WorkbenchServer(0, None) as server:
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            def call(body=None, headers=None):
                request = Request(
                    server.origin + "/api/extensions?language=zh",
                    None if body is None else json.dumps(body).encode(),
                    {"Content-Type": "application/json", **(
                        {"X-Formo-Client": "desktop"} if headers is None else headers)},
                )
                with urlopen(request, timeout=10) as reply:
                    return json.load(reply)

            with pytest.raises(HTTPError, match="404"):
                call(headers={})
            with pytest.raises(HTTPError, match="404"):
                call(headers={"X-Formo-Client": "desktop", "Sec-Fetch-Mode": "cors"})
            reply = call({"op": "source_add", "kind": "folder", "location": str(folder)})
            extension = next(entry for entry in reply["items"] if entry["id"] == "workbench_lifecycle")
            assert extension["available"] and not extension["installed"]
            assert reply["sources"][0]["location"] == str(folder)
            # A fresh workbench process reads the same persisted folder source.
            assert any(row["id"] == extension["id"] for row in WorkbenchExtensions().view("en")["items"])
            ident = extension["id"]
            call({"op": "install", "id": ident})
            target = plugins / ident
            assert (target / "__init__.py").read_text(encoding="utf-8") == code
            call({"op": "disable", "id": ident})
            assert (target / ".disabled").is_file()
            call({"op": "enable", "id": ident})
            assert not (target / ".disabled").exists()
            assert call({"op": "folder"})["folder"] == str(plugins)
            call({"op": "uninstall", "id": ident})
            assert not target.exists() and local.is_file()
            removed = call({"op": "source_remove", "kind": "folder", "location": str(folder)})
            assert not removed["sources"] and all(row["id"] != ident for row in removed["items"])
        finally:
            server.shutdown()
            thread.join()
