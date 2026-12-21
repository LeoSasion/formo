# SPDX-License-Identifier: GPL-3.0-or-later
"""A private nested component must never replace a sibling's definition."""
import json

import pytest

from core.group import Group
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, recipe  # noqa: F401
from tests.test_formo_model_assembly_totals import collect
from tests.test_formo_model_component_height import family
from tests.test_formo_model_component_topology import PRIVATE, change, definition
from tests.test_formo_model_dependencies import watch
from tests.test_formo_model_edit_topology import (
    DIAGONAL, WALL, edit, matches, resolve, results, split,
)
from tests.test_formo_model_mixed_definitions import check, native, refused
from tests.test_formo_model_place_assembly import single
from tests.test_formo_model_topology import meshes
from tests.test_formo_native_save import connect
from tests.test_formo_rust_align import ALIGN, FACE, align
from tests.test_formo_rust_sdk import bound_flags
from tests.test_formo_workbench import request_workbench  # noqa: F401


def arrange(doc, path, visible, *, face=WALL):
    results(doc, family([dict(face, **{"as": "wall"})]))
    a, b, c = doc.scene.groups
    tower, level = Group(name="Tower"), Group(name="Level")
    level.adopt([b, c])
    tower.adopt([level])
    tower.component = level.component = False
    tower.xform.translate(15, 5, 0)
    level.xform.scale(-1, 1, 1)
    groups = [a, tower] if visible == "first" else [tower, a]
    if visible == "none":
        tower.adopt([level, a])
        groups = [tower]
    doc.scene.groups[:] = groups
    igz.save_scene(doc.scene, path)
    targets = [{"root_id": tower.uid, "path": [level.uid, node.uid]} for node in (b, c)]
    targets.append({"root_id": tower.uid, "path": [a.uid]} if visible == "none" else {"id": a.uid})
    return tower, (b, c, a), targets


def handles(doc, targets):
    initial, = results(doc, [meshes(*targets)], "query")
    assert len(initial["definitions"]) == 1
    return [item["handle"] for item in initial["instances"]]


def compare_files(doc, source, steps, expected):
    out = source.with_name("native.fm")
    made = native(source, out, steps)
    assert made["results"] == expected
    check(doc, out, "validated")
    again = Document(out)
    try:
        return results(again, [steps[-1]], "query")[0]
    finally:
        again.close()


@pytest.mark.parametrize("visible", ["first", "last", "none"])
@pytest.mark.parametrize("indices", [(0,), (1,), (0, 1), (1, 0)])
def test_private_child_preserves_source_uses_and_supports_history(document, tmp_path, visible, indices):
    source = tmp_path / "tree.fm"
    tower, nodes, targets = arrange(document, source, visible)
    before = handles(document, targets)
    unchanged = nodes[0].mesh
    root = {"id": tower.uid}
    checks = [watch(*targets), collect(root),
              *(resolve(t, h, ("face", 0)) for t, h in zip(targets, before)), meshes(*targets)]
    initial = results(document, checks, "query")
    ops = [change(targets[i], DIAGONAL, before[i]) for i in indices]
    steps = [*checks, *ops, *checks]
    dry = results(document, steps, "preview")
    assert dry[:len(initial)] == initial
    assert all(g.mesh is unchanged for g in nodes)
    assert apply(document, steps, access=False)["error"]["code"] == "permission"
    answer = apply(document, steps)
    assert answer["ok"], answer.get("error")
    event, = answer["events"]
    assert event["changes"]["updated"] == [tower.uid]
    diff = dry[-len(checks):]
    assert results(document, checks, "query") == diff
    assert len(diff[-1]["definitions"]) == 1 + len(indices)
    for i, node in enumerate(nodes):
        assert node.is_component()
        assert (node.mesh is unchanged) == (i not in indices)
        assert matches(diff[i+2]) == ([("ambiguous", [0, 1])] if i in indices else [("unique", [0])])
        assert (diff[-1]["instances"][i]["handle"] == before[i]) == (i not in indices)
    assert compare_files(document, source, steps, dry) == diff[-1]
    assert document.history.undo() and all(g.mesh is unchanged for g in nodes)
    assert results(document, checks, "query") == initial
    assert document.history.redo() and results(document, checks, "query") == diff
    with connect("--open", source, "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        edited = call(body=recipe("apply", steps, base))
        assert edited["results"] == dry
        assert edited["events"][0]["changes"] == event["changes"]
        for action, view in (("undo", initial), ("redo", diff), ("undo", initial)):
            edited = call(body=recipe(action, base=edited["revision"]))
            assert edited["ok"] and call(body=recipe("query", checks))["results"] == view


def test_failed_private_edit_checks_all_paths_and_permissions(document, tmp_path):
    source = tmp_path / "guard.fm"
    tower, nodes, targets = arrange(document, source, "last")
    first, second, _ = targets
    h1, h2, top = handles(document, targets)
    original = nodes[0].mesh
    actual = change(first, DIAGONAL, h1)
    for steps, code in [
        ([edit(first, DIAGONAL, h1)], "shared_geometry"),
        ([change(first, DIAGONAL)], "conflict"),
        ([change(first, DIAGONAL, top)], "conflict"),
        ([change(first, DIAGONAL, h2)], "conflict"),
        ([change(first, DIAGONAL, h1, definition(3))], "definition_conflict"),
        ([actual, change(second, split(12), h2)], "edge"),
        ([actual, actual], "conflict"),
    ]:
        for answer in [apply(document, steps), refused(source, steps)]:
            assert answer["error"]["code"] == code and not answer["events"], answer
        assert all(node.mesh is original for node in nodes)
    for ancestor in (tower, tower.children[0]):
        ancestor.component = True
        assert apply(document, [actual])["error"]["code"] == "shared_geometry"
        ancestor.component = False
    nodes[1].locked = True
    assert apply(document, [actual, change(second, DIAGONAL, h2)])["error"]["code"] == "locked"
    assert all(node.mesh is original for node in nodes)


def strip():
    # Large enough for both the surface and skin caches.
    points = [[x * 100, y * 100, 0] for x in range(129) for y in (0, 1)]
    faces = [[[i, i + 2, i + 3, i + 1]] for i in range(0, 256, 2)]
    return {"op": "build_mesh", "mesh": {"points": points, "faces": faces}}


@pytest.mark.parametrize("bound", [False, True])
def test_embedded_skin_and_rays_follow_staged_private_edits_and_history(request, document, tmp_path, bound):
    # The chosen occurrence is mirrored twice, its neighbor once, and
    # the third placement is outside the mirrored level.
    source = tmp_path / "nested.fm"
    _, _, (other, chosen, direct) = arrange(document, source, "none", face=strip())
    targets = [chosen, other, direct]
    queries = [
        {"op": "inspect_skin", "targets": targets},
        {"op": "cast_rays", "targets": targets, "with_handles": True, "rays": [
            {"origin": [15051, y, 1000], "direction": [0, 0, -1]} for y in (25039, 5039)]},
    ]
    query = recipe("query", queries)
    flags, env = bound_flags(request, bound, source=source)
    with connect(*flags, env=env) as call:
        before = call(body=query)
        assert before["ok"], before.get("error")
        assert call(body=query) == before
        skin, rays = before["results"]
        initial, = skin["definitions"]
        assert initial["faces"] == 128 and not initial["same_direction"]
        hit, peer = rays["items"]
        assert hit["id"] == chosen["path"][-1] and peer["id"] == direct["path"][-1]
        assert hit["face"] == peer["face"] == 0 and hit["front"] and peer["front"]
        observed = skin["instances"][0]["handle"]
        check_graph = recipe("query", [{"op": "read_meshes", "targets": targets}])

        def verify_handles(reports):
            graph, = call(body=check_graph)["results"]
            expected = [item["handle"] for item in graph["instances"]]
            assert reports[1]["targets"] == expected == [item["handle"] for item in reports[0]["instances"]]
            assert [h["target"] for h in reports[1]["items"]] == [0, 2]

        verify_handles(before["results"])
        reverse = change(chosen, {"kind": "reverse_faces", "faces": [0]}, observed)
        steps = [*queries, reverse, *queries]
        base = before["revision"]
        bad = call(body=recipe("apply", [*steps, reverse], base))
        assert bad["error"]["code"] == "conflict" and not bad["events"]
        assert call(body=query) == before
        dry = call(body=recipe("preview", steps, base))
        assert dry["ok"] and not dry["events"] and call(body=query) == before
        made = call(body=recipe("apply", steps, base))
        assert made["ok"] and made["results"] == dry["results"]
        assert made["results"][:2] == before["results"] and len(made["events"]) == 1
        changed, picks = made["results"][-2:]
        assert [i["definition"] for i in changed["instances"]] == [0, 1, 1]
        assert len(changed["definitions"][0]["same_direction"]) == 1
        assert changed["definitions"][1] == initial
        assert changed["instances"][0]["handle"] != observed
        moved, unchanged = picks["items"]
        assert not moved["front"] and moved["normal"] == [0, 0, -1] and unchanged == peer
        current = made
        for action, expected in [(None, [changed, picks]), ("undo", before["results"]),
                                 ("redo", [changed, picks])]:
            if action:
                current = call(body=recipe(action, base=current["revision"]))
                assert current["ok"] and len(current["events"]) == 1
            for _ in range(2):
                assert call(body=query)["results"] == expected
            verify_handles(expected)


@pytest.mark.parametrize("bound", [False, True])
def test_cached_properties_on_handoff_and_nested_stamp(request, document, tmp_path, bound):
    source = tmp_path / "handoff.fm"
    _, _, (other, chosen, owner) = arrange(document, source, "first", face=strip())
    results(document, [{"op": "instance", "target": owner, "origin": [0, 15000, 0]}])
    peer = {"id": document.scene.groups[-1].uid}
    igz.save_scene(document.scene, source)
    targets = [chosen, other, owner, peer]
    reads = [
        {"op": "read_mesh_attributes", "targets": targets},
        {"op": "inspect_skin", "targets": targets},
        {"op": "cast_rays", "targets": targets, "rays": [
            {"origin": [x, y, 1000], "direction": [0, 0, -1]}
            for x, y in [(15051, 25039), (51, 39), (51, 15039)]]},
    ]
    query = recipe("query", reads)
    flags, env = bound_flags(request, bound, source=source)
    with connect(*flags, env=env) as call:
        before = call(body=query)
        assert before["ok"] and call(body=query) == before
        props, skin, rays = before["results"]
        assert len(props["definitions"]) == len(skin["definitions"]) == 1
        assert props["instances"] == skin["instances"]
        assert [hit["id"] for hit in rays["items"]] == [chosen["path"][-1], owner["id"], peer["id"]]
        observed = props["instances"][0]["handle"]
        table = {"faces": [{"face": 0, "material": "砖红"}]}
        stamp = change(chosen, {"kind": "set_attributes", "attributes": table}, observed)
        batch = [{"op": "make_unique", "target": owner}, *reads, stamp, *reads]
        reply = call(body=recipe("apply", batch, before["revision"]))
        assert reply["ok"], reply.get("error")
        assert len(reply["events"]) == 1
        between = reply["results"][1:4]
        assert between[0]["instances"] == between[1]["instances"]
        assert [v["definition"] for v in between[0]["instances"]] == [0, 0, 1, 0]
        assert between[2] == rays
        after = reply["results"][-3:]
        assert after[0]["instances"] == after[1]["instances"]
        assert [v["definition"] for v in after[0]["instances"]] == [0, 1, 2, 1]
        assert [d["attributes"] for d in after[0]["definitions"]] == [table, {}, {}]
        assert after[0]["instances"][0]["handle"] != observed
        assert after[1]["definitions"] == skin["definitions"] * 3
        assert after[2] == rays
        assert call(body=query)["results"] == after
        for action, expected in [("undo", before["results"]), ("redo", after)]:
            reply = call(body=recipe(action, base=reply["revision"]))
            assert reply["ok"] and call(body=query)["results"] == expected


@pytest.mark.parametrize("bound", [False, True])
def test_public_guest_isolates_nested_component_at_confirmed_revision(request, document, tmp_path, bound):
    source = tmp_path / "plugin.fm"
    tower, groups, targets = arrange(document, source, "last", face=FACE)
    flags, env = bound_flags(request, bound, source=source)
    with connect(*flags, env=env) as call:
        query = recipe("query", [meshes(*targets)])
        before = call(body=query)
        initial = before["results"][0]
        base = before["revision"]
        chosen = initial["instances"][0]["handle"]
        args = align([chosen], "apply", base)
        assert call(ALIGN, args)["error"]["code"] == "shared_geometry"
        seed, = args["arguments"]["seeds"]
        seed["scope"] = definition(3)
        assert call(ALIGN, args)["error"]["code"] == "definition_conflict"
        seed["scope"] = PRIVATE
        dry = call(ALIGN, dict(args, action="preview"))
        assert dry["ok"] and not dry["events"] and call(body=query) == before
        assert dry["plugin"]["data"]["patches"][0]["path"] == chosen["path"]
        made = call(ALIGN, args)
        assert made["ok"] and made["results"] == dry["results"]
        assert made["events"][0]["changes"]["updated"] == [tower.uid]
        assert call(ALIGN, args)["error"]["code"] == "conflict"
        state = call(body=query)["results"][0]
        assert [row["definition"] for row in state["instances"]] == [0, 1, 1]
        assert state["definitions"][1] == initial["definitions"][0]
        assert state["instances"][0]["handle"] != chosen
        for i in (1, 2):
            assert state["instances"][i]["handle"] == initial["instances"][i]["handle"]
        undo = call(body=recipe("undo", base=made["revision"]))
        assert undo["ok"] and call(body=query)["results"] == [initial]
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert redo["ok"] and call(body=query)["results"] == [state]


@pytest.mark.parametrize("private_first", [False, True])
@pytest.mark.parametrize("promote_top_peer", [False, True])
def test_top_and_nested_splits_in_one_batch_keep_the_correct_remaining_family(
        document, tmp_path, private_first, promote_top_peer):
    source = tmp_path / "both.fm"
    tower, nodes, targets = arrange(document, source, "last")
    if promote_top_peer:
        results(document, [{"op": "instance", "target": targets[2], "origin": [9000, 0, 0]}])
        targets.append({"id": document.scene.groups[-1].uid})
        igz.save_scene(document.scene, source)
    start = handles(document, targets)
    top = change(targets[2], split(2), start[2])
    member = change(targets[0], DIAGONAL, start[0])
    checks = [collect({"id": tower.uid}), watch(targets[1]), meshes(*targets)]
    original = results(document, checks, "query")
    order = (member, top) if private_first else (top, member)
    steps = [order[0], *checks, order[1], *checks]
    applied = results(document, steps)
    expected = applied[-len(checks):]
    assert results(document, checks, "query") == expected
    family_ids = [row["definition"] for row in expected[-1]["instances"]]
    assert family_ids == ([0, 1, 2, 1] if promote_top_peer else [0, 1, 2])
    assert compare_files(document, source, steps, applied) == expected[-1]
    with connect("--open", source, "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        result = call(body=recipe("apply", steps, base))
        assert result["ok"] and result["results"] == applied
        for action, state in (("undo", original), ("redo", expected)):
            result = call(body=recipe(action, base=result["revision"]))
            assert result["ok"] and call(body=recipe("query", checks))["results"] == state


@pytest.mark.parametrize("place_first", [True, False])
def test_new_assembly_uses_original_when_old_embedded_users_detach(document, tmp_path, place_first):
    source = tmp_path / "new.fm"
    _, nodes, targets = arrange(document, source, "first")
    a, b, top = targets
    h1, h2, _ = handles(document, targets)
    original = nodes[0].mesh
    detach = [change(a, DIAGONAL, h1), change(b, split(3), h2)]
    assembly = single(top)
    steps = [assembly, *detach] if place_first else [*detach, assembly]
    query = meshes(*targets)
    results(document, steps)
    new = document.scene.groups[-1]
    assert new.children[0].mesh is original and nodes[2].mesh is original
    assert all(leaf.mesh is original for leaf in new.children[1].children)
    live = results(document, [query, collect({"id": new.uid})], "query")
    out = tmp_path / "attached.fm"
    made = native(source, out, steps)
    created, = made["events"][0]["changes"]["created"]
    with connect("--open", out, "--allow-modeling") as call:
        status = call(body=recipe("query", [query, collect({"id": created})]))
        assert status["ok"] and status["results"] == live
    with connect("--open", source, "--allow-modeling") as call:
        before = call(body=recipe("query", [query]))
        made = call(body=recipe("apply", steps, before["revision"]))
        created, = made["events"][0]["changes"]["created"]
        assert call(body=recipe("query", [query, collect({"id": created})]))["results"] == live
        undo = call(body=recipe("undo", base=made["revision"]))
        assert undo["ok"] and call(body=recipe("query", [query]))["results"] == before["results"]
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert redo["ok"]
        assert call(body=recipe("query", [query, collect({"id": created})]))["results"] == live


def test_occurrence_local_measurement_snapping_paint_and_annotated_history(document, tmp_path):
    from tests.test_formo_model_attributes import assign, read
    from tests.test_formo_model_member_edits import height
    from tests.test_formo_model_menu import menu
    from tests.test_formo_model_rays import BOX, cast, ray
    from tests.test_formo_model_snap import snap

    results(document, [BOX, {"op": "make_component", "target": {"ref": "p"}},
                       dict(single({"ref": "p"}), origin=[7000, 0, 0]),
                       {"op": "define_material", "name": "blue", "rgb": [24, 50, 200]}])
    prototype, tower = document.scene.groups
    chosen, level = tower.children
    peer = level.children[0]
    a = {"root_id": tower.uid, "path": [chosen.uid]}
    b = {"root_id": tower.uid, "path": [level.uid, peer.uid]}
    top = {"id": prototype.uid}
    source = tmp_path / "cube.fm"
    igz.save_scene(document.scene, source)
    queries = [cast(ray(7500, 500, 4500), targets=[a]), cast(ray(500, 500), targets=[top]),
               snap([7000, 0, 3000], targets=[a], with_handles=True),
               {"op": "measure", "target": a}, collect({"id": tower.uid}),
               watch(a), watch(b), read(a, b, top)]
    start = results(document, queries, "query")
    original = chosen.mesh
    resize = dict(height(document, a, 3000), scope=PRIVATE)
    new = results(document, [resize], "preview")[0]["handle"]
    color = change(a, assign(faces=[{"face": 0, "material": "blue"}]), new)
    steps = [*queries, resize, *queries, color, *queries]
    dry = results(document, steps, "preview")
    expected = dry[-len(queries):]
    assert expected[0]["items"][0]["point"][2] == 3
    assert expected[1] == start[1]
    assert start[2]["items"] == [None] and expected[2]["items"][0]["target"] == 0
    assert expected[3]["geometry"]["bounds"] == [[7, 0, 0], [9, 1, 3]]
    assert expected[5] != start[5] and expected[6] == start[6]
    assert "preview:private" not in json.dumps(dry)
    assert apply(document, [resize, change(a, assign(faces=[{"face": 0, "material": "absent"}]), new)])["ok"] is False
    assert results(document, queries, "query") == start and chosen.mesh is original
    actual = results(document, steps)
    assert actual == dry and results(document, queries, "query") == expected
    assert compare_files(document, source, steps, dry) == expected[-1]
    assert document.history.undo() and chosen.mesh is original
    for x in (7, 0):
        menu(document, op="dimension_add", a=[x, 0, 0], b=[x, 0, 1], at=[x, -0.5, .5])
    local, fixed = document.scene.dimensions
    sibling_anchor = fixed.anchor_b
    assert local.anchor_b.chain == (tower, chosen)
    assert results(document, steps) == dry
    for expected_h, action in [(3, None), (1, "undo"), (3, "redo")]:
        if action:
            assert getattr(document.history, action)()
        assert local.value() == pytest.approx(expected_h)
        assert local.anchor_b.chain == (tower, chosen) and local.anchor_b.mesh is chosen.mesh
        assert fixed.anchor_b is sibling_anchor and fixed.value() == pytest.approx(1)
        assert prototype.mesh is peer.mesh is original
    saved = tmp_path / "dimensions.fm"
    igz.save_scene(document.scene, saved)
    loaded = Document(saved)
    try:
        annotated, fixed = loaded.scene.dimensions
        tree = loaded.scene.groups[1]
        assert annotated.anchor_b.chain == (tree, tree.children[0]) and annotated.value() == pytest.approx(3)
        assert fixed.anchor_b.chain == (loaded.scene.groups[0],) and fixed.value() == pytest.approx(1)
    finally:
        loaded.close()
