# SPDX-License-Identifier: GPL-3.0-or-later
"""Scoped invalidations without copying every member into the commit log."""
import pytest

from formats import igz
from tests.test_formo_model_api import apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_color import edit, stamp
from tests.test_formo_model_members import FILE, ROOT, TIP, tower  # noqa: F401
from tests.test_formo_model_menu import menu
from tests.test_formo_model_observers import NAME, info, read
from tests.test_formo_model_place_assembly import single
from tests.test_formo_model_spatial import check, invocation
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import bound_flags
from tests.test_formo_wasm_plugins import modules
from tests.test_formo_workbench import request_workbench  # noqa: F401

TOOL = "formo.inspect.dependencies"


def watch(*targets):
    return {"op": "read_dependencies", "targets": list(targets)}


def replay(since, affected, **filters):
    return {"op": "changes_since", "since": since, "filter": {"affected": affected, **filters}}


@pytest.mark.parametrize("bound", [False, True])
def test_palette_layer_and_placement_refresh_independently(request, bound):
    flags, env = bound_flags(request, bound)
    _, _, inspector = modules()
    with connect(*flags, "--plugin", inspector, "--plugin", info(), env=env) as call:
        cursor = call(body=recipe("query"))["revision"]
        events = []

        def commit(*steps, action="apply"):
            nonlocal cursor
            result = call(body=recipe(action, steps, cursor))
            assert result["ok"] and len(result["events"]) == 1, result.get("error")
            cursor = result["revision"]
            events.extend(result["events"])
            return result

        made = commit(*stamp(), {"op": "define_layer", "name": "东侧"},
                      {"op": "assign_layer", "target": {"ref": "side"}, "layer": "东侧"},
                      watch({"ref": "side"}))
        a, b = made["events"][0]["changes"]["created"]
        first = cursor
        keys = {"roots": [b], "definitions": [a], "layers": ["Layer 0", "东侧"], "materials": ["砖红"]}
        step = watch({"id": b})
        original = call(body=recipe("query", [step], first))
        assert original["results"] == [made["results"][-1]] == [{"kind": "dependencies", "affected": keys}]
        assert call(TOOL, dict(invocation(step), base=first)) == original
        assert call(TOOL, dict(invocation(step), action="apply", base=first))["error"]["code"] == "permission"

        commit({"op": "rename", "target": {"id": a}, "name": "Other"})
        commit(edit("水泥"))
        commit({"op": "activate_layer", "name": "东侧"})
        commit(edit())
        commit({"op": "set_layer_state", "name": "东侧", "locked": True})
        commit(action="undo")
        commit(action="redo")
        commit(action="undo")
        assert call(TOOL, dict(invocation(step), base=first))["error"]["code"] == "conflict"
        assert not call(body=recipe("apply", [edit(), watch({"id": "missing"})], cursor))["ok"]
        assert not call(body=recipe("preview", [edit()], cursor))["events"]
        commit({"op": "paint", "target": {"id": b}, "material": "水泥"}, step)
        new_keys = dict(keys, materials=["水泥"])
        assert call(TOOL, invocation(step))["results"][0]["affected"] == new_keys
        assert events[-1]["changes"]["updated"] == [b]
        params = replay(first, keys)
        expected = events[4:]
        page = call(body=recipe("query", [params]))
        assert page["results"] == [{"kind": "changes", "items": expected, "next": cursor, "more": False}]
        observer = call(NAME, read(first, filter=params["filter"]))
        assert observer["results"] == page["results"]
        assert observer["plugin"]["data"]["transactions"] == len(expected)
        skipped = call(NAME, read(first, filter=params["filter"], limit=3))
        assert "plugin" not in skipped and skipped["results"][0]["next"] == events[3]["revision"]
        filtered = call(NAME, read(first, filter={"affected": keys, "actions": ["redo"]}))
        assert filtered["results"][0]["items"] == [events[7]]
        commit(edit("砖红", (90, 21, 12)))
        commit(edit("水泥", (12, 31, 60)))
        assert call(NAME, read(page["revision"], filter={"affected": new_keys}))["results"][0]["items"] == events[-1:]


def test_explicit_child_path_does_not_expand_siblings_or_copy_geometry(tower):
    cli, _, _ = modules()
    selected, whole = watch(TIP), watch(ROOT)
    assert check(tower, selected, whole) == execute_cli(
        [cli, "run", "--open", FILE], recipe("query", [selected, whole]))["results"]
    root, = tower.scene.groups
    parent = root.children[-1]
    target = parent.children[-1]
    root.material = {"mat": "parent"}
    parent.layer = "floor"
    target.layer = "column"
    root.children[0].material = {"mat": "sibling"}
    target.mesh.faces[0].attrs.update(mat="front", back={"mat": "back"}, layer="finish")
    target.mesh.edges[0].material = {"mat": "edge"}
    target.mesh.edges[0].layer = "line"
    leaf, all_items = check(tower, selected, whole)
    assert leaf["affected"]["roots"] == [root.uid]
    assert {"floor", "column", "finish", "line"} <= set(leaf["affected"]["layers"])
    assert {"parent", "front", "back", "edge"} <= set(leaf["affected"]["materials"])
    assert "sibling" not in leaf["affected"]["materials"]
    assert "sibling" in all_items["affected"]["materials"]


def test_new_assembly_keeps_parent_and_definition_across_reopen(document, tmp_path):
    cli, _, _ = modules()
    steps = stamp() + [single({"ref": "wall"}), watch({"ref": "block"})]
    result = apply(document, steps)
    assert result["ok"], result.get("error")
    source, _, root = document.scene.groups
    path = {"root_id": root.uid, "path": [root.children[1].uid, root.children[1].children[0].uid]}
    queries = [watch(path), watch({"id": root.uid})]
    rows = check(document, *queries)
    assert rows == [result["results"][-1]] * 2
    assert rows[0]["affected"] == {"definitions": [source.uid], "roots": [root.uid], "layers": ["Layer 0"]}
    out = tmp_path / "keys.fm"
    igz.save_scene(document.scene, out)
    assert execute_cli([cli, "run", "--open", out], recipe("query", queries))["results"] == rows
    old = document.revision
    menu(document, op="object_hide", ids=[root.uid])
    menu(document, op="undo")
    matched, = check(document, replay(old, rows[0]["affected"], origins=["menu"]))
    assert [e["action"] for e in matched["items"]] == ["apply", "undo"]


def test_live_mesh_resource_names_survive_lazy_open_and_menu_recolor(document, tmp_path):
    from scripts.formo_workbench import Document
    assert apply(document, stamp())["ok"]
    owner, peer = document.scene.groups
    owner.mesh.faces[0].attrs["mat"] = "水泥"
    owner.mesh.edges[0].material = document.scene.materials["水泥"].face_attrs()
    step = watch({"id": peer.uid})
    result, = check(document, step)
    assert result["affected"]["materials"] == sorted(["砖红", "水泥"])
    out = tmp_path / "paint.fm"
    igz.save_scene(document.scene, out)
    reopened = Document(out)
    try:
        same, = check(reopened, step)
        assert same == result
        cursor = reopened.revision
        menu(reopened, op="material_edit", material="水泥", color=[40, 42, 43])
        page, = check(reopened, replay(cursor, same["affected"]))
        assert len(page["items"]) == 1 and page["items"][0]["changes"]["updated"] == []
    finally:
        reopened.close()


def test_bad_dependency_scope_and_late_query_failure_are_atomic(document):
    base = document.revision
    for scope, code in [({}, "invalid_filter"), ({"roots": [""]}, "invalid_filter"),
                        ({"materials": ["A", "A"]}, "invalid_filter"),
                        ({"layers": ["x"*1025]}, "invalid_filter"),
                        ({"definitions": [str(i) for i in range(257)]}, "limit")]:
        response = apply(document, [replay(base, scope)], action="query")
        assert response["error"]["code"] == code
    for targets in [[], [{"ref": "wall"}]*65, [{"id": "unknown"}]]:
        result = apply(document, [*stamp(), watch(*targets)])
        assert not result["ok"] and not result["events"]
        assert not document.scene.groups and document.revision == base
