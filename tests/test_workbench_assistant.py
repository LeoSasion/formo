import json
import pytest
from http.server import BaseHTTPRequestHandler, HTTPServer
from threading import Thread
from time import monotonic, sleep

from PySide6.QtCore import QSettings

from scripts.formo_workbench import Document
from scripts.workbench_assistant import Assistant


def test_switch_provider_never_reuses_another_key(tmp_path, monkeypatch):
    from core import ai
    store = QSettings(str(tmp_path / "provider.ini"), QSettings.Format.IniFormat)
    assistant, doc = Assistant(), Document()
    monkeypatch.setattr(ai, "env_key", lambda provider: None)
    monkeypatch.setattr(ai, "list_models", lambda provider, key, url: [provider, key])

    def call(provider, action="save", key=""):
        return assistant.call("test", doc, dict(action=action, provider=provider, key=key), store)

    try:
        call("auto", key="sk-test")
        call("groq")
        assert not store.value("ia/api_key")
        with pytest.raises(ValueError, match="API key"):
            call("groq", "models")
        # An older checkout may already have left an unrelated active key.
        store.setValue("ia/api_key", "sk-test")
        monkeypatch.setattr(ai, "env_key", lambda provider: ("GROQ_API_KEY", "gsk_env"))
        call("groq", "models")
        assert assistant.jobs["test"][1].result(timeout=2)["models"] == ["groq", "gsk_env"]
        call("groq")
        assert not store.value("ia/api_key") and not store.value("ia/claves/groq")
        call("groq", key="gsk_test")
        call("auto")
        assert store.value("ia/api_key") == "sk-test"
        call("groq")
        assert store.value("ia/api_key") == "gsk_test"
    finally:
        assistant.close()


def test_assistant_uses_actual_provider_adapter_without_editing_document(tmp_path):
    received = []

    class Provider(BaseHTTPRequestHandler):
        def do_POST(self):
            assert self.path == "/v1/chat/completions"
            received.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
            self.answer({"choices": [{"message": {"content": "Select Canopy to inspect it."}}]})

        def do_GET(self):
            assert self.path == "/v1/models"
            self.answer({"data": [{"id": "llava:qa"}, {"id": "embeddings"}]})

        def answer(self, result):
            body = json.dumps(result).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    with HTTPServer(("127.0.0.1", 0), Provider) as server:
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        store = QSettings(str(tmp_path / "prefs.ini"), QSettings.Format.IniFormat)
        doc = Document()
        assistant = Assistant()
        options = {"provider": "ollama", "model": "llava:qa", "url": f"http://127.0.0.1:{server.server_port}"}

        def call(action, **extra):
            return assistant.call("test", doc, {"action": action, **options, **extra}, store)

        def finished(job):
            deadline = monotonic() + 5
            while monotonic() < deadline:
                reply = call("status", job=job["job"])
                if "job" not in reply:
                    return reply
                sleep(0.01)
            raise AssertionError("No local provider reply")

        try:
            assert call("save")["settings"] == options
            assert call("load")["settings"] == options
            assert finished(call("models"))["models"] == ["llava:qa"]
            answer = finished(call("send", messages=[{"role": "user", "text": "How do I inspect the canopy?"}]))
            assert answer["answer"] == "Select Canopy to inspect it."
            assert received[-1]["messages"][-1]["content"] == "How do I inspect the canopy?"
            assert not doc.history.undo_stack
        finally:
            assistant.close()
            server.shutdown()
            worker.join(timeout=5)
