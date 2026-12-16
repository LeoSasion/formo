# SPDX-License-Identifier: GPL-3.0-or-later
"""Resize one definition, preserving stable references and the scope of each fork."""
import json

import pytest

from core import lazy_mesh
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import (_cylinder, _step, apply, binaries,
                                        document, execute_cli, recipe)  # noqa: F401
from tests.test_formo_model_edges import read as edges
from tests.test_formo_model_height import BOX, TAG, change, curves, fixture, inspect
from tests.test_formo_model_linework import EXAMPLES, as_json
from tests.test_formo_model_totals import GRID, check_reference, read, summary

TOOL = "formo.example.set_component_height"
EXAMPLE = json.loads((EXAMPLES / "component-height.json").read_bytes())["steps"]


def resize(target, expected=3, height=3250):
    return {"op": "set_component_height", "target": target, "expected": expected, "height": height}


def family(shape, decorate=True):
    root = {"ref": shape[0]["as"]}
    first, last = {"ref": "peer"}, {"ref": "end"}
    steps = [*shape, {"op": "make_component", "target": root},
             {"op": "define_layer", "name": "二层"}, {"op": "activate_layer", "name": "二层"},
             {"op": "place_instances", "target": root, "origins": [[10000, 0, 0], [0, 20000, 0]],
              "first_as": "peer", "last_as": "end"}]
    if decorate:
        steps += [{"op": "define_material", "name": "砖红", "rgb": [188, 73, 52]},
                  {"op": "paint", "target": first, "material": "砖红"},
                  {"op": "rotate", "target": first, "axis": "y", "degrees": 90},
                  {"op": "mirror", "target": last, "axis": "x"},
                  {"op": "rename", "target": last, "name": "镜像"}]
    return steps


def members(doc, shape=None):
    ready = apply(doc, family(shape or [_cylinder()]))
    assert ready["ok"], ready.get("error")
    return ready["events"][0]["changes"]["created"]


@pytest.mark.parametrize("kind", ["box", "slab", "gallery", "12", "256", "768", "2048"])
def test_component_height_preserves_references_rings_metadata_and_file(kind, document, tmp_path):
    cli, wall = binaries()
    doc = document
    ids = members(doc, fixture(kind))
    a, b, c = groups = list(doc.scene.groups)
    doc.scene.select([b])
    before = [(g.name, g.xform, g.material, g.layer) for g in groups]
    old_mesh = a.mesh
    tags = [g.ext for g in groups]
    assert b.mesh is c.mesh is old_mesh
    roles = curves(old_mesh)
    refs = [{"id": uid} for uid in ids]
    select = summary(refs)
    source, live, native = [tmp_path / f"{k}.fm" for k in ("source", "live", "native")]
    igz.save_scene(doc.scene, source)
    # Use a sibling to address its family, including a different layer.
    edit = resize(refs[1])
    checks = [select, *inspect(refs[1]), edges(refs[2], 0, 12)]
    if kind.isdigit():
        checks.append(_step(refs[2], "analytic_cylinder"))
    steps = [select, edit, *checks]
    rev = doc.revision
    dry = apply(doc, steps, action="preview", access=False)
    assert dry["ok"], dry.get("error")
    assert not dry["events"] and apply(doc, steps, action="validate", access=False)["ok"]
    assert apply(doc, steps, access=False)["error"]["code"] == "permission"
    assert apply(doc, steps, action="query")["error"]["code"] == "read_only"
    assert apply(doc, [change(refs[1])])["error"]["code"] == "shared_geometry"
    assert doc.revision == rev and all(g.mesh is old_mesh for g in groups)
    result = apply(doc, steps)
    assert result["ok"] and result["results"] == dry["results"], result.get("error")
    assert result["events"][0]["changes"]["updated"] == ids
    initial, changed, *actual = as_json(result["results"])
    assert changed == {"kind": "edited", "count": 3, "first_id": ids[0], "last_id": ids[2]}
    assert read(doc, checks) == actual
    assert actual[0] == check_reference(doc, ids, 1)
    old_height = 250 if kind in {"slab", "gallery"} else 2000
    assert actual[0]["volume_m3"] == pytest.approx(initial["volume_m3"] * 3250 / old_height)
    assert a.mesh is b.mesh is c.mesh and a.mesh is not old_mesh and roles == curves(a.mesh)
    assert doc.scene.selection == {b} and doc.scene.groups == groups
    for i, (g, (name, pose, paint, layer)) in enumerate(zip(groups, before, strict=True)):
        assert g.uid == ids[i] and g.name == name and g.layer == layer
        assert g.material is paint and g.xform is pose and g.is_component()
        if kind.isdigit():
            assert g.ext[TAG] == dict(tags[i][TAG], height=3.25)
    if kind.isdigit():
        assert len({id(g.ext[TAG]) for g in groups}) == 3
    after = a.mesh, [g.ext for g in groups]
    igz.save_scene(doc.scene, live)
    args = {"action": "apply", "arguments": {"source_id": ids[1], "expected": 3, "height_mm": 3250}}
    guest = execute_cli([cli, "run", "--open", source, "--output", native,
                         "--plugin", wall, "--command", TOOL], args)
    assert guest["results"] == [changed] and guest["events"][0]["changes"]["updated"] == ids
    assert json.loads(live.read_bytes()) == json.loads(native.read_bytes())
    assert execute_cli([cli, "run", "--open", live], recipe("query", checks))["results"] == actual
    other = Document(native)
    try:
        assert read(other, checks) == actual
        moved = apply(other, [resize(refs[2], height=old_height), select])
        assert moved["ok"] and as_json(moved["results"][1]) == initial
    finally:
        other.close()
    assert doc.history.undo() and all(g.mesh is old_mesh and g.ext is tags[i] for i, g in enumerate(groups))
    assert doc.history.redo() and all(g.mesh is after[0] and g.ext is after[1][i] for i, g in enumerate(groups))


@pytest.mark.parametrize("created", [True, False])
@pytest.mark.parametrize("split_root_first", [True, False])
def test_same_recipe_can_split_before_and_after_resizing(document, tmp_path, created, split_root_first):
    cli, _ = binaries()
    doc = document
    init = family([_cylinder(768)], decorate=False)
    if created:
        steps = init.copy()
        refs = [{"ref": name} for name in ("round", "peer", "end")]
    else:
        ids = apply(doc, init)["events"][0]["changes"]["created"]
        refs = [{"id": uid} for uid in ids]
        steps = []
    a, b, c = refs if split_root_first else refs[::-1]
    select = summary(refs)
    steps += [{"op": "make_unique", "target": a}, resize(a, 1, 1000), select,
              resize(c, 2, 4000), select, {"op": "make_unique", "target": c},
              resize(b, 1, 2500), select, *inspect(c), edges(c, 0, 4),
              {"op": "instance", "target": c, "origin": [7000, 0, 0], "as": "later"},
              summary([c, {"ref": "later"}])]
    result = apply(doc, steps)
    assert result["ok"], result.get("error")
    quantities = [x for x in result["results"] if x["kind"] == "summary"]
    assert [q["sources"] for q in quantities] == [2, 2, 3, 1]
    unit = quantities[0]["volume_m3"] / 5
    assert [q["volume_m3"] for q in quantities] == pytest.approx([5*unit, 9*unit, 7.5*unit, 8*unit])
    groups = list(doc.scene.groups)
    x, y, z = groups[:3] if split_root_first else groups[:3][::-1]
    assert len({g.mesh for g in groups}) == 3 and z.mesh is groups[3].mesh
    assert [g.ext[TAG]["height"] for g in (x, y, z, groups[3])] == [1, 2.5, 4, 4]
    assert check_reference(doc, [g.uid for g in groups[:3]], 3) == as_json(quantities[2])
    t = {"id": z.uid}
    assert read(doc, [*inspect(t), edges(t, 0, 4)]) == as_json(result["results"][-5:-2])
    path = tmp_path / "forks.fm"
    igz.save_scene(doc.scene, path)
    request = recipe("query", [summary([{"id": g.uid} for g in groups])])
    assert execute_cli([cli, "run", "--open", path], request)["results"] == read(doc, request["steps"])
    assert doc.history.undo()
    assert not doc.scene.groups if created else len({g.mesh for g in doc.scene.groups}) == 1
    assert doc.history.redo() and doc.scene.groups == groups and z.mesh is groups[3].mesh


@pytest.mark.parametrize("issue, code", [
    ("peer", "locked"), ("layer", "locked"), ("kept", "definition_conflict"),
    ("nested", "definition_conflict"), ("unlisted", "definition_conflict"),
    ("different_tag", "definition_conflict"), ("stale", "not_prism"),
    ("edge", "not_prism"), ("face", "not_prism"), ("count", "count_mismatch"),
    ("zero", "limit"), ("too_many", "limit"),
])
def test_incomplete_or_locked_definition_rolls_back_previous_writes(document, issue, code):
    from core.group import Group

    doc = document
    ids = members(doc, [_cylinder(12)])
    a, b, c = doc.scene.groups
    before = [g.ext for g in doc.scene.groups]
    previous = a.mesh
    rev = doc.revision, doc.history.state
    start = [{"op": "define_layer", "name": "临时"},
             {"op": "translate", "target": {"id": a.uid}, "delta": [100, 0, 0]}]
    n = 3
    if issue == "peer":
        c.locked = True
    if issue == "layer":
        start.append({"op": "set_layer_state", "name": "二层", "locked": True})
    if issue == "kept":
        doc.scene.kept_components.append(Group(mesh=a.mesh))
    if issue == "nested":
        outer = Group()
        outer.adopt([Group(mesh=a.mesh)])
        doc.scene.groups.append(outer)
    if issue == "unlisted":
        doc.scene.groups.append(Group(mesh=a.mesh))
    if issue == "different_tag":
        c.ext[TAG]["height"] += 1
        n = 2
    if issue == "stale":
        for g in doc.scene.groups:
            g.ext[TAG]["height"] += 1
    if issue == "edge":
        b.mesh.edges[1].material = {"mat": "砖红"}
    if issue == "face":
        c.mesh.faces[0].attrs["mat"] = "砖红"
    if issue == "count":
        n = 2
    if issue == "zero":
        n = 0
    if issue == "too_many":
        n = 8193
    for action in ("validate", "preview", "apply"):
        aborted = apply(doc, [*start, resize({"id": ids[0]}, n)], action=action)
        assert not aborted["ok"] and not aborted["events"] and not aborted["results"]
        error = aborted["error"]
        assert (error["code"], error["step"]) == (code, len(start)), error
        if issue in {"peer", "layer"}:
            assert error["item"] == (2 if issue == "peer" else 1)
        assert rev == (doc.revision, doc.history.state)
        assert a.mesh is b.mesh is c.mesh is previous and not doc.scene.layer("二层").locked
        assert all(g.ext is before[i] for i, g in enumerate((a, b, c)))
        assert doc.scene.layer("临时") is None


def test_injected_publication_failure_preserves_both_meshes_and_redo(document, monkeypatch):
    doc = document
    ids = members(doc)
    groups = doc.scene.groups
    first = {"id": ids[0]}
    before = groups[0].mesh, [g.ext for g in groups]
    assert apply(doc, [resize(first)])["ok"]
    after = groups[0].mesh, [g.ext for g in groups]
    assert doc.history.undo()
    rev = doc.revision
    seen = []
    rebind = doc.history._rebind_dimensions

    def interrupt():
        rebind()
        seen.append([g.ext[TAG]["height"] for g in groups])
        raise ValueError("Fail after replacement")

    with monkeypatch.context() as patch:
        patch.setattr(doc.history, "_rebind_dimensions", interrupt)
        response = apply(doc, [resize(first, height=4500)])
        assert response["error"]["code"] == "commit"
        assert not response["events"] and not response["results"]
    assert seen[0] == [4.5] * 3 and doc.revision == rev
    assert all(g.mesh is before[0] and g.ext is before[1][i] for i, g in enumerate(groups))
    assert doc.history.redo()
    assert all(g.mesh is after[0] and g.ext is after[1][i] for i, g in enumerate(groups))


def test_staged_family_keeps_one_mesh_per_current_definition(document):
    doc = document
    cli, _ = binaries()
    dry = apply(doc, EXAMPLE, action="preview", access=False)
    assert dry["ok"], dry.get("error")
    assert as_json(dry["results"]) == execute_cli(
        [cli, "run"], recipe("preview", EXAMPLE))["results"]
    result = apply(doc, EXAMPLE)
    ids = result["events"][0]["changes"]["created"]
    a, b, c = doc.scene.groups
    assert a.mesh is b.mesh and c.mesh is not a.mesh
    assert [g.ext[TAG]["height"] for g in (a, b, c)] == [3.25, 3.25, 4]
    assert check_reference(doc, ids, 2) == as_json(result["results"][-1])
    assert doc.history.undo() and not doc.scene.groups
    assert doc.history.redo() and c.mesh is not a.mesh


def test_definition_change_reaches_every_member_in_a_large_array(document):
    doc = document
    ids = apply(doc, GRID)["events"][0]["changes"]["created"]
    root = {"id": ids[0]}
    counts = summary({"filter": {"instances_of": root}, "expected": 5001})
    old = doc.scene.groups[0].mesh
    old_plan = lazy_mesh.plan_of(old)
    assert old_plan is not None
    step = resize({"id": ids[-1]}, 5001, 3500)
    result = apply(doc, [step, counts])
    assert result["ok"], result.get("error")
    assert result["events"][0]["changes"]["updated"] == ids
    assert read(doc, [counts]) == as_json(result["results"][1:])
    new = doc.scene.groups[0].mesh
    assert new is not old and lazy_mesh.plan_of(new) is not None
    assert all(g.mesh is new and g.ext[TAG]["height"] == 3.5 for g in doc.scene.groups)
    assert len({id(g.ext[TAG]) for g in doc.scene.groups}) == 5001
    assert doc.history.undo() and all(g.mesh is old for g in doc.scene.groups)
    assert apply(doc, [step, step])["error"]["code"] == "limit"
    assert doc.history.redo() and all(g.mesh is new for g in doc.scene.groups)


def test_promotion_from_independent_solid_and_family_height_share_one_step(document):
    doc = document
    uid, = apply(doc, [BOX])["events"][0]["changes"]["created"]
    root = {"id": uid}
    original = doc.scene.groups[0].mesh
    assert apply(doc, [resize(root, 1)])["error"]["code"] == "not_component"
    steps = [change(root, 3000), {"op": "make_component", "target": root},
             {"op": "instance", "target": root, "as": "new", "origin": [0, 0, 5000]},
             resize({"ref": "new"}, 2, 4000), {"op": "make_unique", "target": root},
             resize(root, 1, 1500), summary([root, {"ref": "new"}])]
    result = apply(doc, steps)
    assert result["ok"], result.get("error")
    other, = result["events"][0]["changes"]["created"]
    q = check_reference(doc, [uid, other], 2)
    assert q == as_json(result["results"][-1])
    assert q["volume_m3"] == pytest.approx(1.2 * .5 * 5.5)
    assert doc.history.undo() and doc.scene.groups[0].mesh is original and len(doc.scene.groups) == 1
    assert not doc.scene.groups[0].is_component()
