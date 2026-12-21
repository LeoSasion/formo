# SPDX-License-Identifier: GPL-3.0-or-later
"""Definition-local sparse stamps, tracked through live and native transactions."""
import json

import pytest

from core import lazy_mesh
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_attribute_plugin import ATTRS, SETUP, properties
from tests.test_formo_model_build_mesh import NONMANIFOLD, PANEL, SPLIT, WIRE
from tests.test_formo_model_color import edit as recolor
from tests.test_formo_model_component_topology import PRIVATE, change, definition
from tests.test_formo_model_dependencies import watch
from tests.test_formo_model_edit_topology import (
    DIAGONAL, edit, graph, matches, resolve, results, split,
)
from tests.test_formo_model_linework import SQUARE
from tests.test_formo_model_topology import meshes

SHEET = {"points": SQUARE[:-1], "faces": [[[0, 1, 2, 3]]]}
REF = {"ref": "panel"}
PALETTE = SETUP[:4]


def read(*targets):
    return dict(meshes(*targets), with_attributes=True)


def assign(**rows):
    return {"kind": "set_attributes", "attributes": rows}


def test_scoped_properties_keep_flags_and_original_indices_after_reopen(document, tmp_path):
    steps = [*SETUP[:5], {"op": "build_mesh", "mesh": WIRE},
             {"op": "build_mesh", "mesh": NONMANIFOLD},
             {"op": "cylinder", "segments": 16, "radius": 500, "height": 1500}]
    results(document, steps)
    groups = document.scene.groups
    targets = [{"id": group.uid} for group in groups]
    query = {"op": "read_mesh_attributes", "targets": targets}
    old, compact = results(document, [read(*targets), query], "query")
    assert compact == properties(old)
    panel, wire, nonmanifold, cylinder = compact["definitions"]
    assert panel["hidden"] == [0] and panel["attributes"] == ATTRS
    assert wire == dict(edge_count=4, face_count=0, hidden=[2], soft=[0], attributes={})
    assert nonmanifold["soft"] == [1] and nonmanifold["hidden"] == [0, 1]
    assert cylinder["curved"] and cylinder["soft"] and not cylinder["attributes"]
    disk = tmp_path / "flags.fm"
    igz.save_scene(document.scene, disk)
    cli, _ = binaries()
    assert execute_cli([cli, "run", "--open", disk], recipe("query", [query]))["results"] == [compact]
    before = compact["instances"][0]["handle"]
    edit_face = edit(targets[0], assign(faces=[{"face": 0, "hidden": True}]), before)
    steps = [query, edit_face, query, read(*targets)]
    dry = results(document, steps, "preview")
    assert dry[0] == compact and dry[2] == properties(dry[3])
    assert dry[2]["instances"][0]["handle"] == dry[1]["handle"] != before
    assert dry[2]["definitions"][0]["attributes"]["faces"] == [{"face": 0, "hidden": True}]
    bad = apply(document, [*steps, edit_face])
    assert bad["error"]["code"] == "conflict" and not bad["events"] and not bad["results"]
    assert results(document, [query], "query") == [compact]
    assert results(document, steps) == dry
    assert document.history.undo() and results(document, [query], "query") == [compact]
    assert document.history.redo() and results(document, [query], "query") == [dry[2]]


def neighborhood(target, *indices, **kw):
    return {"op": "adjacency", "target": target, "with_attributes": True,
            "elements": [{"kind": kind, "index": i} for kind, i in indices], **kw}


def test_bounded_attributes_on_loose_edge_hole_and_face_survive_fm(document, tmp_path):
    cli, _ = binaries()
    t = one(document, PANEL["mesh"])
    handle, _ = graph(document, t)
    steps = [neighborhood(t, ("edge", 0), expected=handle),
             neighborhood(t, ("face", 0), expected=handle),
             neighborhood(t, ("edge", 1), ("edge", 0), ("face", 0), expected=handle)]
    group, = document.scene.groups
    plan = lazy_mesh.plan_of(group.mesh)
    assert plan is not None
    initial = results(document, steps, "query")
    assert lazy_mesh.plan_of(group.mesh) is plan
    assert [r["attributes"] for r in initial] == [
        {"edges": ATTRS["edges"][:1]}, dict(ATTRS, edges=ATTRS["edges"][1:]), ATTRS]
    assert {u["ring"] for u in initial[1]["items"][0]["uses"]} == {0, 1}
    dest = tmp_path / "local.fm"
    igz.save_scene(document.scene, dest)
    assert execute_cli([cli, "run", "--open", dest], recipe("query", steps))["results"] == initial
    assert len(group.mesh.faces) == 1
    assert results(document, steps, "query") == initial
    clear = edit(t, assign(edges=[{"edge": 0}]), handle)
    updated = results(document, [clear, neighborhood(t, ("edge", 0))])
    assert updated[1]["attributes"] == {}
    assert updated[1]["handle"] == updated[0]["handle"]
    assert document.history.undo() and results(document, steps, "query") == initial
    assert document.history.redo()
    assert results(document, [neighborhood(t, ("edge", 0))], "query") == updated[1:]


def one(doc, mesh=SHEET, attrs=ATTRS):
    results(doc, [*PALETTE, dict(PANEL, mesh=mesh, attributes=attrs)])
    return {"id": doc.scene.groups[0].uid}


@pytest.mark.parametrize("bulk", [False, True])
def test_staged_dependencies_lazy_reads_and_fm_round_trip(document, tmp_path, monkeypatch, bulk):
    cli, _ = binaries()
    steps = [*SETUP[:5], read(REF), watch(REF), meshes(REF)]
    before = document.revision
    preview = results(document, steps, "preview")
    assert preview == execute_cli([cli, "run"], recipe("preview", steps))["results"]
    assert results(document, steps, "validate") == []
    assert document.revision == before and not document.history.undo_stack
    committed = results(document, steps)
    group, = document.scene.groups
    t = {"id": group.uid}
    checks = [read(t), watch(t), meshes(t)]
    expected = committed[-3:]
    assert expected[0]["attributes"] == [ATTRS] and "attributes" not in expected[2]
    assert expected[1]["affected"]["materials"] == sorted(["砂岩", "深蓝"])
    assert expected[1]["affected"]["layers"] == sorted(["Layer 0", "轮廓", "面板"])
    plan = lazy_mesh.plan_of(group.mesh)
    assert plan is not None
    assert results(document, checks, "query") == expected
    assert lazy_mesh.plan_of(group.mesh) is not None
    if bulk:
        monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
        monkeypatch.setattr(igz, "_BULK_MIN", 1)
    live, native = tmp_path / "live.fm", tmp_path / "native.fm"
    igz.save_scene(document.scene, live)
    cleared = assign(edges=[{"edge": 0}, {"edge": 1}], faces=[{"face": 0, "material": "砂岩"}])
    patch = [edit(t, cleared, graph(document, t)[0]), read(t), watch(t)]
    actual = results(document, patch)
    assert actual[-1]["affected"]["materials"] == ["砂岩"]
    assert actual[-1]["affected"]["layers"] == ["Layer 0"]
    assert actual[-2]["attributes"] == [{"faces": [{"face": 0, "material": "砂岩"}]}]
    assert document.history.undo() and results(document, checks, "query") == expected
    assert document.history.redo() and results(document, checks[:2], "query") == actual[1:]
    if not bulk:
        assert execute_cli([cli, "run", "--open", live], recipe("query", checks))["results"] == expected
        response = execute_cli([cli, "run", "--open", live, "--output", native], recipe("apply", patch))
        assert response["results"] == actual
    for path, wanted in [(live, expected[:2])] + ([] if bulk else [(native, actual[1:])]):
        doc = Document(path)
        try:
            assert results(doc, checks[:2], "query") == wanted
            mesh = doc.scene.groups[0].mesh
            assert len(mesh.faces[0].holes) == 1
            assert results(doc, checks[:2], "query") == wanted
        finally:
            doc.close()


def test_copy_on_split_and_merge_only_when_properties_agree(document):
    t = one(document)
    handle, initial = graph(document, t)
    replay = resolve(t, handle, ("face", 0), ("edge", 0))
    first = edit(t, DIAGONAL, handle)
    next_handle = results(document, [first], "preview")[0]["handle"]
    changes = [first, edit(t, split(0), next_handle), read(t), replay]
    actual = results(document, changes)
    split_table = {"edges": [*ATTRS["edges"], dict(ATTRS["edges"][0], edge=5)],
                   "faces": [*ATTRS["faces"], dict(ATTRS["faces"][0], face=1)]}
    assert actual[2]["attributes"] == [split_table]
    assert matches(actual[3]) == [("ambiguous", [0, 1]), ("ambiguous", [0, 5])]
    before = document.revision
    current = actual[1]["handle"]
    merge = edit(t, {"kind": "merge_faces", "edge": 4}, current)
    for op in [assign(edges=[{"edge": 4, "layer": "轮廓"}]),
               assign(faces=[{"face": 1, "material": "深蓝"}])]:
        step = edit(t, op, current)
        staged = results(document, [step], "preview")[0]["handle"]
        failed = apply(document, [step, dict(merge, expected=staged)])
        assert failed["error"]["code"] == "attribute_conflict" and not failed["events"]
        assert document.revision == before and results(document, [read(t)], "query") == actual[2:3]
    out = results(document, [merge, read(t), replay])
    assert out[1]["attributes"] == [dict(ATTRS, edges=[*ATTRS["edges"], dict(ATTRS["edges"][0], edge=4)])]
    assert matches(out[2])[0] == ("unique", [0])
    assert document.history.undo() and document.history.undo() and graph(document, t) == (handle, initial)
    assert document.history.redo() and document.history.redo()
    assert results(document, [read(t)], "query") == out[1:2]


@pytest.mark.parametrize("whole", [False, True])
def test_scoped_attribute_edit_over_shared_mirrored_mesh(document, whole):
    results(document, SETUP[:8])
    a, b = document.scene.groups
    ta, tb = {"id": a.uid}, {"id": b.uid}
    snapshot = [read(ta, tb), watch(ta), watch(tb)]
    original = results(document, snapshot, "query")
    assert a.mesh is b.mesh
    before = graph(document, tb)[0]
    update = assign(faces=[{"face": 0, "layer": "面板", "material": "深蓝", "hidden": True}])
    command = change(tb, update, before, definition(2) if whole else PRIVATE)
    dry = results(document, [command, *snapshot], "preview")
    actual = results(document, [command, *snapshot])
    assert actual == dry
    changed = dict(ATTRS, faces=update["attributes"]["faces"])
    assert actual[1]["attributes"] == ([changed] if whole else [ATTRS, changed])
    assert actual[2]["affected"]["materials"] == (["深蓝"] if whole else sorted(["砂岩", "深蓝"]))
    assert actual[3]["affected"]["materials"] == ["深蓝"]
    assert (a.mesh is b.mesh) == whole
    assert results(document, snapshot, "query") == actual[1:]
    assert document.history.undo() and a.mesh is b.mesh and results(document, snapshot, "query") == original
    assert document.history.redo() and results(document, snapshot, "query") == actual[1:]


@pytest.mark.parametrize("attrs,code", [
    ({"edges": [{"edge": 1, "material": "missing"}]}, "missing_material"),
    ({"faces": [{"face": 0, "layer": "missing"}]}, "missing_layer"),
    ({"faces": [{"face": 1, "hidden": True}]}, "attributes"),
    ({"edges": [{"edge": 0}, {"edge": 0}]}, "attributes"),
    ({"edges": [{"edge": 1}, {"edge": 0}]}, "attributes"),
    ({"faces": [{"face": 0, "back_material": "深蓝", "double_sided": True}]}, "attributes"),
    ({"faces": [{"face": 0, "protected": True}]}, "protected_mesh"),
    ({"faces": [{"face": 0, "texture": {"sw": 1, "sh": 1, "rot": 0}}]}, "protected_mesh"),
    (ATTRS, "unchanged"),
])
def test_invalid_attributes_rollback_earlier_edits(document, attrs, code):
    t = one(document)
    before = document.revision
    group = document.scene.groups[0]
    old, count = group.mesh, len(document.history.undo_stack)
    reply = apply(document, [recolor("深蓝"), edit(t, assign(**attrs), graph(document, t)[0])])
    assert reply["error"]["code"] == code and not reply["events"]
    assert before == document.revision and group.mesh is old and len(document.history.undo_stack) == count
    assert results(document, [read(t)], "query")[0]["attributes"] == [ATTRS]


@pytest.mark.parametrize("state", [{"visible": False}, {"locked": True}])
def test_clearing_or_adding_blocked_layer_in_batch_is_refused(document, state):
    t = one(document)
    for layer, update in [("面板", assign(faces=[{"face": 0}])),
                          ("新层", assign(edges=[{"edge": 0, "layer": "新层"}]))]:
        before = document.revision
        steps = [{"op": "define_layer", "name": "新层"},
                 {"op": "set_layer_state", "name": layer, **state}, edit(t, update, graph(document, t)[0])]
        result = apply(document, steps)
        assert result["error"]["code"] == "layer" and document.revision == before


@pytest.mark.parametrize("stage", ["apply", "undo", "redo"])
def test_reverse_and_front_recolor_rollback_and_retry(document, monkeypatch, stage):
    doc = document
    one(doc, SPLIT, dict(ATTRS, faces=ATTRS["faces"] + [{"face": 1, "back_material": "深蓝"}]))
    mesh = doc.scene.groups[0].mesh
    f, g = mesh.faces
    backs = [v.attrs["back"] for v in (f, g)]
    texture = {"path": "private.png", "rot": 1.2}
    backs[1]["texture"] = texture
    steps = [recolor("深蓝"), recolor("砂岩", [34, 55, 89])]
    if stage != "apply":
        results(doc, steps)
    if stage == "redo":
        assert apply(doc, [], action="undo")["ok"]
    before = doc.revision
    samples = [v.attrs["back"] for v in (f, g)]
    def verify():
        blue = doc.scene.materials["深蓝"].color
        assert tuple(mesh.edges[0].material["color"]) == blue
        assert tuple(f.attrs["color"]) == doc.scene.materials["砂岩"].color
        assert all(tuple(v.attrs["back"]["color"]) == blue for v in (f, g))
        assert g.attrs["back"]["texture"] is texture
    def attempt():
        return apply(doc, steps if stage == "apply" else [], action=stage)
    observed = []
    def reject():
        verify()
        observed.append(True)
        raise RuntimeError("fail after stamping")
    with monkeypatch.context() as mp:
        mp.setattr(doc.history, "_rebind_dimensions", reject)
        bad = attempt()
    assert observed and not bad["ok"] and not bad["events"] and doc.revision == before
    assert all(v.attrs["back"] is old for v, old in zip((f, g), samples))
    verify()
    assert attempt()["ok"]
    verify()
    if stage != "undo":
        assert apply(doc, [], action="undo")["ok"]
    assert all(v.attrs["back"] is old for v, old in zip((f, g), backs))


def test_texture_mapping_is_scoped_and_cannot_be_silently_overwritten(document):
    t = one(document)
    face = document.scene.groups[0].mesh.faces[0]
    uvw = [1, 0, 0, 2, 0, 1, 0, 3]
    face.attrs.update(texture={"path": "private.png", "sw": 2, "sh": 3, "rot": .5, "uvw": uvw},
                      ifc={"name": "private field"})
    face.attrs["back"]["texture"] = {"path": "private2.png", "sw": .5}
    row, compact = results(document, [read(t), {"op": "read_mesh_attributes", "targets": [t]}], "query")
    assert compact == properties(row)
    assert "private" not in json.dumps(row)
    assert row["attributes"][0]["faces"] == [dict(ATTRS["faces"][0], protected=True,
        texture={"sw": 2, "sh": 3, "rot": .5, "uvw": uvw}, back_texture={"sw": .5, "sh": 1, "rot": 0})]
    local, = results(document, [neighborhood(t, ("vertex", 0))], "query")
    assert local["attributes"]["faces"] == row["attributes"][0]["faces"]
    assert "private" not in json.dumps(local)
    assert apply(document, [edit(t, split(0), graph(document, t)[0])])["error"]["code"] == "protected_mesh"
    assert face.attrs["ifc"] == {"name": "private field"}


def test_nested_dependencies_and_indirect_back_material_changes(document, tmp_path):
    from tests.test_formo_model_dependencies import replay
    from tests.test_formo_model_place_assembly import single

    cli, _ = binaries()
    steps = [*SETUP[:6], single(REF), watch({"ref": "block"})]
    staged = results(document, steps)[-1]
    owner, root = document.scene.groups
    leaf = {"root_id": root.uid, "path": [root.children[1].uid, root.children[1].children[0].uid]}
    checks = [watch(leaf), watch({"id": root.uid}), read(leaf, {"id": owner.uid})]
    data = results(document, checks, "query")
    assert data[:2] == [staged, staged]
    assert staged["affected"]["materials"] == sorted(["深蓝", "砂岩"])
    assert staged["affected"]["layers"] == sorted(["Layer 0", "轮廓", "面板"])
    assert all(attrs == ATTRS for attrs in data[2]["attributes"])
    handle = data[2]["instances"][0]["handle"]
    local = neighborhood(leaf, ("edge", 1), expected=handle)
    near, = results(document, [local], "query")
    assert near["handle"] == handle
    assert near["attributes"] == dict(ATTRS, edges=ATTRS["edges"][1:])
    path = tmp_path / "nested.fm"
    igz.save_scene(document.scene, path)
    assert execute_cli([cli, "run", "--open", path], recipe("query", [local]))["results"] == [near]
    assert execute_cli([cli, "run", "--open", path], recipe("query", checks))["results"] == data
    old = document.revision
    batch = apply(document, [recolor("深蓝")])
    assert batch["ok"] and not batch["events"][0]["changes"]["updated"]
    for op in ("undo", "redo"):
        assert apply(document, [], action=op)["ok"]
    page, = results(document, [replay(old, staged["affected"])], "query")
    assert [e["action"] for e in page["items"]] == ["apply", "undo", "redo"]
    assert results(document, checks, "query") == data
