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
        assert second["changes"]["definitions"] == [
            {"prototype_id": uid, "geometry": False, "membership": True, "placement": False}]
        by_component = query(origin)
        by_component["steps"][0]["filter"] = {"definitions": [uid], "origins": ["menu"]}
        assert agent(by_component)["results"][0]["items"] == [second]
        assert not received["events"] and received["revision"] == menu["revision"]
        assert not request(control, {"action": "poll"}, **desktop)["refresh"]
        assert agent(recipe("undo", base=menu["revision"]))["error"]["code"] == "permission"
        def command(previous, op, **data):
            return request(route + "/command?base=" + previous["revision"], {"op": op, **data}, **desktop)

        added = command(menu, "layer_add", name="门窗")
        chosen = command(added, "layer_active", layer="门窗")
        assert chosen["active_layer"] == "门窗"
        reset = command(chosen, "undo")
        assert reset["active_layer"] == "Layer 0"
        again = command(reset, "redo")
        assert again["active_layer"] == "门窗"
        read = agent(query(menu["revision"]))
        page, = read["results"]
        events = page["items"]
        assert page["next"] == again["revision"] and not page["more"]
        assert [e["action"] for e in events] == ["apply", "apply", "undo", "redo"]
        assert [e["revision"] for e in events] == [state["revision"] for state in (added, chosen, reset, again)]
        assert events[0]["changes"]["layers_added"] == ["门窗"]
        assert events[1]["changes"]["active_layer"] == {"before": "Layer 0", "after": "门窗"}
        assert events[2]["changes"]["active_layer"] == {"before": "门窗", "after": "Layer 0"}
        assert events[3]["changes"] == events[1]["changes"]
        assert not any(e["changes"]["updated"] for e in events)
        assert agent(recipe("query", [{"op": "get", "target": {"id": uid}}]))["results"][0]["object"]["layer"] is None
        # This older route has no per-object delta. Old cursors must fail closed.
        old = command(again, "layer_color", layer="门窗", rgba=[120, 54, 0, 255])
        assert old["revision"] != again["revision"]
        for rev in (origin, menu["revision"], again["revision"]):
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
    assert a["source"] == b["source"] == c["source"] == {"entry": "workbench"}
    assert [x["origin"] for x in (a, b, c)] == ["model", "menu", "menu"]
    assert "replay_of" not in a and b["replay_of"] == c["replay_of"] == a["revision"]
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
        assert made["source"] == {"entry": "bridge"} and restored["source"] == {"entry": "workbench"}
        assert restored["replay_of"] == made["revision"]
        assert restored["action"] == "undo" and restored["changes"]["updated"] == [uid]
        assert page["next"] == rollback["revision"]
        resumed = mcp(recipe("redo", base=rollback["revision"]))
        assert resumed["events"][0]["changes"] == made["changes"]
        assert resumed["events"][0]["source"] == {"entry": "bridge"}
        assert resumed["events"][0]["replay_of"] == made["revision"]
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


@pytest.mark.parametrize("activate", [False, True])
def test_menu_layer_failure_restores_version_selection_history_and_cursor(document, monkeypatch, activate):
    doc = document
    start = apply(doc, WALL + [{"op": "define_layer", "name": "Plan"}])
    wall, = doc.scene.groups
    doc.scene.selection.add(wall)
    command = ({"op": "layer_active", "layer": "Plan"} if activate
               else {"op": "layer_add", "name": "Surface"})
    before = (doc.history.state, doc.scene.version, doc.revision, doc.scene.layers[:], doc.scene.active_layer)
    undo = doc.history.undo_stack[:]

    def reject():
        if activate:
            assert doc.scene.active_layer == "Plan"
        else:
            assert doc.scene.layer("Surface") is not None
        raise RuntimeError("late menu failure")

    with monkeypatch.context() as m:
        m.setattr(doc.history, "_rebind_dimensions", reject)
        with pytest.raises(ValueError, match="commit"):
            doc.command(command)

    assert before == (doc.history.state, doc.scene.version, doc.revision, doc.scene.layers, doc.scene.active_layer)
    assert doc.history.undo_stack == undo and not doc.history.redo_stack
    assert doc.scene.selection == {wall} and wall.layer is None
    assert poll(doc, start["revision"])["results"][0]["items"] == []
    doc.command(command)
    doc.api_generation += 1
    added, = poll(doc, start["revision"])["results"][0]["items"]
    assert added["revision"] == doc.revision and added["action"] == "apply"


def test_layer_menu_keeps_richer_host_settings_and_long_names(document):
    from core import layers

    doc = document
    target = layers.Layer("Sensitive", visible=False, locked=True)
    doc.scene.layers.append(target)
    assert apply(doc, [{"op": "activate_layer", "name": target.name}])["error"]["code"] == "layer"
    doc.command({"op": "layer_active", "layer": target.name})
    assert target.visible and not target.locked and doc.scene.active_layer == target.name
    doc.command({"op": "undo"})
    assert not target.visible and target.locked and doc.scene.active_layer is None
    name = "层" * 240
    doc.command({"op": "layer_add", "name": name})
    assert doc.scene.layer(name) is not None
    doc.command({"op": "undo"})
    assert doc.scene.layer(name) is None
    assert not doc.history.undo_stack


def test_filtered_menu_events_do_not_replay_model_edits_and_advance_across_exclusions(document):
    doc = document
    base = doc.revision
    birth = apply(doc, WALL)
    uid, = birth["events"][0]["changes"]["created"]
    assert birth["events"][0]["origin"] == "model"
    assert "geometry" in birth["events"][0]["changes"]["topics"]
    def menu(command):
        doc.command(command)
        doc.api_generation += 1  # advanced by the real command endpoint after dispatch

    menu({"op": "layer_add", "name": "确认"})
    layer = doc.revision
    menu({"op": "undo"})
    menu({"op": "redo"})
    current = doc.revision
    state = doc.history.state

    def selected(since, n=16, **fields):
        q = query(since, limit=n)
        q["steps"][0]["filter"] = fields
        result = execute(doc, q, allow_edit=False, owner="reader")
        assert result["ok"] and not result["events"] and result["revision"] == current
        return result["results"][0]

    first = selected(base, 1, origins=["menu"])
    assert first == {"kind": "changes", "items": [], "next": birth["revision"], "more": True}
    rest = selected(first["next"], origins=["menu"], topics=["layers"])
    assert rest["next"] == current and not rest["more"]
    assert [e["action"] for e in rest["items"]] == ["apply", "undo", "redo"]
    assert rest["items"][0]["revision"] == layer
    assert all(e["origin"] == "menu" and e["changes"]["topics"] == ["layers"] for e in rest["items"])
    assert selected(base, origins=["menu"], ids=[uid])["items"] == []
    assert selected(base, topics=["geometry"], ids=[uid])["items"] == birth["events"]
    assert selected(base, actions=["undo"])["items"] == rest["items"][1:2]
    assert state == doc.history.state


@pytest.mark.parametrize("bound", [True, False])
def test_filtered_events_agree_through_direct_mcp_and_query_only_wasm(request, bound):
    import os
    from tests.test_formo_native_save import connect
    from tests.test_formo_rust_sdk import bound_flags

    plugin = os.environ.get("FORMO_INSPECTOR_WASM")
    if not plugin:
        pytest.skip("Build formo_inspector and set FORMO_INSPECTOR_WASM")
    flags, env = bound_flags(request, bound)
    with connect(*flags, "--plugin", plugin, env=env) as call:
        start = call(body=recipe("query"))["revision"]
        box = call(body=recipe("apply", [{"op": "box", "size": [200, 300, 400]}], start))
        uid, = box["events"][0]["changes"]["created"]
        moves = [{"op": "translate", "target": {"id": uid}, "delta": [1000, 0, 0]},
                 {"op": "define_material", "name": "红", "rgb": [121, 0, 0]},
                 {"op": "paint", "target": {"id": uid}, "material": "红"}]
        assert not call(body=recipe("preview", moves, box["revision"]))["events"]
        failed = call(body=recipe("apply", moves + [{"op": "get", "target": {"id": "absent"}}], box["revision"]))
        assert not failed["ok"] and failed["revision"] == box["revision"]
        edit = call(body=recipe("apply", moves, box["revision"]))
        assert edit["events"][0]["changes"]["topics"] == ["objects", "placements", "materials"]
        undo = call(body=recipe("undo", base=edit["revision"]))
        redo = call(body=recipe("redo", base=undo["revision"]))
        for since, limit, chosen, items, cursor in [
            (start, 1, {"topics": ["materials"]}, [], box["revision"]),
            (start, 2, {"topics": ["materials"]}, edit["events"], edit["revision"]),
            (start, 16, {"actions": ["undo", "redo"], "ids": [uid], "origins": ["model"]},
             undo["events"] + redo["events"], redo["revision"]),
            (edit["revision"], 1, {"ids": ["missing"]}, [], undo["revision"]),
            (undo["revision"], 1, {"topics": ["geometry", "layers"]}, [], redo["revision"]),
        ]:
            args = {"since": since, "limit": limit, "filter": chosen}
            direct = call(body=recipe("query", [{"op": "changes_since", **args}]))
            result = call("formo.inspect.changes", {"action": "query", "arguments": args})
            assert direct == result and not result["events"]
            assert result["results"] == [{"kind": "changes", "items": items,
                                         "next": cursor, "more": cursor != redo["revision"]}]
        for filt, code in [({"ids": ["a", "a"]}, "invalid_filter"), ({"topics": ["unknown"]}, "invalid_request"),
                           ({"ids": ["uid"]*257}, "limit"), ({"owner": "writer"}, "invalid_request")]:
            bad = call(body=recipe("query", [{"op": "changes_since", "since": start, "filter": filt}]))
            assert not bad["ok"] and bad["error"]["code"] == code
            # Bound MCP rejects malformed input before accessing the document.
            expected = "" if bound and code == "invalid_request" else redo["revision"]
            assert bad["revision"] == expected
            assert call(body=recipe("query"))["revision"] == redo["revision"]
        forgery = call(body=dict(recipe("apply", moves, redo["revision"]), origin="menu"))
        assert not forgery["ok"] and forgery["error"]["code"] == "invalid_request"
