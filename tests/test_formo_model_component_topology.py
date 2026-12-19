# SPDX-License-Identifier: GPL-3.0-or-later
"""Explicit component edit scope, private forks and occurrence-bound provenance."""
import json
import subprocess

import pytest

from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_component_height import family, members
from tests.test_formo_model_edit_topology import (
    COMBINE, DIAGONAL, WALL, edit, graph, matches, resolve, results, split,
)
from tests.test_formo_model_linework import as_json
from tests.test_formo_model_mixed_definitions import check, make_file, native, refused
from tests.test_formo_model_object_state import edit as object_edit
from tests.test_formo_model_topology import meshes
from tests.test_formo_native_save import connect
from tests.test_formo_rust_align import ALIGN, FACE, align
from tests.test_formo_rust_sdk import bound_flags
from tests.test_formo_workbench import request_workbench  # noqa: F401

PRIVATE = {"kind": "instance"}


def definition(n):
    return {"kind": "definition", "expected": n}


def change(target, local, observed=None, scope=PRIVATE):
    return dict(edit(target, local, observed), scope=scope)


def setup(doc):
    ids = members(doc, [WALL])
    refs = [{"id": uid} for uid in ids]
    initial, = results(doc, [meshes(*refs)], "query")
    assert len(initial["definitions"]) == 1
    return refs, initial, [i["handle"] for i in initial["instances"]]


@pytest.mark.parametrize("selected", [0, 1, 2])
@pytest.mark.parametrize("whole", [True, False])
def test_each_placement_can_choose_definition_or_private_copy(document, tmp_path, selected, whole):
    doc = document
    refs, initial, handles = setup(doc)
    groups = list(doc.scene.groups)
    root = groups[0].mesh
    fields = [(g.uid, g.material, g.xform, g.layer, g.name) for g in groups]
    doc.scene.select([groups[selected]])
    source, edited = tmp_path / "family.fm", tmp_path / "edited.fm"
    igz.save_scene(doc.scene, source)
    target, handle = refs[selected], handles[selected]
    op = change(target, DIAGONAL, handle, definition(3) if whole else PRIVATE)
    checks = [meshes(*refs), *(resolve(t, h, ("face", 0)) for t, h in zip(refs, handles))]
    steps = [op, *checks]
    before = doc.history.state, doc.revision
    dry = results(doc, steps, "preview")
    assert results(doc, steps, "validate") == []
    assert apply(doc, steps, access=False)["error"]["code"] == "permission"
    assert (doc.history.state, doc.revision) == before and all(g.mesh is root for g in groups)
    result = apply(doc, steps)
    assert result["ok"], result.get("error")
    assert len(result["events"]) == 1 and len(doc.history.undo_stack) == 2
    actual = as_json(result["results"])
    assert actual == dry
    changed, state, *remaps = actual
    assert len(state["definitions"]) == (1 if whole else 2)
    assert changed["handle"] == state["instances"][selected]["handle"]
    assert ("fork" in changed["change"]) == (not whole and selected != 0)
    expected_updates = set(g.uid for g in groups) if whole or selected == 0 else {groups[selected].uid}
    assert set(result["events"][0]["changes"]["updated"]) == expected_updates
    assert doc.scene.selection == {groups[selected]}
    assert all(g.is_component() for g in groups)
    for i, (g, (uid, paint, pose, layer, name)) in enumerate(zip(groups, fields, strict=True)):
        assert g.uid == uid and g.layer == layer and g.name == name and g.material is paint and g.xform is pose
        if whole or selected == i:
            assert g.mesh is groups[selected].mesh and g.mesh is not root
            assert matches(remaps[i]) == [("ambiguous", [0, 1])]
            assert json.loads(g.ext["formo.topology.v1"]) == [changed["change"]]
        else:
            assert g.mesh is root and not g.ext
            # When the first owner is detached its peers change definition
            # key. Never assume a new key is the same solely by coordinates.
            assert matches(remaps[i]) == ([("stale", [])] if selected == 0 else [("unique", [0])])
    if whole:
        assert len({id(g.ext) for g in groups}) == 3
        assert len({id(g.ext["formo.topology.v1"]) for g in groups}) == 1
        assert isinstance(groups[0].ext["formo.topology.v1"], str)
    assert results(doc, checks, "query") == actual[1:]
    assert apply(doc, [op])["error"]["code"] == "conflict"
    assert native(source, edited, steps)["results"] == actual
    check(doc, edited, "edited")
    reopened = Document(edited)
    try:
        assert results(reopened, checks, "query") == actual[1:]
        combined = change(target, COMBINE, changed["handle"], definition(3) if whole else PRIVATE)
        again = results(reopened, [combined, *checks])
        assert matches(again[2+selected]) == [("unique", [0])]
        second = tmp_path / "merged.fm"
        assert native(edited, second, [combined, *checks])["results"] == again
        check(reopened, second, "merged")
    finally:
        reopened.close()
    new = groups[selected].mesh
    assert doc.history.undo() and all(g.mesh is root and not g.ext for g in groups)
    assert results(doc, checks[:1], "query") == [initial]
    assert doc.history.redo() and groups[selected].mesh is new
    assert results(doc, checks, "query") == actual[1:]


@pytest.mark.parametrize("first", [True, False])
@pytest.mark.parametrize("single", [False, True])
def test_private_edit_preserves_nested_and_retained_definitions(document, tmp_path, first, single):
    source = tmp_path / "nested.fm"
    tower, a, b, child, (top, other, _) = make_file(document, source, "box", first, single=single)
    chosen = top if single or first else other
    nested = {"root_id": tower.uid, "path": [child.uid]}
    before, = results(document, [meshes(chosen, nested)], "query")
    assert len(before["definitions"]) == 1
    observed = before["instances"][0]["handle"]
    old_child = before["instances"][1]["handle"]
    original = child.mesh
    denied = change(chosen, split(0), observed, definition(1 if single else 2))
    for failed in (apply(document, [denied]), refused(source, [denied])):
        assert failed["error"]["code"] == "definition_conflict"
    assert apply(document, [change(nested, split(0), old_child)])["error"]["code"] == "read_only"
    steps = [change(chosen, split(0), observed), meshes(chosen, nested),
             resolve(nested, old_child, ("edge", 0)), resolve(chosen, observed, ("edge", 0))]
    got = results(document, steps)
    assert len(got[1]["definitions"]) == 2
    assert got[1]["definitions"][1] == before["definitions"][0]
    assert matches(got[2]) == [("unique", [0])] and matches(got[3]) == [("ambiguous", [0, 12])]
    assert child.mesh is original and child.locked
    assert (b if chosen == top else a).mesh is original
    dest = tmp_path / "separated.fm"
    assert native(source, dest, steps)["results"] == got
    check(document, dest, "separated")
    assert document.history.undo() and a.mesh is b.mesh is child.mesh is original
    assert document.history.redo() and results(document, steps[1:], "query") == got[1:]


def test_rejections_roll_back_rekeyed_owners_and_never_change_selection(document, tmp_path):
    refs, initial, (a, b, c) = setup(document)
    source = tmp_path / "guards.fm"
    igz.save_scene(document.scene, source)
    one, two, three = refs
    groups = list(document.scene.groups)
    document.scene.select(groups)
    original = groups[0].mesh
    state = document.history.state, document.revision
    prefix = [{"op": "rename", "target": two, "name": "pending"}]
    for ops, code in [
        ([edit(two, DIAGONAL, b)], "shared_geometry"),
        ([change(two, DIAGONAL)], "conflict"),
        ([change(two, DIAGONAL, a)], "conflict"),
        ([change(two, DIAGONAL, dict(b, owner="other"))], "conflict"),
        ([change(three, DIAGONAL, c, definition(2))], "count_mismatch"),
        ([change(three, DIAGONAL, c, definition(0))], "limit"),
        ([object_edit([one], "locked"), change(two, DIAGONAL, b, definition(3))], "locked"),
        ([change(one, DIAGONAL, a), change(three, DIAGONAL, c)], "conflict"),
        ([change(two, DIAGONAL, b), change(one, DIAGONAL, a, definition(3))], "count_mismatch"),
        ([change(two, DIAGONAL, b), change(one, split(9), a)], "edge"),
    ]:
        steps = prefix + ops
        for failed in (apply(document, steps), refused(source, steps)):
            assert not failed["ok"] and not failed["events"] and not failed["results"]
            assert failed["error"]["code"] == code, failed
        assert (document.history.state, document.revision) == state
        assert all(g.mesh is original and not g.ext for g in groups)
        assert document.scene.selection == set(groups)
        assert results(document, [meshes(*refs)], "query") == [initial]


@pytest.mark.parametrize("private_first", [True, False])
def test_changes_before_and_after_splits_in_one_transaction(document, tmp_path, private_first):
    refs = [{"ref": name} for name in ("wall", "peer", "end")]
    _, peer, last = refs
    steps = family([WALL], decorate=False)
    if private_first:
        steps += [change(peer, DIAGONAL), change(last, split(1), None, definition(2))]
    else:
        steps += [change(peer, DIAGONAL, None, definition(3)), change(peer, COMBINE)]
    steps += [{"op": "instance", "target": peer, "origin": [0, 0, 3000], "as": "copy"},
              meshes(*refs, {"ref": "copy"})]
    got = results(document, steps)
    a, b, c, d = document.scene.groups
    assert a.mesh is c.mesh and b.mesh is d.mesh and a.mesh is not b.mesh
    assert b.ext == d.ext and b.ext is not d.ext and a.ext == c.ext and a.ext is not c.ext
    assert len(got[-1]["definitions"]) == 2
    assert [x["definition"] for x in got[-1]["instances"]] == [0, 1, 0, 1]
    assert len(json.loads(b.ext["formo.topology.v1"])) == (1 if private_first else 2)
    path = tmp_path / "batch.fm"
    igz.save_scene(document.scene, path)
    cli, _ = binaries()
    query = [meshes(*({"id": g.uid} for g in document.scene.groups))]
    assert execute_cli([cli, "run", "--open", path], recipe("query", query))["results"] == got[-1:]
    assert document.history.undo() and not document.scene.groups
    assert document.history.redo() and results(document, query, "query") == got[-1:]


@pytest.mark.parametrize("bound", [False, True])
@pytest.mark.parametrize("whole", [False, True])
def test_plugin_repairs_only_the_selected_scope_and_replays_history(request, bound, whole):
    flags, env = bound_flags(request, bound)
    with connect(*flags, env=env) as call:
        base = call(body=recipe("query"))["revision"]
        init = family([dict(FACE, **{"as": "part"})])
        created = call(body=recipe("apply", init, base))
        assert created["ok"], created
        base = created["revision"]
        ids = created["events"][0]["changes"]["created"]
        refs = [{"id": uid} for uid in ids]
        query = recipe("query", [meshes(*refs)])
        before = call(body=query)["results"]
        handle = before[0]["instances"][1]["handle"]
        args = align([handle], "apply", base)
        assert call(ALIGN, args)["error"]["code"] == "shared_geometry"
        seed = args["arguments"]["seeds"][0]
        seed["scope"] = definition(2)
        assert call(ALIGN, args)["error"]["code"] == "count_mismatch"
        seed["scope"] = definition(3) if whole else PRIVATE
        preview = call(ALIGN, dict(args, action="preview"))
        assert preview["ok"] and preview["plugin"]["data"]["patches"][0]["reverse"] == [1]
        assert call(body=query)["results"] == before
        result = call(ALIGN, args)
        assert result["ok"] and result["results"] == preview["results"]
        assert result["events"][0]["changes"]["updated"] == (ids if whole else ids[1:2])
        after = call(body=query)["results"]
        assert len(after[0]["definitions"]) == (1 if whole else 2)
        assert call(ALIGN, args)["error"]["code"] == "conflict"
        assert call(ALIGN, dict(args, base=result["revision"]))["error"]["code"] == "conflict"
        undo = call(body=recipe("undo", base=result["revision"]))
        assert undo["ok"] and call(body=query)["results"] == before
        assert call(body=recipe("redo", base=undo["revision"]))["ok"]
        assert call(body=query)["results"] == after


def test_shared_provenance_encoding_reorder_older_inline_copies_and_corruption(document, tmp_path):
    cli, _ = binaries()
    refs, _, handles = setup(document)
    op = change(refs[2], DIAGONAL, handles[2], definition(3))
    results(document, [op])
    ids = [r["id"] for r in refs]
    tracks = [resolve(t, h, ("face", 0)) for t, h in zip(refs, handles)]
    query = [meshes(*refs), *tracks]
    before = results(document, query, "query")
    original = tmp_path / "shared.fm"
    igz.save_scene(document.scene, original)
    shared = json.loads(original.read_bytes())
    groups = shared["scene"]["groups"]
    ref = {"formo.mesh.v1": 1, "formo.topology.ref.v1": 0}
    assert groups[1]["ext"] == groups[2]["ext"] == ref
    assert "formo.topology.v1" in groups[0]["ext"]
    assert original.read_bytes().count(b'"formo.topology.v1"') == 1
    assert execute_cli([cli, "run", "--open", original], recipe("query", query))["results"] == before
    old = tmp_path / "inline.fm"
    for row in groups[1:]:
        row["ext"] = groups[0]["ext"]
    old.write_text(json.dumps(shared, ensure_ascii=False), "utf8")
    new = tmp_path / "compact.fm"
    revised = native(old, new, [{"op": "rename", "target": refs[1], "name": "renamed"}, *tracks])
    assert revised["results"][1:] == before[1:]
    assert new.read_bytes().count(b'"formo.topology.v1"') == 1
    for path in (original, old):
        doc = Document(path)
        try:
            assert results(doc, query, "query") == before
            a, b, c = doc.scene.groups
            assert a.ext is not c.ext
            assert a.ext["formo.topology.v1"] is b.ext["formo.topology.v1"] is c.ext["formo.topology.v1"]
            assert [g.uid for g in doc.scene.groups] == ids
            doc.scene.groups[:] = [b, c, a]
            moved = tmp_path / ("reordered-" + path.name)
            igz.save_scene(doc.scene, moved)
            entries = json.loads(moved.read_bytes())["scene"]["groups"]
            assert entries[0]["uid"] == b.uid and entries[1]["ext"] == ref
            assert "formo.topology.v1" in entries[0]["ext"]
            snap = execute_cli([cli, "run", "--open", moved], recipe("query", query[:1]))
            assert snap["results"] == results(doc, query[:1], "query")
        finally:
            doc.close()
    def reject_input(path):
        result = subprocess.run([cli, "stdio", "--open", path], input=b"", capture_output=True, timeout=20)
        assert result.returncode != 0 and b"Unsupported" in result.stderr

    for i, value in enumerate((1, -1, False, "0")):
        bad = json.loads(original.read_bytes())
        bad["scene"]["groups"][2]["ext"]["formo.topology.ref.v1"] = value
        path = tmp_path / f"invalid-{i}.fm"
        path.write_text(json.dumps(bad), "utf8")
        reject_input(path)
        with pytest.raises(ValueError, match="topology reference"):
            Document(path)
    wrong = json.loads(old.read_bytes())
    wrong["scene"]["groups"][1]["ext"]["formo.topology.v1"][0]["input"][2] = 8
    path = tmp_path / "mismatch.fm"
    path.write_text(json.dumps(wrong), "utf8")
    reject_input(path)


def test_existing_independent_history_can_be_promoted_and_detached(document, tmp_path):
    initial = results(document, [WALL, edit({"ref": "wall"}, DIAGONAL)])
    target = {"id": initial[0]["object"]["id"]}
    original = document.scene.groups[0].ext
    assert isinstance(original["formo.topology.v1"], list)
    results(document, [{"op": "make_component", "target": target},
                       {"op": "instance", "target": target, "origin": [5000, 0, 0]}])
    a, b = document.scene.groups
    assert a.ext == b.ext and a.ext is not b.ext
    assert document.history.undo() and a.ext is original
    assert document.history.redo()
    handle, _ = graph(document, {"id": b.uid})
    assert handle["stamp"] == initial[1]["handle"]["stamp"]
    original = tmp_path / "shared.fm"
    igz.save_scene(document.scene, original)
    separate = tmp_path / "separate.fm"
    steps = [{"op": "make_unique", "target": target}, meshes(target, {"id": b.uid})]
    assert native(original, separate, steps)["results"] == results(document, steps)
    check(document, separate, "promoted")
    assert separate.read_bytes().count(b'"formo.topology.v1"') == 2
    assert b.mesh is not a.mesh


@pytest.mark.parametrize("count,mixed", [(31, False), (32, False), (65, True)])
def test_large_family_unmodified_fields_mixed_edits_and_late_rollback(document, tmp_path, monkeypatch, count, mixed):
    doc = document
    seed = family([WALL])
    seed += [{"op": "place_instances", "target": {"ref": "wall"},
              "grid": {"origin": [0, 0, 4000], "counts": [1, 1, count - 3], "spacing": [0, 0, 4000]}}]
    results(doc, seed)
    groups = doc.scene.groups
    assert len(groups) == count
    old = groups[0].mesh
    before = [(g.name, g.material, g.layer, g.xform, g.ext) for g in groups]
    source = tmp_path / "batch-source.fm"
    igz.save_scene(doc.scene, source)
    target = {"id": groups[1].uid}
    handle, _ = graph(doc, target)
    steps = [change(target, DIAGONAL, handle, definition(count))]
    if mixed:
        steps += [{"op": "translate", "target": target, "delta": [0, 0, 3100]},
                  {"op": "rename", "target": target, "name": "错层"}]
    revisions = doc.history.state, doc.revision, doc.scene.version

    def original():
        for g, (name, paint, layer, xform, ext) in zip(groups, before, strict=True):
            assert g.name == name and g.material is paint and g.layer == layer
            assert g.xform is xform and g.ext is ext and g.mesh is old

    saw = []

    def stop():
        saw.append(len({id(g.ext["formo.topology.v1"]) for g in groups}))
        raise ValueError("stop after publishing the mesh")

    with monkeypatch.context() as m:
        m.setattr(doc.history, "_rebind_dimensions", stop)
        fail = apply(doc, steps)
        assert not fail["events"] and fail["error"]["code"] == "commit"
    assert saw == [1]
    assert (doc.history.state, doc.revision, doc.scene.version) == revisions
    original()
    reply = apply(doc, steps)
    assert reply["ok"] and reply["events"][0]["changes"]["updated"] == [g.uid for g in groups]
    assert len({id(g.mesh) for g in groups}) == 1 and groups[0].mesh is not old
    assert len({id(g.ext) for g in groups}) == count
    assert len({id(g.ext["formo.topology.v1"]) for g in groups}) == 1
    assert groups[1].material is before[1][1] and groups[1].layer == before[1][2]
    assert (groups[1].xform is before[1][3]) != mixed
    assert groups[1].name == ("错层" if mixed else before[1][0])
    edited = tmp_path / "batch-modified.fm"
    assert native(source, edited, steps)["results"] == as_json(reply["results"])
    check(doc, edited, "large")
    assert doc.history.undo()
    original()
    assert doc.history.redo()
    check(doc, edited, "large-redone")
