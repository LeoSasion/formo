# SPDX-License-Identifier: GPL-3.0-or-later
"""Regression cases at the boundaries between the host and Rust transactions."""
import json
from pathlib import Path

import pytest

from benchmarks.reuse.summary import fastest
from core.dimension import Dimension
from core.purge import unused_materials
from scripts.formo_workbench import Document
from tests.test_component_copies_follow_edits import (
    InsertGroupCommand, MakeComponentOfCommand, MoveGroupCommand, V, _square, copy_group,
)
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_attributes import PALETTE, PANEL, REF, SHEET, assign, one, read
from tests.test_formo_model_component_topology import change, definition
from tests.test_formo_model_dependencies import replay, watch
from tests.test_formo_model_edit_topology import edit, graph, results
from tests.test_formo_model_menu import menu
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import bound_flags
from tests.test_formo_workbench import request_workbench  # noqa: F401


@pytest.mark.parametrize("ambiguous", [False, True])
def test_sibling_dimension_through_recovery_and_history(document, tmp_path, ambiguous):
    scene = document.scene
    a, b = _square(0, name="A"), _square(3, name="B")
    scene.groups.extend([a, b])
    document.history.execute(MakeComponentOfCommand([], [], [a, b], name="Pair"))
    group, = scene.groups
    dup = copy_group(group, V(0, 5, 0))
    scene.groups.append(dup)
    dim = Dimension(V(), V(1, 0, 0), V(0, -1, 0))
    dim.bind(scene)
    scene.dimensions.append(dim)

    def check(doc, height):
        parent = doc.scene.groups[0]
        dimension, = doc.scene.dimensions
        if ambiguous and height:
            assert dimension.a == V() and dimension.b == V(1, 0, 0)
            assert dimension.anchor_a is dimension.anchor_b is None
            return
        assert dimension.a.z() == dimension.b.z() == height
        for anchor in (dimension.anchor_a, dimension.anchor_b):
            assert anchor.chain == (parent, parent.children[0]) and anchor.alive(doc.scene)

    def reopen(data, height):
        path = tmp_path / "dimension.fm"
        path.write_bytes(data)
        snapshot = Document(path)
        try:
            check(snapshot, height)
        finally:
            snapshot.close()

    check(document, 0)
    document.begin_group_edit(dup)
    document.history.execute(MoveGroupCommand(dup.children[0], V(0, 0, 2)))
    if ambiguous:
        other = copy_group(dup.children[0], V(0, 2, 0), _in_definition=True)
        document.history.execute(InsertGroupCommand(other))
        assert other.mesh is dup.children[0].mesh
    reopen(document.recovery_download(), 2)
    assert scene.edit_group is dup
    check(document, 0)
    document.end_group_edit()
    check(document, 2)
    reopen(document.download(), 2)
    assert document.history.undo()
    check(document, 0)
    reopen(document.download(), 0)
    assert document.history.redo()
    check(document, 2)
    reopen(document.download(), 2)


def test_only_reverse_side_uses_paint_and_follows_menu_rename(document, tmp_path):
    t = one(document, attrs={"faces": [{"face": 0, "back_material": "深蓝"}]})
    face = document.scene.groups[0].mesh.faces[0]
    before = face.attrs["back"]
    assert "深蓝" not in unused_materials(document.scene)
    menu(document, op="material_edit", material="深蓝", name="釉面")

    def verify(name):
        assert name not in unused_materials(document.scene)
        assert face.attrs["back"]["mat"] == name
        table = results(document, [read(t)], "query")[0]["attributes"]
        assert table == [{"faces": [{"face": 0, "back_material": name}]}]

    verify("釉面")
    assert document.history.undo()
    verify("深蓝")
    assert face.attrs["back"] is before
    assert document.history.redo()
    verify("釉面")
    path = tmp_path / "双面.fm"
    path.write_bytes(document.download())
    cli, _ = binaries()
    checks = [read(t), watch(t)]
    assert execute_cli([cli, "run", "--open", path], recipe("query", checks))["results"] == results(
        document, checks, "query")


def test_unicode_resource_spaces_are_readable_after_publication(document):
    layer, paint = "屋\u00a0顶", "墙　灰"
    attrs = {"faces": [{"face": 0, "material": paint, "layer": layer}]}
    initial = results(document, [dict(PALETTE[0], name=layer), dict(PALETTE[-1], name=paint),
                                 dict(PANEL, mesh=SHEET, attributes=attrs), read(REF)])[-1]
    t = {"id": document.scene.groups[0].uid}
    assert results(document, [read(t)], "query")[0]["attributes"] == initial["attributes"] == [attrs]


@pytest.mark.parametrize("bound", [False, True])
def test_sparse_topics_and_default_layer_lock_across_mcp_sessions(request, bound):
    flags, env = bound_flags(request, bound)
    with connect(*flags, env=env) as call:
        cursor = call(body=recipe("query"))["revision"]

        def commit(*steps, action="apply"):
            nonlocal cursor
            result = call(body=recipe(action, steps, cursor))
            assert result["ok"] and len(result["events"]) == 1, result.get("error")
            cursor = result["revision"]
            return result

        attrs = {"edges": [{"edge": i, "layer": "面板"} for i in range(4)],
                 "faces": [{"face": 0, "layer": "面板", "back_material": "深蓝"}]}
        both = {"materials", "layers"}
        commit(*PALETTE)
        made = commit(dict(PANEL, mesh=SHEET, attributes=attrs))
        assert both <= set(made["events"][0]["changes"]["topics"])
        t = {"id": made["events"][0]["changes"]["created"][0]}
        before = commit({"op": "assign_layer", "target": t, "layer": "面板"}, read(t), watch(t))
        assert before["results"][-1]["affected"]["layers"] == ["面板"]
        handle = before["results"][-2]["instances"][0]["handle"]
        patch = edit(t, assign(faces=[{"face": 0}]), handle)
        locked = {"op": "set_layer_state", "name": "Layer 0", "locked": True}
        failed = call(body=recipe("apply", [locked, patch], cursor))
        assert failed["error"]["code"] == "layer" and not failed["events"]
        assert call(body=recipe("query"))["revision"] == cursor
        changed = commit(patch, watch(t))
        keys = changed["results"][-1]["affected"]
        assert keys["layers"] == ["Layer 0", "面板"]
        for row in (changed, commit(action="undo"), commit(action="redo")):
            assert both <= set(row["events"][0]["changes"]["topics"])
        since = cursor
        event = commit(locked)
        recorded = call(body=recipe("query", [replay(since, keys)]))
        assert recorded["results"][0]["items"] == event["events"]
        commit(action="undo")
        state = call(body=recipe("query", [read(t), watch(t)]))["results"]
        assert state[-1]["affected"] == keys
        hidden = assign(faces=[{"face": 0, "hidden": True}])
        change = commit(edit(t, hidden, state[0]["instances"][0]["handle"]))
        assert not both.intersection(change["events"][0]["changes"]["topics"])


def test_forking_a_staged_property_table_charges_each_publication(document):
    count = 128
    mesh = {"points": [[100 * i, y, 0] for i in range(count + 1) for y in (0, 200)],
            "faces": [[[i, i + 2, i + 3, i + 1]] for i in range(0, count * 2, 2)]}
    key = "x" * 100
    results(document, [dict(PALETTE[0], name=key), dict(PALETTE[-1], name=key),
                       dict(PANEL, mesh=mesh), {"op": "make_component", "target": REF},
                       {"op": "place_instances", "target": REF,
                        "origins": [[0, 1000 * i, 0] for i in range(1, 25)]}])
    groups = document.scene.groups
    refs = [{"id": g.uid} for g in groups]
    op = assign(faces=[{"face": i, "material": key, "back_material": key, "layer": key} for i in range(count)])
    change_all = change(refs[0], op, graph(document, refs[0])[0], definition(len(groups)))
    steps = [change_all, *({"op": "make_unique", "target": t} for t in refs[:-1])]
    before = document.revision
    original = groups[0].mesh
    reply = apply(document, steps)
    assert reply["error"]["code"] == "limit" and "properties" in reply["error"]["message"], reply.get("error")
    assert document.revision == before and not reply["events"]
    assert all(g.mesh is original for g in groups)
    results(document, steps[:3])
    assert len({id(g.mesh) for g in groups}) == 3
    assert document.history.undo() and all(g.mesh is original for g in groups)
    assert document.history.redo() and len({id(g.mesh) for g in groups}) == 3


def test_stable_budget_rejections_are_never_successful_performance_samples():
    folder = Path(__file__).resolve().parents[1] / "benchmarks/results/reuse/sdk-attributes-1"
    for entry in ("local", "bound"):
        rows = [json.loads(line) for line in (folder / f"api217-{entry}-128.jsonl").read_text("utf8").splitlines()]
        refused, = [row for row in rows if row.get("values", {}).get("rejected")]
        assert fastest(refused) == (None, None, 0)
        assert any(fastest(r)[2] == 9 for r in rows if "samples" in r)
