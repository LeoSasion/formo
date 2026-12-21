# SPDX-License-Identifier: GPL-3.0-or-later
"""Edit an original child graph without granting writes to unrelated occurrences."""
import pytest

from core.group import Group
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_assembly_totals import collect
from tests.test_formo_model_attributes import assign, neighborhood
from tests.test_formo_model_dependencies import watch
from tests.test_formo_model_edit_topology import edit, graph, move, resolve, results, split
from tests.test_formo_model_menu import menu
from tests.test_formo_model_rays import BOX
from tests.test_formo_model_snap import snap
from tests.test_formo_model_topology import meshes
from tests.test_formo_native_save import connect
from tests.test_formo_rust_align import ALIGN, FACE, align
from tests.test_formo_rust_sdk import INSPECT, bound_flags, guest
from tests.test_formo_workbench import request_workbench  # noqa: F401


@pytest.fixture
def branch(document, tmp_path):
    results(document, [{"op": "define_material", "name": "Paint", "rgb": [34, 80, 160]}, BOX])
    leaf, = document.scene.groups
    outer, inner = Group(name="House"), Group(name="Floor")
    inner.adopt([leaf])
    outer.adopt([inner])
    outer.component = inner.component = False
    outer.xform.translate(7, 3, 0)
    inner.xform.scale(-1, 1, 1)
    document.scene.groups[:] = [outer]
    path = tmp_path / "source.fm"
    igz.save_scene(document.scene, path)
    doc = Document(path)
    try:
        root, = doc.scene.groups
        floor, = root.children
        member, = floor.children
        target = {"root_id": root.uid, "path": [floor.uid, member.uid]}
        yield doc, target, (root, floor, member), path
    finally:
        doc.close()


def height(doc, target, z=2000):
    handle, mesh = graph(doc, target)
    positions = [(i, [round(1000*x), round(1000*y), z])
                 for i, (x, y, old) in enumerate(mesh["points"]) if old == 1]
    assert len(positions) == 4
    return edit(target, move(*positions), handle)


def views(target):
    root = {"id": target["root_id"]}
    floor = dict(target, path=target["path"][:1])
    return [{"op": "measure", "target": t} for t in (root, floor, target)] + [
        collect(root), collect(floor), collect(target), meshes(target), watch(root),
        snap([7000, 3000, 2000], targets=[target], with_handles=True)]


def test_private_child_uses_current_pose_and_one_transaction_in_both_hosts(branch, tmp_path):
    doc, target, (root, floor, leaf), source = branch
    cli, _ = binaries()
    checks = views(target)
    original = results(doc, checks, "query")
    prior = leaf.mesh
    change = height(doc, target)
    old = change["expected"]
    steps = [*checks, change, *checks, resolve(target, old, ("vertex", 0))]
    before = doc.revision
    dry = results(doc, steps, "preview")
    assert leaf.mesh is prior and doc.revision == before and not doc.history.undo_stack
    assert dry[:len(checks)] == original
    assert dry[-1]["matches"][0]["state"] == "unique"
    assert dry[-1]["matches"][0]["targets"] == [0]
    edited = dry[len(checks)]
    handle = edited["handle"]
    assert handle["path"] == [root.uid, floor.uid, leaf.uid]
    assert handle["owner"] == old["owner"] and handle["stamp"] != old["stamp"]
    after = dry[len(checks)+1:-1]
    for item in after[:6]:
        assert item["geometry"]["bounds"] == [[5, 3, 0], [7, 4, 2]]
    assert after[-1]["targets"] == [handle] and after[-1]["items"][0]["target"] == 0
    assert after[6]["instances"][0]["handle"] == handle
    assert original[-1]["items"] == [None]
    made = apply(doc, steps)
    assert made["ok"] and len(made["events"]) == 1
    assert made["events"][0]["changes"]["updated"] == [root.uid]
    assert "topology" in made["events"][0]["changes"]["topics"]
    assert results(doc, checks, "query") == after
    assert len(doc.history.undo_stack) == 1 and leaf.mesh is not prior
    assert doc.history.undo() and leaf.mesh is prior and results(doc, checks, "query") == original
    assert doc.history.redo() and results(doc, checks, "query") == after
    live, native = tmp_path / "live.fm", tmp_path / "native.fm"
    igz.save_scene(doc.scene, live)
    run = execute_cli([cli, "run", "--open", source, "--output", native], recipe("apply", steps))
    assert run["ok"] and run["results"] == dry
    for path in (live, native):
        assert execute_cli([cli, "run", "--open", path], recipe("query", checks))["results"] == after
        again = Document(path)
        try:
            assert results(again, checks, "query") == after
        finally:
            again.close()
    with connect("--open", source, "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        sent = call(body=recipe("apply", steps, base))
        assert sent["results"] == dry and len(sent["events"]) == 1
        assert call(body=recipe("apply", steps, base))["error"]["code"] == "conflict"
        for action, wanted in (("undo", original), ("redo", after)):
            sent = call(body=recipe(action, base=sent["revision"]))
            assert sent["ok"] and len(sent["events"]) == 1
            assert call(body=recipe("query", checks, sent["revision"]))["results"] == wanted


def test_member_staged_assignment_and_failure_do_not_detach_the_tree(branch):
    doc, target, (root, floor, leaf), _ = branch
    expected, _ = graph(doc, target)
    assign_face = edit(target, assign(faces=[{"face": 0, "material": "Paint"}]), expected)
    probe = neighborhood(target, ("face", 0))
    lookups = [probe, watch(target), watch({"id": root.uid})]
    steps = [assign_face, *lookups]
    before = doc.revision, leaf.mesh, doc.history.state
    fail = apply(doc, [*steps, edit(target, split(0), expected)])
    assert fail["error"]["code"] == "conflict" and not fail["events"] and not fail["results"]
    assert (doc.revision, leaf.mesh, doc.history.state) == before
    assert not doc.history.undo_stack
    done = results(doc, steps)
    assert done[1]["attributes"] == {"faces": [{"face": 0, "material": "Paint"}]}
    for row in done[2:]:
        assert row["affected"]["materials"] == ["Paint"]
    assert results(doc, lookups, "query") == done[1:]
    assert doc.history.undo() and leaf.mesh is before[1]
    assert doc.history.redo() and results(doc, lookups, "query") == done[1:]


@pytest.mark.parametrize("index", [0, 1, 2])
@pytest.mark.parametrize("flag", ["locked", "hidden", "component"])
def test_member_rejects_protected_ancestors_and_shared_ownership(branch, index, flag):
    doc, target, chain, _ = branch
    change = height(doc, target)
    setattr(chain[index], flag, True)
    before = doc.revision, chain[-1].mesh
    rejected = apply(doc, [change])
    assert rejected["error"]["code"] == ("shared_geometry" if flag == "component" else "locked")
    assert not rejected["results"] and not rejected["events"]
    assert before == (doc.revision, chain[-1].mesh)


def test_member_dimension_preserves_the_full_chain_on_undo_and_reopen(branch, tmp_path):
    doc, target, chain, _ = branch
    menu(doc, op="dimension_add", a=[7, 3, 0], b=[7, 3, 1], at=[7, 2.5, .5])
    dim, = doc.scene.dimensions

    def check(d, nodes, value):
        assert d.value() == pytest.approx(value)
        for anchor in (d.anchor_a, d.anchor_b):
            assert anchor.chain == nodes and anchor.mesh is nodes[-1].mesh
            assert anchor.mesh.registers(anchor.vertex)

    check(dim, chain, 1)
    step = height(doc, target)
    results(doc, [step], "preview")
    check(dim, chain, 1)
    results(doc, [step])
    check(dim, chain, 2)
    assert doc.history.undo()
    check(dim, chain, 1)
    assert doc.history.redo()
    check(dim, chain, 2)
    saved = tmp_path / "dimension.fm"
    igz.save_scene(doc.scene, saved)
    back = Document(saved)
    try:
        root, = back.scene.groups
        level, = root.children
        check(back.scene.dimensions[0], (root, level, level.children[0]), 2)
    finally:
        back.close()


@pytest.mark.parametrize("action", ["apply", "undo", "redo"])
def test_nested_late_failure_restores_exact_dimension_and_mesh(branch, monkeypatch, action):
    doc, target, (_, _, leaf), _ = branch
    menu(doc, op="dimension_add", a=[7, 3, 0], b=[7, 3, 1], at=[7, 2.5, .5])
    dim, = doc.scene.dimensions
    changes = [height(doc, target)]
    if action != "apply":
        results(doc, changes)
        changes = []
    if action == "redo":
        assert doc.history.undo()

    def state():
        h = doc.history
        return (doc.revision, h.state, h.undo_stack[:], h.redo_stack[:],
                leaf.mesh, leaf.ext, dim.anchor_a, dim.anchor_b,
                dim._holds["a"][:], dim._holds["b"][:], dim.value())

    before, rebound = state(), doc.history._rebind_dimensions
    seen = []

    def stop():
        rebound()
        seen.append(dim.value())
        raise ValueError("Interrupted during nested rebind")

    with monkeypatch.context() as m:
        m.setattr(doc.history, "_rebind_dimensions", stop)
        failed = apply(doc, changes, action=action)
    assert not failed["ok"] and not failed["events"] and not failed["results"]
    assert seen[0] == (1 if action == "undo" else 2)
    assert state() == before
    assert apply(doc, changes, action=action)["ok"] and dim.value() == seen[0]


def test_parent_bounds_and_position_follow_multiple_member_steps(branch):
    doc, target, (root, _, _), source = branch
    cli, _ = binaries()
    find = {"op": "find_objects", "filter": {"bounds": {
        "min": [6000, 3500, 1500], "max": [6000, 3500, 1500], "relation": "contains"}}}
    first = height(doc, target)
    provisional = results(doc, [first], "preview")[0]["handle"]
    second = edit(target, split(0), provisional)
    shift = {"op": "translate", "target": {"id": root.uid}, "delta": [5000, 0, 0]}
    steps = [find, first, find, second, shift, find, *views(target)]
    expected = results(doc, steps, "preview")
    assert [expected[i]["total"] for i in (0, 2, 5)] == [0, 1, 0]
    assert expected[6]["geometry"]["bounds"] == [[10, 3, 0], [12, 4, 2]]
    assert execute_cli([cli, "run", "--open", source], recipe("preview", steps))["results"] == expected
    assert results(doc, steps) == expected
    assert results(doc, views(target), "query") == expected[6:]
    assert doc.history.undo() and results(doc, [find], "query") == [expected[0]]
    assert doc.history.redo() and results(doc, views(target), "query") == expected[6:]


@pytest.mark.parametrize("bad", ["layer", "ambiguous", "metadata", "alias", "stale", "absent", "root"])
def test_member_guard_rejects_bad_references_and_side_door_writes(branch, bad):
    from core.layers import Layer

    doc, target, (root, floor, leaf), _ = branch
    step = height(doc, target)
    if bad == "layer":
        doc.scene.layers.append(Layer("Locked", locked=True))
        floor.layer = "Locked"
    elif bad == "ambiguous":
        doc.scene.groups.append(Group(uid=leaf.uid))
    elif bad == "metadata":
        floor.ext = {"asset": {"owner": "unknown"}}
    elif bad == "alias":
        doc.scene.groups.append(Group(mesh=leaf.mesh))
    elif bad == "stale":
        step["expected"]["path"] = [root.uid, leaf.uid]
    elif bad == "absent":
        step.pop("expected")
    else:
        step["target"] = {"id": leaf.uid}
    before = doc.revision, leaf.mesh, doc.history.state
    result = apply(doc, [BOX, step])
    assert not result["ok"] and not result["events"] and not result["results"]
    assert result["error"]["step"] == 1
    assert (doc.revision, leaf.mesh, doc.history.state) == before


@pytest.mark.parametrize("bound", [False, True])
def test_public_wasm_algorithm_rechecks_nested_scope_and_writes_one_revision(
        request, document, tmp_path, bound):
    results(document, [FACE, FACE])
    leaf, other = document.scene.groups
    other.locked = True
    root = Group(name="Patch")
    root.component = False
    root.adopt([leaf, other])
    document.scene.groups[:] = [root]
    selected = [{"root_id": root.uid, "path": [g.uid]} for g in root.children]
    source = tmp_path / "source.fm"
    igz.save_scene(document.scene, source)
    flags, env = bound_flags(request, bound, source=source)
    with connect(*flags, env=env) as call:
        query = recipe("query", [meshes(*selected)])
        before = call(body=query)
        base = before["revision"]
        # Keep the complete nested address even with the compact default. The
        # public Inspector output can feed a second command without a mesh export.
        inspection = {"action": "query", "arguments": {"targets": selected}}
        result = call(INSPECT, inspection)
        assert result["ok"] and result["plugin"]["source_revision"] == base
        handles = [row["handle"] for row in result["plugin"]["data"]["instances"]]
        assert handles == [row["handle"] for row in before["results"][0]["instances"]]
        diag = call(ALIGN, align(handles, base=base))
        assert diag["ok"] and not diag["events"] and diag["revision"] == base
        patches = diag["plugin"]["data"]["patches"]
        assert [row["path"] for row in patches] == [h["path"] for h in handles]
        assert all(row["reverse"] == [1] for row in patches)
        rejected = call(ALIGN, align(handles, "apply", base))
        assert rejected["error"]["code"] == "locked" and not rejected["events"]
        assert call(body=query) == before
        proposal = call(ALIGN, align(handles[:1], "preview", base))
        assert proposal["ok"] and not proposal["events"] and call(body=query) == before
        done = call(ALIGN, align(handles[:1], "apply", base))
        assert done["ok"] and done["results"] == proposal["results"]
        assert done["events"][0]["changes"]["updated"] == [root.uid]
        after = call(body=query)
        changed, untouched = [row["handle"] for row in after["results"][0]["instances"]]
        assert untouched == handles[1] and changed != handles[0]
        fresh = call(INSPECT, inspection)["plugin"]
        assert fresh["source_revision"] == done["revision"]
        assert [item["handle"] for item in fresh["data"]["instances"]] == [changed, untouched]
        assert call(ALIGN, align([changed]))["plugin"]["data"]["patches"][0]["reverse"] == []
        assert call(ALIGN, align(handles[:1], "apply", done["revision"]))["error"]["code"] == "conflict"
        undo = call(body=recipe("undo", base=done["revision"]))
        assert undo["ok"] and call(body=query)["results"] == before["results"]
        assert call(INSPECT, inspection)["plugin"]["data"] == result["plugin"]["data"]
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert redo["ok"] and call(body=query)["results"] == after["results"]
        assert call(INSPECT, inspection)["plugin"]["data"] == fresh["data"]
    if not bound:
        cli, _ = binaries()
        preview = execute_cli([cli, "run", "--open", source, "--plugin", guest(), "--command", ALIGN],
                              align(handles[:1], "preview"))
        assert preview["results"] == done["results"]
