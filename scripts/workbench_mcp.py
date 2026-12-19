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
    allow_modeling: bool = False
    owner: str = field(default_factory=lambda: uuid4().hex)
    pending_refresh: bool = False
    has_path: bool = False
    dirty: bool = False
    save: dict | None = None
    save_deadline: float = 0.0

    def active(self):
        return monotonic() - self.last_seen < 12

    def expire_queued_save(self):
        if self.save and self.save["state"] == "queued" and monotonic() >= self.save_deadline:
            self.save.update(state="error", message="The native workbench did not accept the save in time.")


@dataclass(frozen=True)
class RevisionWait:
    session: str
    owner: str
    observer: int
    scope: int
    revision: str
    deadline: float


def _observer(args):
    observer = args.get("observer")
    if type(observer) is not int or not 0 <= observer < 2**64:
        raise ValueError("Expected a revision observer ID.")
    return observer


class Bridges:
    def __init__(self):
        self.sessions = {}
        self.revision_waits = {}

    def close(self):
        for connection in self.revision_waits:
            connection.close()
        self.revision_waits.clear()

    def stop(self, session):
        self.sessions.pop(session, None)

    def control(self, session, doc, args):
        command = args.get("action")
        bridge = self.sessions.get(session)
        if bridge and (not bridge.active() or bridge.document_id != doc.scene.document_id):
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
            bridge.allow_modeling = (args.get("allow_modeling") is True
                                     and args.get("can_model") is True)
            bridge.has_path = args.get("has_path") is True
            if args.get("revision") == doc.revision:
                bridge.pending_refresh = False
            bridge.dirty = bridge.pending_refresh or args.get("dirty") is True
            if bridge.save and bridge.save["state"] == "queued":
                if not (bridge.allow_save and bridge.has_path):
                    bridge.save.update(state="error", message="Saving is disabled for this document.")
                elif args.get("can_save") is True and not bridge.pending_refresh:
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
        return {"active": True, "token": bridge.token,
                "refresh": doc.revision if bridge.pending_refresh else None}

    def _bound(self, sessions, token):
        match = next(((session, bridge) for session, bridge in self.sessions.items()
                      if bridge.active() and compare_digest(bridge.token.encode(), token.encode())), None)
        if match is None:
            raise KeyError("The native workbench bridge is inactive.")
        session, bridge = match
        doc = sessions.get(session)
        if doc is None or bridge.document_id != doc.scene.document_id:
            raise KeyError("The bound workbench document has changed.")
        return session, bridge, doc

    def wait_revision(self, sessions, token, args):
        session, bridge, doc = self._bound(sessions, token)
        seen = args.get("seen")
        if (not isinstance(seen, dict) or seen.get("document_id") != bridge.document_id
                or type(seen.get("scope")) is not int or seen["scope"] != doc.observer_scope
                or doc.scene.edit_group is not None):
            raise KeyError("The bound workbench document is unavailable.")
        revision = seen.get("revision")
        if not isinstance(revision, str) or not 1 <= len(revision) <= 256:
            raise ValueError("Expected an observed revision.")
        # Only the desktop heartbeat can extend the grant. Retain neither
        # credentials nor a document reference while waiting for a change.
        return RevisionWait(session, bridge.owner, _observer(args), doc.observer_scope,
                            revision, monotonic() + 1)

    def flush_revisions(self, sessions):
        for connection, wait in list(self.revision_waits.items()):
            hint = self._revision_hint(sessions, wait)
            if hint is not None:
                self._finish(connection, hint)

    def _finish(self, connection, hint):
        del self.revision_waits[connection]
        try:
            with connection:
                connection.send(hint)
        except OSError:
            pass  # A disconnected observer cannot affect the commit.

    def _revision_hint(self, sessions, wait):
        bridge = self.sessions.get(wait.session)
        doc = sessions.get(wait.session)
        if (not bridge or bridge.owner != wait.owner or not bridge.active() or doc is None
                or bridge.document_id != doc.scene.document_id or doc.scene.edit_group is not None
                or wait.scope != doc.observer_scope):
            return b"2"  # End without disclosing successor state.
        if doc.revision != wait.revision:
            return b"1"
        return b"0" if monotonic() >= wait.deadline else None

    def call(self, sessions, token, args):
        _, bridge, doc = self._bound(sessions, token)
        bridge.expire_queued_save()
        op = args.get("tool")
        if op == "cancel_revision":
            observer = _observer(args)
            for connection, wait in list(self.revision_waits.items()):
                if wait.owner == bridge.owner and wait.observer == observer:
                    self._finish(connection, b"2")
            return {}
        if op == "revision_head":
            if doc.scene.edit_group is not None:
                raise KeyError("The bound workbench document is unavailable.")
            return {"document_id": bridge.document_id, "revision": doc.revision, "scope": doc.observer_scope}
        if op == "document_info":
            return {"document_id": bridge.document_id, "name": doc.name, "dirty": bridge.dirty,
                    "allow_save": bridge.allow_save and bridge.has_path,
                    "allow_modeling": bridge.allow_modeling, "revision": doc.revision}
        if op == "model_schema":
            from core import _native
            return _native.require().model_schema()
        if op == "formo_model":
            from scripts import workbench_model_api
            saving = bridge.save and bridge.save["state"] in ("queued", "running")
            result = workbench_model_api.execute(
                doc, args.get("arguments"), allow_edit=bridge.allow_modeling and not saving,
                owner=bridge.owner)
            if result["events"]:
                bridge.dirty = bridge.pending_refresh = True
            return result
        if op == "query_model":
            from scripts.workbench_model_info import snapshot
            return snapshot(doc.scene, for_mcp=True)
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
