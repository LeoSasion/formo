# SPDX-License-Identifier: GPL-3.0-or-later
"""A bound endpoint follows the same occurrence through model transactions."""
import pytest

from tests.test_formo_model_api import apply, document  # noqa: F401
from tests.test_formo_model_component_height import family, resize
from tests.test_formo_model_component_topology import PRIVATE, change as component_edit, definition
from tests.test_formo_model_edit_topology import edit, graph, matches, resolve, results, split
from tests.test_formo_model_linework import SQUARE
from tests.test_formo_model_height import BOX, change
from tests.test_formo_model_menu import menu
from tests.test_formo_workbench import request_workbench  # noqa: F401


def _dimension(doc, group, x=0):
    # The workbench takes world metres. The recipe helpers take millimetres.
    menu(doc, op="dimension_add", a=[x, 0, 0], b=[x, 0, 2], at=[x, -0.5, 1])
    dim, = doc.scene.dimensions
    _assert_endpoints(dim, group, x)
    return dim


def _assert_endpoints(dim, group, x=0, height=2):
    assert dim.a.toTuple() == (x, 0, 0)
    assert dim.b.toTuple() == (x, 0, height)
    assert dim.value() == pytest.approx(height)
    for anchor in (dim.anchor_a, dim.anchor_b):
        assert anchor is not None and anchor.chain == (group,)
        assert anchor.mesh is group.mesh and group.mesh.registers(anchor.vertex)


def _run(doc, steps, measured, dim, x=0, height=2):
    before = dim.anchor_a, dim.anchor_b
    rev, depth = doc.revision, len(doc.history.undo_stack)
    for action in ("validate", "preview"):
        dry = apply(doc, steps, action=action, access=False)
        assert dry["ok"] and not dry["events"], dry.get("error")
        assert doc.revision == rev and (dim.anchor_a, dim.anchor_b) == before
        _assert_endpoints(dim, measured, x)
    done = apply(doc, steps)
    assert done["ok"] and done["results"] == dry["results"], done.get("error")
    assert len(done["events"]) == 1 and len(doc.history.undo_stack) == depth + 1
    _assert_endpoints(dim, measured, x, height)
    after = dim.anchor_a, dim.anchor_b
    for action, anchors, current in [("undo", before, 2), ("redo", after, height)]:
        reply = apply(doc, [], action=action)
        assert reply["ok"] and len(reply["events"]) == 1
        _assert_endpoints(dim, measured, x, current)
        assert (dim.anchor_a, dim.anchor_b) == anchors
    return done["results"]


@pytest.mark.parametrize("staged", [False, True])
@pytest.mark.parametrize("twice", [False, True])
def test_split_tracks_the_real_vertex_even_after_staged_height(document, staged, twice):
    assert apply(document, [BOX])["ok"]
    group, = document.scene.groups
    dim = _dimension(document, group)
    target = {"id": group.uid}
    handle, _ = graph(document, target)
    old = group.mesh.vertices.index(dim.anchor_a.vertex)
    steps = [change(target, 2000)] if staged else []
    steps.append(edit(target, split(0), handle))
    if twice:
        after = results(document, steps, "preview")[-1]["handle"]
        steps.append(edit(target, split(0), after))
    steps.append(resolve(target, handle, ("vertex", old)))
    mapped, = matches(_run(document, steps, group, dim)[-1])
    assert mapped[0] == "unique" and mapped[1][0] != old
    assert dim.anchor_a.vertex is group.mesh.vertices[mapped[1][0]]


@pytest.mark.parametrize("kind", ["single", "coincident", "shared"])
def test_height_replacement_follows_the_measured_occurrence(document, kind):
    shared = kind == "shared"
    assert apply(document, family([BOX], decorate=False) if shared else [BOX])["ok"]
    first = document.scene.groups[0]
    measured = document.scene.groups[1] if shared else first
    x = 10 if shared else 0
    dim = _dimension(document, measured, x)
    if kind == "coincident":
        # Add this only after binding, so the initial pick is unambiguous.
        assert apply(document, [BOX])["ok"]
        assert first.mesh is not document.scene.groups[1].mesh
    target = {"id": first.uid}
    height = resize(target) if shared else change(target)
    rename = {"op": "rename", "target": target, "name": "Measured"}
    _run(document, [rename, height], measured, dim, x, 3.25)
    assert first.mesh is measured.mesh and first.name == "Measured"


@pytest.mark.parametrize("case", ["instance", "sibling", "definition", "copy", "fork_after_edit"])
def test_private_and_shared_replacements_respect_the_endpoint_path(document, case):
    assert apply(document, family([BOX], decorate=False))["ok"]
    first, second, third = document.scene.groups
    dim = _dimension(document, second, 10)
    original = dim.anchor_b
    target = {"id": (first if case == "sibling" else second).uid}
    handle, _ = graph(document, target)
    steps = [{"op": "make_unique", "target": target}]
    if case != "copy":
        shared = case in ("definition", "fork_after_edit")
        op = component_edit(target, split(0), handle, definition(3) if shared else PRIVATE)
        steps = [op, *steps] if case == "fork_after_edit" else [op]
    _run(document, steps, second, dim, 10)
    assert (dim.anchor_b is original) == (case == "sibling")
    assert (second.mesh is third.mesh) == (case in ("sibling", "definition"))


@pytest.mark.parametrize("filled", [False, True])
def test_measured_profile_conversions_preview_and_commit_once(document, filled):
    assert apply(document, [{"op": "linework", "as": "loop", "points": SQUARE}])["ok"]
    group, = document.scene.groups
    target = {"id": group.uid}
    op = {"op": "fill_profile", "target": target}
    if filled:
        assert apply(document, [op])["ok"]
        op = {"op": "extrude", "target": target, "height": 500}
    menu(document, op="dimension_add", a=[0, 0, 0], b=[1, 0, 0], at=[0, -0.5, 0])
    dim, = document.scene.dimensions
    assert dim.anchor_b and dim.anchor_b.chain == (group,)
    old = document.revision, group.mesh, dim.anchor_b, len(document.history.undo_stack)
    steps = [{"op": "rename", "target": target, "name": "Transient"}, op]
    for action in ("validate", "preview", "apply"):
        reply = apply(document, steps + [op], action=action, access=action == "apply")
        assert not reply["ok"] and reply["error"]["code"] == ("not_rectangle" if filled else "not_wire")
        assert not reply["results"] and not reply["events"] and group.name != "Transient"
        assert (document.revision, group.mesh, dim.anchor_b, len(document.history.undo_stack)) == old
        reply = apply(document, steps, action=action, access=action == "apply")
        assert reply["ok"], reply.get("error")
        if action != "apply":
            assert not reply["events"] and group.name != "Transient"
            assert (document.revision, group.mesh, dim.anchor_b, len(document.history.undo_stack)) == old
    assert len(reply["events"]) == 1 and len(document.history.undo_stack) == old[-1] + 1
    assert group.name == "Transient" and len(group.mesh.faces) == (6 if filled else 1)
    new = group.mesh, dim.anchor_b
    for action, expected in [(None, new), ("undo", old[1:3]), ("redo", new)]:
        if action:
            assert apply(document, [], action=action)["ok"]
        assert (group.mesh, dim.anchor_b) == expected
        for anchor, position in [(dim.anchor_a, (0, 0, 0)), (dim.anchor_b, (1, 0, 0))]:
            assert anchor.chain == (group,) and anchor.mesh is group.mesh
            assert anchor.alive() and anchor.vertex.position.toTuple() == position


@pytest.mark.parametrize("action", ["apply", "undo", "redo"])
def test_failure_after_rebinding_restores_holds_and_history(document, action, monkeypatch):
    assert apply(document, [BOX])["ok"]
    group, = document.scene.groups
    dim = _dimension(document, group)
    steps = [change({"id": group.uid})]
    if action != "apply":
        assert apply(document, steps)["ok"]
        steps = []
    if action == "redo":
        assert apply(document, [], action="undo")["ok"]
    history = document.history

    def state():
        return (document.revision, group.mesh, history.state, history.undo_stack[:],
                history.redo_stack[:], dim.anchor_a, dim.anchor_b, dim._holds["a"][:],
                dim._holds["b"][:], dim._a, dim._b)

    before, rebind = state(), history._rebind_dimensions
    seen = []

    def stop():
        rebind()
        seen.append(dim.value())
        raise ValueError("After publishing the vertex map")

    with monkeypatch.context() as m:
        m.setattr(history, "_rebind_dimensions", stop)
        fail = apply(document, steps, action=action)
    assert not fail["ok"] and not fail["events"] and not fail["results"]
    assert seen[0] == (2 if action == "undo" else 3.25)
    assert state() == before
    assert apply(document, steps, action=action)["ok"]
    _assert_endpoints(dim, group, height=seen[0])


def test_unrelated_resize_and_measured_placement_move_keep_vertex_identity(document):
    assert apply(document, [BOX])["ok"]
    measured, = document.scene.groups
    dim = _dimension(document, measured)
    tip = dim.anchor_b.vertex
    assert apply(document, [BOX])["ok"]
    other = document.scene.groups[1]
    original = other.mesh
    steps = [change({"id": other.uid}),
             {"op": "translate", "target": {"id": measured.uid}, "delta": [3000, 0, 0]}]
    rev, count = document.revision, len(document.history.undo_stack)
    dry = apply(document, steps, action="preview", access=False)
    assert dry["ok"] and not dry["events"] and document.revision == rev
    assert other.mesh is original
    _assert_endpoints(dim, measured)
    done = apply(document, steps)
    assert done["ok"] and len(done["events"]) == 1
    assert len(document.history.undo_stack) == count + 1
    resized = other.mesh
    assert resized is not original
    for action, x, mesh in [(None, 3, resized), ("undo", 0, original), ("redo", 3, resized)]:
        if action:
            result = apply(document, [], action=action)
            assert result["ok"] and len(result["events"]) == 1
        assert other.mesh is mesh
        _assert_endpoints(dim, measured, x)
        assert dim.anchor_b.vertex is tip


def test_late_failure_cannot_leave_a_hold_on_an_aborted_creation(document, monkeypatch):
    assert apply(document, [BOX])["ok"]
    group, = document.scene.groups
    dim = _dimension(document, group)
    # Simulate a lost vertex in an earlier tool. Refresh would find the
    # coincident vertex of the provisional box even outside the edited set.
    from core.mesh import Mesh
    group.mesh = Mesh()
    dim.refresh_anchors(document.scene)
    assert dim.anchor_a is None and dim.anchor_b is None
    holds = {k: v[:] for k, v in dim._holds.items()}
    refresh = document.history._rebind_dimensions
    seen = []

    def stop():
        refresh()
        seen.append(dim.anchor_b)
        raise ValueError("Late failure on an unrelated dimension")

    monkeypatch.setattr(document.history, "_rebind_dimensions", stop)
    failure = apply(document, [BOX])
    assert failure["error"]["code"] == "commit" and not failure["events"]
    assert seen[0] is not None and document.scene.groups == [group]
    assert dim.anchor_a is None and dim.anchor_b is None and dim._holds == holds
    monkeypatch.setattr(document.history, "_rebind_dimensions", refresh)
    assert apply(document, [BOX])["ok"]
    actual = document.scene.groups[-1]
    assert actual is not seen[0].chain[0]
    assert dim.anchor_b.chain == (actual,) and dim.anchor_b.mesh is actual.mesh
    assert dim.anchor_b.vertex in actual.mesh.vertices


def test_bound_wasm_command_updates_the_workbench_dimension_and_replays(request_workbench):
    import os
    from tests.test_formo_model_api import binaries, recipe
    from tests.test_formo_model_height import TOOL
    from tests.test_formo_native_save import connect

    _, guest = binaries()
    web = request_workbench
    desktop = {"X-Formo-Client": "desktop"}
    start = web("/api/session?sync=1", {"kind": "new"}, **desktop)
    path = "/api/session/" + start["session"]
    created = web(path + "/model", recipe("apply", [BOX], start["revision"]), **desktop)
    uid, = created["events"][0]["changes"]["created"]
    bound = web(path + "/command?base=" + created["revision"],
                {"op": "dimension_add", "a": [0, 0, 0], "b": [0, 0, 2], "at": [0, -0.5, 1]}, **desktop)
    grant = web(path + "/workbench-bridge", {"action": "start", "allow_modeling": True,
                                           "can_model": True}, **desktop)
    env = dict(os.environ, FORMO_WORKBENCH_MCP_URL=web.base + "/api/workbench-mcp",
               FORMO_WORKBENCH_MCP_TOKEN=grant["token"])

    def check(revision, height):
        state = web(path + "?sync=1", **desktop)
        assert state["revision"] == revision
        assert state["mesh"]["dimensions"][0]["anchors"] == [[0, 0, 0], [0, 0, height]]

    with connect("--workbench", "--plugin", guest, "--allow-modeling", env=env) as call:
        args = {"action": "apply", "base": bound["revision"], "arguments": {"ids": [uid], "height_mm": 3250}}
        dry = call(TOOL, dict(args, action="preview"))
        assert dry["ok"] and not dry["events"]
        check(bound["revision"], 2)
        changed = call(TOOL, args)
        assert changed["ok"] and len(changed["events"]) == 1
        check(changed["revision"], 3.25)
        assert call(TOOL, args)["error"]["code"] == "conflict"
        back = call(body=recipe("undo", base=changed["revision"]))
        check(back["revision"], 2)
        forward = call(body=recipe("redo", base=back["revision"]))
        check(forward["revision"], 3.25)


def test_successor_keeps_its_map_when_the_previous_owner_changes_again(document):
    assert apply(document, family([BOX], decorate=False))["ok"]
    owner, successor, third = document.scene.groups
    dim = _dimension(document, successor, 10)
    source_index = successor.mesh.vertices.index(dim.anchor_a.vertex)
    target = {"id": owner.uid}
    handle, _ = graph(document, target)
    shared = component_edit(target, split(0), handle, definition(3))
    after, = results(document, [shared], "preview")
    steps = [shared, {"op": "make_unique", "target": target},
             component_edit(target, split(0), after["handle"], definition(1))]
    _run(document, steps, successor, dim, 10)
    assert successor.mesh is third.mesh and successor.mesh is not owner.mesh
    assert len(owner.mesh.vertices) == 10 and len(successor.mesh.vertices) == 9
    assert successor.mesh.vertices.index(dim.anchor_a.vertex) == source_index + 1


def test_current_transfer_outlives_the_persisted_64_edit_limit(document):
    assert apply(document, [BOX])["ok"]
    group, = document.scene.groups
    dim = _dimension(document, group)
    target = {"id": group.uid}
    handle, _ = graph(document, target)
    source = group.mesh.vertices.index(dim.anchor_a.vertex)
    steps = [edit(target, split(0), handle)]
    for _ in range(64):
        latest = results(document, steps, "preview")[-1]["handle"]
        steps.append(edit(target, {"kind": "reverse_faces", "faces": [0]}, latest))
    steps.append(resolve(target, handle, ("vertex", source)))
    saved = _run(document, steps, group, dim)
    assert matches(saved[-1]) == [("stale", [])]
    assert group.mesh.vertices.index(dim.anchor_a.vertex) == source + 1


@pytest.mark.parametrize("action", ["apply", "undo"])
def test_pose_rollback_restores_cached_coordinates_before_getters(document, action, monkeypatch):
    assert apply(document, [BOX])["ok"]
    group, = document.scene.groups
    dim = _dimension(document, group)
    steps = [{"op": "translate", "target": {"id": group.uid}, "delta": [5000, 0, 0]}]
    if action == "undo":
        assert apply(document, steps)["ok"]
        steps = []
    _assert_endpoints(dim, group, 0 if action == "apply" else 5)
    frozen = dim._a, dim._b

    def read_then_fail():
        dim.value()
        raise ValueError("Reading a new pose before rollback")

    monkeypatch.setattr(document.history, "_rebind_dimensions", read_then_fail)
    assert not apply(document, steps, action=action)["ok"]
    assert (dim._a, dim._b) == frozen
