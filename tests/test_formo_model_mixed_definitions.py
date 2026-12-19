# SPDX-License-Identifier: GPL-3.0-or-later
"""The first saved mesh and the first editable component may be different."""
import json
import subprocess

import pytest

from core.group import Group
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_component_height import members, resize
from tests.test_formo_model_height import fixture, inspect
from tests.test_formo_model_hierarchy import children
from tests.test_formo_model_linework import as_json


def make_file(doc, path, shape, visible_first, *, single=False):
    ids = members(doc, fixture(shape))
    first, other, child = doc.scene.groups
    child.locked = True
    tower = Group(name="塔楼")
    tower.component = False
    tower.adopt([child] if not single else [other, child])
    tower.xform.translate(10, 10, 2)
    tower.xform.rotate(90, 0, 0, 1)
    doc.scene.groups[:] = [first] if single else [first, other]
    doc.scene.groups.insert(int(visible_first), tower)
    igz.save_scene(doc.scene, path)
    return tower, first, other, child, [{"id": uid} for uid in ids]


def native(source, dest, steps):
    cli, _ = binaries()
    return execute_cli([cli, "run", "--open", source, "--output", dest], recipe("apply", steps))


def refused(source, steps):
    cli, _ = binaries()
    reply = subprocess.run([cli, "run", "--open", source],
                           input=json.dumps(recipe("apply", steps)).encode(), capture_output=True, timeout=30)
    assert reply.returncode == 1
    return json.loads(reply.stdout)


def check(doc, path, suffix):
    live = path.with_name(suffix + "-workbench.fm")
    igz.save_scene(doc.scene, live)
    assert json.loads(live.read_bytes()) == json.loads(path.read_bytes())


@pytest.mark.parametrize("shape", ["box", "slab", "12", "768"])
@pytest.mark.parametrize("visible_first", [False, True])
def test_cross_scope_definition_follows_remaining_owner_and_protects_nested_members(
        document, tmp_path, shape, visible_first):
    doc = document
    source = tmp_path / "original.fm"
    tower, a, b, child, (first, second, _) = make_file(doc, source, shape, visible_first)
    start = child.mesh
    query = [children(tower), {"op": "get", "target": second},
             {"op": "find_objects", "filter": {"instances_of": second}}, *inspect(first)]
    cli, _ = binaries()
    before = apply(doc, query, action="query")
    assert before["ok"] and before["results"][2]["total"] == 2
    assert before["results"][1]["object"]["prototype_id"] == a.uid
    got = execute_cli([cli, "run", "--open", source], recipe("query", query))
    assert got["results"] == as_json(before["results"])

    def guarded(path, count):
        steps = [{"op": "rename", "target": second, "name": "Pending"}, resize(second, count)]
        state = b.name, doc.revision, doc.history.state
        for failure in (apply(doc, steps), refused(path, steps)):
            assert not failure["ok"] and not failure["results"] and not failure["events"]
            assert (failure["error"]["code"], failure["error"]["step"]) == ("definition_conflict", 1)
        assert (b.name, doc.revision, doc.history.state) == state

    guarded(source, 2)
    split = [{"op": "make_unique", "target": first}, *query]
    result = apply(doc, split)
    assert result["ok"] and result["results"][2]["object"]["prototype_id"] == b.uid
    assert a.mesh is not start and b.mesh is start is child.mesh
    private = tmp_path / "separate.fm"
    assert native(source, private, split)["results"] == as_json(result["results"])
    check(doc, private, "separate")
    guarded(private, 1)
    assert apply(doc, [], action="undo")["ok"] and a.mesh is b.mesh is child.mesh
    guarded(source, 2)
    assert apply(doc, [], action="redo")["ok"] and a.mesh is not child.mesh
    final = tmp_path / "taller.fm"
    steps = [resize(first, 1), *inspect(first), *inspect(second), children(tower)]
    done = apply(doc, steps)
    assert done["ok"] and b.mesh is start is child.mesh
    assert native(private, final, steps)["results"] == as_json(done["results"])
    check(doc, final, "taller")
    reopened = Document(final)
    try:
        index = {g.uid: g for g in reopened.scene.groups}
        assert index[b.uid].mesh is index[tower.uid].children[0].mesh
        assert index[a.uid].mesh is not index[b.uid].mesh
        assert apply(reopened, query, action="query")["results"][0] == before["results"][0]
    finally:
        reopened.close()


@pytest.mark.parametrize("copy_first", [False, True])
def test_split_last_visible_owner_and_create_peer_in_same_transaction(document, tmp_path, copy_first):
    doc = document
    source = tmp_path / "one.fm"
    tower, a, b, child, (first, _, _) = make_file(doc, source, "box", True, single=True)
    copy = {"op": "instance", "target": first, "origin": [8000, 0, 0], "as": "next"}
    split = {"op": "make_unique", "target": first}
    steps = [*([copy, split] if copy_first else [split, copy]), children(tower),
             {"op": "get", "target": {"ref": "next"}}]
    result = apply(doc, steps)
    assert result["ok"] and b.mesh is child.mesh and a.mesh is not b.mesh
    created = doc.scene.groups[-1]
    assert (created.mesh is a.mesh) == (not copy_first)
    assert created.mesh is not child.mesh
    dest = tmp_path / "native.fm"
    answer = native(source, dest, steps)
    uid, = answer["events"][0]["changes"]["created"]
    assert json.loads(json.dumps(answer["results"]).replace(uid, created.uid)) == as_json(result["results"])
    saved = tmp_path / "current.fm"
    igz.save_scene(doc.scene, saved)
    assert json.loads(dest.read_text("utf8").replace(uid, created.uid)) == json.loads(saved.read_bytes())
    assert doc.history.undo() and a.mesh is child.mesh
    assert doc.history.redo() and a.mesh is not child.mesh
