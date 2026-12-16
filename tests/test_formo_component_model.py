# SPDX-License-Identifier: GPL-3.0-or-later
"""An existing group keeps its identity and its data when promoted to a component."""
import json
import subprocess

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D

from core import lazy_mesh
from core.group import Group
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_workbench import request_workbench  # noqa: F401
from tests.test_formo_model_api import (
    _check_cylinder, _courtyard, _cylinder, _openings, _turn, apply, binaries, document,  # noqa: F401
    execute_cli, recipe,
)


def place(uid, *, independent=False):
    target = {"id": uid}
    steps = [{"op": "make_component", "target": target},
             {"op": "instance", "target": target, "origin": [14000, 0, 0], "as": "copy"}]
    if independent:
        steps.append({"op": "make_unique", "target": {"ref": "copy"}})
    return steps


@pytest.mark.parametrize("classic", [True, False])
def test_promotion_keeps_free_geometry_and_survives_callback_failures(document, classic, monkeypatch):
    doc = document
    assert apply(doc, [_courtyard()[0]])["ok"]
    a, = doc.scene.groups
    if classic:
        a.xform = None
        a.component = True  # default on a classic Group, ignored until it has a matrix
    else:
        a.xform.translate(0, 7, 3)
        a.xform.rotate(90, 0., 0., 1.)
    assert not a.is_component()
    mesh, pose = a.mesh, a.xform
    edge = mesh.add_edge(QVector3D(0, 0, 1), QVector3D(2, 0, 1))
    edge.material = {"color": (0.2, 0.1, 0.4)}
    mesh.faces[0].attrs["back"] = {"color": (0.5, 0.7, 0.4)}
    graph = mesh.capture_state()
    doc.scene.select([a])
    t = {"id": a.uid}
    measure = {"op": "measure", "target": t}
    first, = apply(doc, [measure], action="query")["results"]
    steps = [*place(a.uid), measure, {"op": "find_objects", "filter": {"instances_of": t}}]
    rev = doc.revision
    undo = doc.history.undo_stack[:]
    assert apply(doc, steps, action="validate", access=False)["ok"]
    dry = apply(doc, steps, action="preview", access=False)
    assert dry["ok"] and dry["results"][2] == first
    assert apply(doc, steps, access=False)["error"]["code"] == "permission"
    failure = apply(doc, [*steps, steps[0]])
    assert failure["error"]["code"] == "already_component" and not failure["results"]
    assert not a.is_component() and a.xform is pose and a.component is classic
    assert doc.history.undo_stack == undo and doc.revision == rev

    def fail():
        raise ValueError("rebind failed")

    def interrupted(action):
        before = (doc.revision, doc.history.state, doc.scene.version, list(doc.scene.groups),
                  list(doc.history.undo_stack), list(doc.history.redo_stack), doc.scene.selection.copy(),
                  a.component, a.xform)
        with monkeypatch.context() as m:
            m.setattr(doc.history, "_rebind_dimensions", fail)
            assert not apply(doc, steps if action == "apply" else [], action=action)["ok"]
        assert before == (doc.revision, doc.history.state, doc.scene.version, doc.scene.groups,
                          doc.history.undo_stack, doc.history.redo_stack, doc.scene.selection, a.component, a.xform)
        assert a.mesh is mesh and mesh.capture_state() == graph

    interrupted("apply")
    good = apply(doc, steps)
    assert good["ok"], good.get("error")
    b = doc.scene.groups[1]
    changes = good["events"][0]["changes"]
    assert changes["updated"] == [a.uid] and changes["created"] == [b.uid]
    assert good["results"][2] == first and good["results"][3]["total"] == 2
    assert a.is_component() and b.is_component() and a.mesh is b.mesh is mesh
    assert (a.xform.isIdentity() if classic else a.xform is pose)
    assert b.mesh.edges[-1] is edge and b.mesh.capture_state() == graph
    interrupted("undo")
    assert apply(doc, [], action="undo")["ok"]
    assert doc.scene.groups == [a] and a.xform is pose and a.component is classic
    assert a.mesh is mesh and not a.is_component()
    interrupted("redo")
    assert apply(doc, [], action="redo")["ok"]
    assert doc.scene.groups == [a, b] and b.mesh is a.mesh is mesh and a.is_component()


@pytest.mark.parametrize("many", [True, False])
@pytest.mark.parametrize("split", ["owner", "copy", "none"])
def test_profile_edit_promotion_and_split_use_one_definition_per_family(document, tmp_path, many, split):
    doc = document
    shape = (_openings(8, 4) if many else _courtyard())[0]
    assert apply(doc, [{"op": "define_layer", "name": "楼板"}, {"op": "activate_layer", "name": "楼板"},
                       shape, {"op": "define_material", "name": "Clay", "rgb": [80, 68, 75]},
                       {"op": "paint", "material": "Clay", "target": {"ref": "floor"}}])["ok"]
    a, = doc.scene.groups
    before = a.mesh
    t, s = {"id": a.uid}, {"ref": "copy"}
    steps = [{"op": "extrude", "target": t, "height": 250}, _turn(t, 90), *place(a.uid),
             {"op": "instance", "target": s, "origin": [29000, 0, 0]}]
    if split != "none":
        steps.append({"op": "make_unique", "target": t if split == "owner" else s})
    steps.extend([{"op": "inspect", "target": s}, {"op": "find_objects", "filter": {"instances_of": s}}])
    assert apply(doc, steps, action="preview")["ok"]
    assert a.mesh is before and not a.is_component()
    r = apply(doc, steps)
    assert r["ok"], r.get("error")
    assert r["events"][0]["changes"]["updated"] == [a.uid]
    assert r["results"][-1]["total"] == {"none": 3, "owner": 2, "copy": 1}[split]
    volume = 37 if many else 9.25
    ids = [g.uid for g in doc.scene.groups]
    query = [{"op": "inspect", "target": {"id": uid}} for uid in ids]

    def check(host):
        x, y, z = host.scene.groups
        assert [g.uid for g in (x, y, z)] == ids
        assert all(g.is_component() and g.layer == "楼板" for g in (x, y, z))
        assert x.material["mat"] == "Clay" and y.material is z.material is None
        assert (x.mesh is y.mesh) == (split == "none")
        assert (x.mesh is z.mesh) == (split != "owner")
        assert (y.mesh is z.mesh) == (split != "copy")
        rows = apply(host, query, action="query")["results"]
        assert len(rows) == 3 and all(item["topology"]["volume_m3"] == pytest.approx(volume) for item in rows)

    check(doc)
    after = [g.mesh for g in doc.scene.groups]
    assert (lazy_mesh.plan_of(after[0]) is not None) == many
    assert apply(doc, [], action="undo")["ok"]
    assert doc.scene.groups == [a] and a.mesh is before and not a.is_component()
    assert apply(doc, [], action="redo")["ok"]
    assert [g.mesh for g in doc.scene.groups] == after
    check(doc)
    dest = tmp_path / "split.fm"
    igz.save_scene(doc.scene, dest)
    other = Document(dest)
    try:
        check(other)
    finally:
        other.close()


@pytest.mark.parametrize("case", [
    "layer", "locked", "hidden", "ifc", "source", "axes", "owner", "context", "child", "sibling",
    "nested", "kept", "loose", "tilted", "assembly", "metadata", "billboard", "text",
])
def test_unsupported_conversion_keeps_data_and_history(document, case):
    doc = document
    assert apply(doc, [{"op": "define_layer", "name": "A"}, {"op": "activate_layer", "name": "A"},
                       _courtyard()[0]])["ok"]
    g, = doc.scene.groups
    mesh = g.mesh
    if case == "layer":
        doc.scene.layer("A").locked = True
    elif case in ("hidden", "locked", "billboard"):
        setattr(g, case, True)
    elif case in ("owner", "context"):
        setattr(g, case, Group())
    elif case == "axes":
        g.axes = QMatrix4x4()
    elif case in ("ifc", "source", "metadata", "text"):
        setattr(g, {"metadata": "ext", "text": "text3d"}.get(case, case), {"custom": "data"})
    elif case == "tilted":
        g.xform.rotate(30, 1., 0., 0.)
    elif case == "loose":
        g.mesh = doc.scene.loose_mesh
    elif case in ("child", "assembly"):
        g.adopt([Group()])
        if case == "assembly":
            g.xform = None
    else:
        second = Group(mesh=mesh)
        second.hidden = True
        if case == "nested":
            parent = Group()
            parent.adopt([second])
            doc.scene.groups.append(parent)
        elif case == "kept":
            doc.scene.kept_components.append(second)
        else:
            doc.scene.groups.append(second)
    state = (doc.revision, doc.scene.groups[:], doc.history.undo_stack[:], g.component, g.xform, g.mesh)
    result = apply(doc, [{"op": "define_layer", "name": "B"}, *place(g.uid)])
    assert result["error"]["code"] == ("locked" if case in ("layer", "hidden", "locked") else "not_primitive")
    assert not result["events"] and not result["results"]
    assert doc.scene.layer("B") is None
    assert state == (doc.revision, doc.scene.groups, doc.history.undo_stack, g.component, g.xform, g.mesh)


@pytest.mark.parametrize("independent", [True, False])
def test_plugin_explicit_promotion_supports_reopen_and_has_a_step_budget(tmp_path, independent):
    cli, guest = binaries()
    src, out = tmp_path / "column.fm", tmp_path / "family.fm"
    start = execute_cli([cli, "run", "--output", src], recipe("apply", [_cylinder(96)]))
    uid, = start["events"][0]["changes"]["created"]
    original = src.read_bytes()
    args = [cli, "run", "--open", src, "--plugin", guest, "--command", "formo.example.place_instances"]
    params = {"source_id": uid, "origins_mm": [[3000, 0, 0]], "independent": independent}
    req = {"action": "apply", "arguments": params}

    def refused(code):
        run = subprocess.run(args, input=json.dumps(req).encode(), capture_output=True, timeout=10)
        assert run.returncode == 1 and json.loads(run.stdout)["error"]["code"] == code

    refused("not_component")
    params["promote"] = True
    r = execute_cli([*args, "--output", out], req)
    assert r["ok"] and r["events"][0]["changes"]["updated"] == [uid]
    doc = Document(out)
    try:
        a, b = doc.scene.groups
        assert a.uid == uid and a.is_component() and b.is_component()
        assert (a.mesh is b.mesh) != independent
        for g in (a, b):
            _check_cylinder(g, 96)
    finally:
        doc.close()
    limit = 127 if independent else 255
    params["origins_mm"] = [[0, 0, 0]] * limit
    assert execute_cli(args, req)["ok"]
    params["origins_mm"].append([0, 0, 0])
    refused("limit")
    assert src.read_bytes() == original


def test_component_menu_is_one_model_batch_and_one_revision(request_workbench):
    request = request_workbench
    flags = {"X-Formo-Client": "desktop"}
    init = request("/api/session?sync=1", {"kind": "new"}, **flags)
    route = "/api/session/" + init["session"]
    endpoint = route + "/model"
    source = request(endpoint, recipe("apply", [_courtyard()[0]], init["revision"]), **flags)
    uid, = source["events"][0]["changes"]["created"]
    base = source["revision"]
    snap = request(route + "/command?base=" + base,
                   {"op": "component_make", "ids": [uid], "name": "New slab"}, **flags)
    assert int(snap["revision"].rsplit("-", 1)[1]) == int(base.rsplit("-", 1)[1]) + 1
    target = {"id": uid}
    read = recipe("query", [{"op": "get", "target": target}])

    def current():
        return request(endpoint, read, **flags)["results"][0]["object"]

    item = current()
    assert item["prototype_id"] == uid and item["name"] == "New slab"
    assert request(endpoint, recipe("undo", base=base), **flags)["error"]["code"] == "conflict"
    undone = request(endpoint, recipe("undo", base=snap["revision"]), **flags)
    assert undone["events"][0]["changes"]["updated"] == [uid]
    assert current() == source["results"][0]["object"]
    redo = request(endpoint, recipe("redo", base=undone["revision"]), **flags)
    assert redo["ok"] and current() == item


def test_menu_component_conversion_has_scope_and_no_partial_success(document, monkeypatch):
    from scripts.workbench_model_api import ModelBatch

    doc = document
    assert apply(doc, [_courtyard()[0]])["ok"]
    g, = doc.scene.groups
    old_name, mesh, previous = g.name, g.mesh, g.xform
    selected = doc.scene.selection.copy()
    cmd = {"op": "component_make", "ids": [g.uid], "name": "Shelf"}

    def fail():
        raise ValueError("late rollback")

    checkpoint = doc.history.state
    with monkeypatch.context() as m:
        m.setattr(doc.history, "_rebind_dimensions", fail)
        with pytest.raises(ValueError, match="commit"):
            doc.command(cmd)
        assert not g.is_component() and g.xform is previous and g.name == old_name
        assert doc.history.state == checkpoint and doc.scene.selection == selected
    doc.command(cmd)
    assert g.mesh is mesh and g.is_component() and doc.scene.selection == {g}
    assert isinstance(doc.history.undo_stack[-1], ModelBatch)
    assert apply(doc, [], action="undo", owner="separate")["error"]["code"] == "history"
    doc.command({"op": "undo"})
    assert not g.is_component() and g.name == old_name and doc.history.state == checkpoint
    # Longer workbench names and assemblies have a separate, broader contract.
    for name in ("组" * 240, "Assembly"):
        if name == "Assembly":
            g.adopt([Group()])
        doc.command(dict(cmd, name=name))
        assert g.name == name and g.is_component() and g.mesh is mesh
        doc.command({"op": "undo"})
        assert g.name == old_name and not g.is_component() and g.mesh is mesh
