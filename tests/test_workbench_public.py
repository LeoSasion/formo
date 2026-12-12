import json
from threading import Thread
from urllib.error import HTTPError
from urllib.request import Request, urlopen

import pytest

from core import paths
from scripts.formo_workbench import WorkbenchServer, checked_public_origin


def test_https_proxy_keeps_browser_preferences_and_documents_isolated(tmp_path, monkeypatch):
    monkeypatch.setattr(paths, "user_log_dir", lambda: tmp_path)
    web = tmp_path / "dist"
    web.mkdir()
    (web / "index.html").write_text("FORMO")
    public = "https://formo.example.test"
    with WorkbenchServer(0, web, public) as server:
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()

        def call(path, payload=None, *, cookie=None, origin=public, host="formo.example.test", client="web"):
            headers = {"Host": host, "X-Formo-Client": client}
            if origin:
                headers["Origin"] = origin
            if cookie:
                headers["Cookie"] = cookie
            if payload is not None:
                headers["Content-Type"] = "application/json"
            request = Request(server.origin + path, data=None if payload is None else json.dumps(payload).encode(),
                              headers=headers)
            with urlopen(request, timeout=5) as response:
                data = response.read()
                if response.headers.get_content_type() == "application/json":
                    data = json.loads(data)
                return data, response.headers

        try:
            for invalid in ["http://formo.example.test", public + "/", "https://user@formo.example.test"]:
                with pytest.raises(ValueError):
                    checked_public_origin(invalid)
            page, headers = call("/", origin=None)
            assert page == b"FORMO"
            cookie = headers["Set-Cookie"]
            assert all(flag in cookie for flag in ("__Host-", "Path=/", "Secure", "HttpOnly", "SameSite=Strict"))
            session_a = cookie.split(";", 1)[0]
            session_b = call("/", origin=None)[1]["Set-Cookie"].split(";", 1)[0]
            assert session_a != session_b
            with pytest.raises(HTTPError, match="403"):
                call("/api/session", {}, origin="https://other.example.test", cookie=session_a)
            with pytest.raises(HTTPError, match="403"):
                call("/", origin=None, host="127.0.0.1")
            with pytest.raises(HTTPError, match="404"):
                call("/api/session", {}, cookie=session_a, client="desktop")

            options = "/api/import-preferences?general=1"
            settings = {"obj_unit": "cm", "navigation": {"invert_wheel": True, "invert_orbit_y": False,
                        "middle_drag_pans": False, "chinese": True, "sidebar_labels": True}}
            call(options, settings, cookie=session_a)
            assert call(options, cookie=session_a)[0]["obj_unit"] == "cm"
            assert call(options, cookie=session_a)[0]["navigation"]["sidebar_labels"] is True
            assert call(options, cookie=session_b)[0]["obj_unit"] == "m"
            assert call(options, cookie=session_b)[0]["navigation"]["sidebar_labels"] is False

            session = call("/api/session", {"kind": "new"}, cookie=session_a)[0]["session"]
            model = f"/api/session/{session}"
            call(model + "/command", {"op": "line", "start": [0, 0, 0], "end": [1, 0, 0]}, cookie=session_a)
            call(model + "/heartbeat", {}, cookie=session_a)
            assert call(model, cookie=session_a)[0]["can_undo"]
            with pytest.raises(HTTPError, match="404"):
                call(model + "/download", cookie=session_b)
            call(model + "/retire", {}, cookie=session_a)
            with pytest.raises(HTTPError, match="404"):
                call(model, cookie=session_a)
        finally:
            server.shutdown()
            worker.join(timeout=5)
