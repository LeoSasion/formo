# SPDX-License-Identifier: GPL-3.0-or-later
"""Native workspace layouts and startup units keep Qt's stored preferences."""
import json
from threading import Thread
from urllib.error import HTTPError
from urllib.request import Request, urlopen

import pytest
from PySide6.QtCore import QByteArray, QSettings

from core import units
from scripts import formo_workbench, workbench_workspace
from views.units_start_dialog import ASK_KEY


def test_workbench_workspace_preserves_classic_state_and_remembers_separate_layouts(tmp_path):
    store = QSettings(str(tmp_path / "settings.ini"), QSettings.Format.IniFormat)
    assert workbench_workspace.read(store) == {
        "profile": "foldline", "layout": {"panel": "structure", "visible": None},
        "ask_units": True, "unit_profile": "metric",
    }
    store.setValue("workspace_profiles/foldline/state", QByteArray(b"existing Qt state"))
    store.setValue("workspace_profiles/current", "original")
    units.remember_new_document_units({"length": "cm", "precision": 4}, store)
    assert workbench_workspace.read(store)["profile"] == "original"
    assert not workbench_workspace.read(store)["ask_units"]

    info = workbench_workspace.write(store, {"profile": "cad", "ask_units": False, "unit_profile": "custom"})
    assert info == {"profile": "cad", "layout": {"panel": "layers", "visible": True},
                    "ask_units": False, "unit_profile": "custom"}
    assert units.new_document_units(store)["precision"] == 4
    workbench_workspace.write(store, {"operation": "remember", "profile": "cad",
                                      "layout": {"panel": "drawing", "visible": False}})
    info = workbench_workspace.write(store, {"profile": "bim", "ask_units": False, "unit_profile": "custom"})
    assert info["layout"] == {"panel": "bim", "visible": True}
    info = workbench_workspace.write(store, {"profile": "cad", "ask_units": False, "unit_profile": "custom"})
    assert info["layout"] == {"panel": "drawing", "visible": False}
    info = workbench_workspace.write(store, {"profile": "cad", "ask_units": False, "unit_profile": "custom", "reset": True})
    assert info["layout"] == {"panel": "layers", "visible": True}
    assert store.value("workspace_profiles/foldline/state") == QByteArray(b"existing Qt state")
    assert store.value("workspace_profiles/current") == "cad"


def test_start_unit_profile_only_changes_native_new_documents(tmp_path, monkeypatch):
    def settings():
        return QSettings(str(tmp_path / "workspace.ini"), QSettings.Format.IniFormat)

    monkeypatch.setattr(formo_workbench, "workbench_preferences", settings)
    with formo_workbench.WorkbenchServer(0, None) as server:
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            def request(path, body=None, client="desktop"):
                data = json.dumps(body).encode() if body is not None else None
                headers = {"Content-Type": "application/json", "X-Formo-Client": client}
                with urlopen(Request(server.origin + path, data, headers), timeout=10) as reply:
                    return json.load(reply)

            with pytest.raises(HTTPError, match="404"):
                request("/api/workspace-preferences", client="web")
            initial = request("/api/session", {"kind": "demo"})
            draft = {"profile": "simple", "ask_units": True, "unit_profile": "metric"}
            assert request("/api/workspace-preferences", draft)["layout"] == {"panel": "structure", "visible": False}
            request("/api/session", {"kind": "new", "startup_units": "millimetric", "ask_units": False})
            created = request("/api/session", {"kind": "new"})
            assert created["units"]["settings"]["length"] == "mm"
            assert created["history_state"] == 0 and not created["can_undo"]
            assert settings().value(ASK_KEY) == "0"
            assert units.new_document_units(settings())["precision"] == 0
            previous = request("/api/session/" + initial["session"])
            assert previous["units"] == initial["units"]
            with pytest.raises(HTTPError, match="404"):
                request("/api/session", {"kind": "new", "startup_units": "imperial"}, "web")
        finally:
            server.shutdown()
            thread.join()
