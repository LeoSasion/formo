# SPDX-License-Identifier: GPL-3.0-or-later
"""Cursor semantics and event isolation across the real workbench document."""
import pytest

from formats import igz
from scripts.formo_workbench import Document
from scripts.workbench_model_api import execute
from tests.test_formo_model_api import WALL, apply, document, recipe  # noqa: F401
from tests.test_formo_workbench import request_workbench  # noqa: F401


def query(since, limit=16, base=None):
    return recipe("query", [{"op": "changes_since", "since": since, "limit": limit}], base)


def poll(doc, since, **kwargs):
    return execute(doc, query(since, **kwargs), allow_edit=False, owner="reader")


def test_event_cursor_retains_only_confirmed_history_and_is_private_to_this_open(document, monkeypatch, tmp_path):
    doc = document
    start = doc.revision
    created = apply(doc, WALL, owner="writer")
    uid, = created["events"][0]["changes"]["created"]
    changes = [{"op": "define_layer", "name": "外墙"},
               {"op": "activate_layer", "name": "外墙"},
               {"op": "assign_layer", "target": {"id": uid}, "layer": "外墙"}]
    assert apply(doc, changes, action="preview")["ok"]
    assert apply(doc, changes, action="validate")["ok"]
    assert not apply(doc, changes, access=False)["ok"]
    assert not apply(doc, [*changes, {"op": "get", "target": {"id": "absent"}}])["ok"]

    def reject():
        assert doc.scene.layer("外墙") is not None
        raise RuntimeError("late callback failure")

    with monkeypatch.context() as m:
        m.setattr(doc.history, "_rebind_dimensions", reject)
        assert apply(doc, changes, owner="writer")["error"]["code"] == "commit"
    assert doc.scene.layer("外墙") is None and doc.revision == created["revision"]
    read = poll(doc, start)
    assert read["ok"] and not read["events"] and read["results"][0]["items"] == created["events"]
    read["results"][0]["items"][0]["changes"]["created"].clear()
    assert poll(doc, start) != read
    assert not apply(doc, [], action="undo", owner="reader")["ok"]
    assigned = apply(doc, changes, owner="writer")
    undo = apply(doc, [], action="undo", owner="writer")
    redo = apply(doc, [], action="redo", owner="writer")
    stack = doc.history.state
    assert poll(doc, start, base=start)["error"]["code"] == "conflict"
    head = poll(doc, start, base=doc.revision, limit=2)
    assert head["revision"] == redo["revision"] and not head["events"]
    first, = head["results"]
    assert first == {"kind": "changes", "items": created["events"] + assigned["events"],
                     "more": True, "next": assigned["revision"]}
    assert poll(doc, first["next"])["results"] == [
        {"kind": "changes", "items": undo["events"] + redo["events"], "more": False, "next": doc.revision}]
    assert poll(doc, doc.revision)["results"][0]["items"] == []
    assert doc.history.state == stack and doc.revision == redo["revision"]
    model = tmp_path / "shared.fm"
    igz.save_scene(doc.scene, model)
    reopened = Document(model)
    try:
        assert reopened.scene.groups[0].uid == uid
        assert poll(reopened, doc.revision)["error"]["code"] == "resync_required"
        assert poll(doc, reopened.revision)["error"]["code"] == "resync_required"
    finally:
        reopened.close()


def test_mcp_reader_resumes_after_a_real_menu_edit_or_a_revision_gap(request_workbench):
    request = request_workbench
    desktop = {"X-Formo-Client": "desktop"}
    state = request("/api/session?sync=1", {"kind": "new"}, **desktop)
    route = "/api/session/" + state["session"]
    endpoint, control = route + "/model", route + "/workbench-bridge"
    bridge = request(control, {"action": "start"}, **desktop)

    def agent(body):
        return request("/api/workbench-mcp", {"tool": "formo_model", "arguments": body},
                       Authorization="Bearer " + bridge["token"])

    origin = state["revision"]
    try:
        made = request(endpoint, recipe("apply", WALL, origin), **desktop)
        uid, = made["events"][0]["changes"]["created"]
        menu = request(route + "/command?base=" + made["revision"],
                       {"op": "component_make", "ids": [uid], "name": "Wall"}, **desktop)
        received = agent(query(origin))
        assert received == request(endpoint, query(origin), **desktop)
        first, second = received["results"][0]["items"]
        assert first == made["events"][0] and second["action"] == "apply"
        assert second["revision"] == menu["revision"] and second["changes"]["updated"] == [uid]
        assert not received["events"] and received["revision"] == menu["revision"]
        assert not request(control, {"action": "poll"}, **desktop)["refresh"]
        assert agent(recipe("undo", base=menu["revision"]))["error"]["code"] == "permission"
        # This older route has no per-object delta. Both old cursors must fail closed.
        old = request(route + "/command?base=" + menu["revision"],
                      {"op": "layer_add", "name": "门窗"}, **desktop)
        assert old["revision"] != menu["revision"]
        for rev in (origin, menu["revision"]):
            missing = agent(query(rev))
            assert missing["error"]["code"] == "resync_required"
            assert not missing["events"] and not missing["results"]
        current = request(route + "?sync=1", **desktop)["revision"]
        assert agent(query(current))["results"][0]["items"] == []
        changed = request(endpoint, recipe("apply", [
            {"op": "assign_layer", "target": {"id": uid}, "layer": "门窗"}], current), **desktop)
        assert changed["ok"]
        assert agent(query(current))["results"][0]["items"] == changed["events"]
        assert agent(query(origin))["error"]["code"] == "resync_required"
    finally:
        request(control, {"action": "stop"}, **desktop)


def test_menu_replay_of_a_model_batch_is_visible_once_and_keeps_owner_rules(request_workbench):
    request = request_workbench
    desktop = {"X-Formo-Client": "desktop"}
    state = request("/api/session?sync=1", {"kind": "new"}, **desktop)
    route = "/api/session/" + state["session"]
    model = route + "/model"
    first = request(model, recipe("apply", WALL, state["revision"]), **desktop)
    uid, = first["events"][0]["changes"]["created"]
    undo = request(route + "/command?base=" + first["revision"], {"op": "undo"}, **desktop)
    redo = request(route + "/command?base=" + undo["revision"], {"op": "redo"}, **desktop)
    result = request(model, query(state["revision"]), **desktop)
    assert result["ok"] and not result["events"], result.get("error")
    a, b, c = result["results"][0]["items"]
    assert a == first["events"][0]
    assert b["action"] == "undo" and b["changes"]["removed"] == [uid]
    assert c["action"] == "redo" and c["changes"] == a["changes"]
    assert b["revision"] == undo["revision"] and c["revision"] == redo["revision"] == result["revision"]
    assert [x["id"] for x in redo["objects"]] == [uid]
    # A real workbench undo may replay a batch submitted by an agent.
    # A different agent must still respect ownership of the history entry.
    grant = request(route + "/workbench-bridge",
                    {"action": "start", "can_model": True, "allow_modeling": True}, **desktop)
    try:
        def mcp(body):
            return request("/api/workbench-mcp", {"tool": "formo_model", "arguments": body},
                           Authorization="Bearer " + grant["token"])

        assert mcp(recipe("undo", base=redo["revision"]))["error"]["code"] == "history"
        renamed = mcp(recipe("apply", [
            {"op": "rename", "target": {"id": uid}, "name": "Panel"}], redo["revision"]))
        assert renamed["ok"]
        rollback = request(route + "/command?base=" + renamed["revision"], {"op": "undo"}, **desktop)
        page = mcp(query(redo["revision"]))["results"][0]
        made, restored = page["items"]
        assert made == renamed["events"][0]
        assert restored["action"] == "undo" and restored["changes"]["updated"] == [uid]
        assert page["next"] == rollback["revision"]
        resumed = mcp(recipe("redo", base=rollback["revision"]))
        assert resumed["events"][0]["changes"] == made["changes"]
    finally:
        request(route + "/workbench-bridge", {"action": "stop"}, **desktop)


def test_menu_history_does_not_publish_on_a_late_callback_failure(document, monkeypatch):
    doc = document
    made = apply(doc, WALL)
    original = (list(doc.scene.groups), doc.scene.version, doc.history.state, doc.revision)
    before = (doc.history.undo_stack[:], doc.history.redo_stack[:])

    def reject():
        assert not doc.scene.groups
        raise RuntimeError("undo callback rejected")

    with monkeypatch.context() as m:
        m.setattr(doc.history, "_rebind_dimensions", reject)
        with pytest.raises(ValueError, match="replay"):
            doc.command({"op": "undo"})
    assert (doc.scene.groups, doc.scene.version, doc.history.state, doc.revision) == original
    assert (doc.history.undo_stack, doc.history.redo_stack) == before
    assert poll(doc, made["revision"])["results"][0]["items"] == []


def test_redo_error_returns_an_intact_cursor_and_the_same_pending_batch(document, monkeypatch):
    doc = document
    created = apply(doc, WALL)
    item, = doc.scene.groups
    assert apply(doc, [], action="undo")["ok"]
    waiting, = doc.history.redo_stack
    checkpoint = doc.revision, doc.history.state, doc.scene.version

    def reject():
        assert doc.scene.groups == [item]
        raise RuntimeError("reject redo")

    with monkeypatch.context() as m:
        m.setattr(doc.history, "_rebind_dimensions", reject)
        error = apply(doc, [], action="redo")
        assert error["error"]["code"] == "document" and not error["events"] and not error["results"]
        with pytest.raises(ValueError, match="replay"):
            doc.command({"op": "redo"})
    assert not doc.scene.groups and not doc.history.undo_stack and doc.history.redo_stack == [waiting]
    assert checkpoint == (doc.revision, doc.history.state, doc.scene.version)
    assert poll(doc, checkpoint[0])["results"][0]["items"] == []
    restored = apply(doc, [], action="redo")
    assert restored["events"][0]["changes"] == created["events"][0]["changes"]
    assert doc.scene.groups == [item]


def test_undo_of_batch_with_selection_preserves_unrelated_objects(document):
    doc = document
    assert apply(doc, WALL)["ok"]
    wall, = doc.scene.groups
    assert apply(doc, [{"op": "box", "size": [300, 300, 300], "origin": [n * 500, 0, 0]}
                       for n in range(64)])["ok"]
    doc.scene.selection.update((wall, doc.scene.groups[2], doc.scene.groups[-1]))
    assert apply(doc, [], action="undo")["ok"]
    assert doc.scene.groups == [wall] and doc.scene.selection == {wall}
    assert apply(doc, [], action="redo")["ok"]
    assert len(doc.scene.groups) == 65 and doc.scene.selection == {wall}
