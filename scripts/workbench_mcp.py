# SPDX-License-Identifier: GPL-3.0-or-later
"""The scoped MCP capability of a native workbench document."""
from dataclasses import dataclass, field
from pathlib import Path
from secrets import compare_digest, token_urlsafe
import sys
from time import monotonic
from uuid import uuid4


@dataclass
class Bridge:
    document_id: str
    token: str = field(default_factory=lambda: token_urlsafe(32))
    last_seen: float = field(default_factory=monotonic)
    allow_save: bool = False
    has_path: bool = False
    dirty: bool = False
    save: dict | None = None
    save_deadline: float = 0.0

    def active(self):
        return monotonic() - self.last_seen < 12

    def expire_queued_save(self):
        if self.save and self.save["state"] == "queued" and monotonic() >= self.save_deadline:
            self.save.update(state="error", message="The native workbench did not accept the save in time.")


class Bridges:
    def __init__(self):
        self.sessions = {}

    def stop(self, session):
        self.sessions.pop(session, None)

    def control(self, session, doc, args):
        command = args.get("action")
        bridge = self.sessions.get(session)
        if bridge and bridge.document_id != doc.scene.document_id:
            self.stop(session)
            bridge = None
        if command == "stop":
            self.stop(session)
            return {"active": False}
        if command == "start" and bridge is None:
            bridge = self.sessions[session] = Bridge(doc.scene.document_id)
        if bridge is None:
            return {"active": False}
        bridge.expire_queued_save()
        if command in ("start", "poll"):
            bridge.last_seen = monotonic()
            bridge.allow_save = args.get("allow_save") is True
            bridge.has_path = args.get("has_path") is True
            bridge.dirty = args.get("dirty") is True
            if bridge.save and bridge.save["state"] == "queued":
                if not (bridge.allow_save and bridge.has_path):
                    bridge.save.update(state="error", message="Saving is disabled for this document.")
                elif args.get("can_save") is True:
                    bridge.save["state"] = "running"
                    return {"active": True, "token": bridge.token, "request": bridge.save["id"]}
        elif command == "saved":
            if not bridge.save or args.get("request") != bridge.save["id"]:
                raise ValueError("The bridge save request has expired.")
            bridge.dirty = args.get("dirty") is True
            bridge.save.update(state="done" if args.get("ok") is True else "error",
                               message="Document saved." if args.get("ok") is True else "The native save did not complete.")
        else:
            raise ValueError("Choose a valid bridge action.")
        return {"active": True, "token": bridge.token}

    def call(self, sessions, token, args):
        match = next(((session, bridge) for session, bridge in self.sessions.items()
                      if bridge.active() and compare_digest(bridge.token.encode(), token.encode())), None)
        if match is None:
            raise KeyError("The native workbench bridge is inactive.")
        session, bridge = match
        doc = sessions.get(session)
        if doc is None or bridge.document_id != doc.scene.document_id:
            raise KeyError("The bound workbench document has changed.")
        bridge.expire_queued_save()
        op = args.get("tool")
        if op == "document_info":
            return {"document_id": bridge.document_id, "name": doc.name, "dirty": bridge.dirty,
                    "allow_save": bridge.allow_save and bridge.has_path}
        if op == "query_model":
            from scripts.workbench_model_info import snapshot
            report = snapshot(doc.scene)
            return {key: report[key] for key in ("geometry", "materials", "layers", "bim")}
        if op == "list_scenes":
            return [{"name": view.name} for view in doc.scene.saved_views]
        if op == "save_document":
            if not (bridge.allow_save and bridge.has_path):
                raise ValueError("Enable agent saving on an existing local IGZ in the native workbench.")
            if bridge.save and bridge.save["state"] in ("queued", "running"):
                raise ValueError("A save is already pending.")
            bridge.save = {"state": "queued", "id": uuid4().hex}
            bridge.save_deadline = monotonic() + 20
            return bridge.save
        if op == "save_status" and bridge.save and args.get("request") == bridge.save["id"]:
            return bridge.save
        raise ValueError("This tool is unavailable for the bound workbench document.")


def client_command():
    executable = Path(sys.executable)
    if getattr(sys, "frozen", False):
        return [str(executable), "--mcp"]
    return [str(executable), str(Path(__file__).with_name("formo_mcp.py").resolve())]
