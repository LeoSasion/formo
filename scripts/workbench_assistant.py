# SPDX-License-Identifier: GPL-3.0-or-later
"""Desktop assistant provider calls, shared with the Qt provider adapters."""

import base64
import binascii
from concurrent.futures import ThreadPoolExecutor
from uuid import uuid4

from core import ai


DEFAULT_URL = "http://localhost:11434"


class Assistant:
    def __init__(self):
        self.workers = ThreadPoolExecutor(max_workers=2, thread_name_prefix="formo-assistant")
        self.jobs = {}

    def close(self):
        self.workers.shutdown(wait=False, cancel_futures=True)

    def stop(self, session):
        if job := self.jobs.pop(session, None):
            job[1].cancel()

    def _settings(self, store):
        return {
            "provider": str(store.value("ia/proveedor", "auto")),
            "model": str(store.value("ia/modelo", "")),
            "url": str(store.value("ia/ollama_url", DEFAULT_URL)),
        }

    def call(self, session, doc, args, store):
        action = args.get("action")
        if action == "load":
            return {"settings": self._settings(store)}
        if action == "stop":
            self.stop(session)
            return {}
        if action == "status":
            job = self.jobs.get(session)
            if job is None or job[0] != args.get("job"):
                raise ValueError("This assistant request has ended.")
            if not job[1].done():
                return {"job": job[0]}
            self.jobs.pop(session)
            try:
                return job[1].result()
            except Exception as error:
                return {"error": str(error)}

        if action not in ("save", "models", "test", "send"):
            raise ValueError("Choose an assistant action.")
        provider, model, url, entered_key = (args.get(name, "") for name in ("provider", "model", "url", "key"))
        if (not all(isinstance(value, str) and len(value) <= 4096 for value in (provider, model, url, entered_key))
                or provider not in (*ai.PROVIDERS, "auto")):
            raise ValueError("Choose a valid connection.")
        model, url, entered_key = model.strip(), url.strip() or DEFAULT_URL, entered_key.strip()
        # Qt's ia/api_key is the active key, not a fallback for other providers.
        key_name = f"ia/claves/{provider}"
        active = store.value("ia/proveedor", "auto")
        stored_key = str(store.value(key_name, "") or "")
        if provider == active == "auto":
            stored_key = str(store.value("ia/api_key", stored_key) or "")
        key = entered_key or stored_key
        actual = ai.detect_provider(key) if provider == "auto" else provider
        if action == "save":
            if active == "auto" and provider != active:
                store.setValue("ia/claves/auto", store.value("ia/api_key", ""))
            for name, value in (("proveedor", provider), ("modelo", model), ("ollama_url", url)):
                store.setValue(f"ia/{name}", value)
            store.setValue("ia/api_key", key)
            if key:
                store.setValue(key_name, key)
            store.sync()
            return {"settings": self._settings(store)}

        if not key and (entry := ai.env_key(actual)):
            key = entry[1]
        if session in self.jobs:
            raise ValueError("Wait for the current assistant request or stop it first.")
        if actual != "ollama" and not key:
            raise ValueError("Enter an API key for this provider.")
        model = model or ai.DEFAULT_MODELS[actual]
        messages = args.get("messages", [])
        if action == "send" and (not isinstance(messages, list) or not 1 <= len(messages) <= 20
                or any(not isinstance(item, dict) or item.get("role") not in ("assistant", "user")
                       or not isinstance(item.get("text"), str) or len(item["text"]) > 32000 for item in messages)):
            raise ValueError("Enter a message for the assistant.")
        if action == "send":
            messages = [{"role": item["role"], "text": item["text"]} for item in messages]
            if attachment := args.get("attachment"):
                try:
                    encoded = attachment["data"]
                    if not isinstance(encoded, str) or len(encoded) > 3_000_000:
                        raise ValueError
                    data = base64.b64decode(encoded, validate=True)
                    mime = ("image/png" if data.startswith(b"\x89PNG\r\n\x1a\n") else
                            "image/jpeg" if data.startswith(b"\xff\xd8\xff") else None)
                    if mime is None or messages[-1]["role"] != "user":
                        raise ValueError
                except (TypeError, KeyError, ValueError, binascii.Error) as error:
                    raise ValueError("Choose a PNG or JPEG image under 2 MiB.") from error
                if not ai.supports_vision(actual, model):
                    raise ValueError("Choose a model that can read images.")
                messages[-1].update(image_b64=encoded, image_mime=mime)
        document = doc.name
        language = "Chinese" if args.get("chinese") is True else "English"

        def run():
            if action == "models":
                return {"models": ai.list_models(actual, key, url)}
            if action == "test":
                ok, message = ai.probar_conexion(actual, model, key, url)
                return {"notice" if ok else "error": message}
            system = (f"You are the FORMO drafting and modeling assistant. The active document is {document!r}. "
                      f"Respond in the user's language, or {language} when unclear. Explain steps and ask for "
                      "model details when needed. You cannot modify the document in this conversation.")
            answer = ai.chat(actual, model, key, system, messages, url, timeout=45, retries=0, max_tokens=4096)
            return {"answer": ai.strip_thoughts(answer).strip()[:32000]}

        identifier = uuid4().hex
        self.jobs[session] = (identifier, self.workers.submit(run))
        return {"job": identifier}
