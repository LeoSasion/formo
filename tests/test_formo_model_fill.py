# SPDX-License-Identifier: GPL-3.0-or-later
"""Fill an existing wire graph without losing its owner, ordered edges or holes."""
import json
import random

import pytest

from core import lazy_mesh
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import _openings, apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_edges import read
from tests.test_formo_model_linework import EXAMPLES, SQUARE, WIRE, as_json, endpoints

STEPS = json.loads((EXAMPLES / "fill-profile.json").read_bytes())["steps"]
FRAME = STEPS[0]
LIFT = "formo.example.extrude_profiles"


def fill(t):
    return {"op": "fill_profile", "target": t}


def rows(t):
    return [read(t, offset=i) for i in (0, 100)] + [{"op": "inspect", "target": t}]


def raise_group(t):
    return [fill(t), {"op": "extrude", "height": 250, "target": t},
            {"op": "measure", "target": t}, {"op": "inspect", "target": t}]


def shuffled(spec, seed):
    rng = random.Random(seed)
    points, links = [], []
    for ring in [*spec.get("holes", []), spec["vertices"]]:
        first = len(points)
        points.extend([x, y, 0] for x, y in ring)
        for i in range(len(ring)):
            a, b = first + i, first + (i + 1) % len(ring)
            links.append([b, a] if rng.randrange(2) else [a, b])
    rng.shuffle(links)
    return {"op": "linework", "points": points, "edges": links}


def test_fill_profile_example_uses_one_history_slot_and_rejects_implicit_fill(document):
    cli, _ = binaries()
    doc = document
    before = doc.revision
    assert apply(doc, [FRAME, STEPS[3]])["error"]["code"] == "not_rectangle"
    assert apply(doc, STEPS, access=False)["error"]["code"] == "permission"
    dry = apply(doc, STEPS, action="preview", access=False)
    assert as_json(dry["results"]) == execute_cli([cli, "run"], recipe("preview", STEPS))["results"]
    assert doc.revision == before and not doc.scene.groups
    assert dry["results"][2]["topology"]["area_m2"] == 20
    assert dry["results"][4]["topology"]["volume_m3"] == pytest.approx(5)
    made = apply(doc, STEPS)
    uid, = made["events"][0]["changes"]["created"]
    assert not made["events"][0]["changes"]["updated"]
    group, = doc.scene.groups
    assert group.uid == uid and len(group.mesh.faces) == 11
    assert len(group.mesh.faces[0].hole_loops) == 1 and len(group.mesh.edges) == 27
    assert doc.history.undo() and not doc.scene.groups
    assert doc.history.redo() and doc.scene.groups == [group]


@pytest.mark.parametrize("many", [False, True])
def test_fill_existing_preserves_holes_reversed_endpoints_and_resources(document, tmp_path, many):
    cli, _ = binaries()
    doc = document
    seed = shuffled(_openings(8, 4)[0], 99) if many else FRAME
    make = [{"op": "define_layer", "name": "结构"}, {"op": "activate_layer", "name": "结构"},
            {"op": "define_material", "name": "铝", "rgb": [133, 149, 150]},
            dict(seed, **{"as": "g"}, origin=[400, 500, 1000]),
            {"op": "paint", "target": {"ref": "g"}, "material": "铝"},
            {"op": "rotate_z", "target": {"ref": "g"}, "degrees": 90}]
    uid, = apply(doc, make)["events"][0]["changes"]["created"]
    group, = doc.scene.groups
    doc.scene.select([group])
    before, paint = group.mesh, group.material
    t = {"id": uid}
    query = rows(t)
    initial = as_json(apply(doc, query, action="query")["results"])
    assert initial[2]["topology"]["loose_edges"] == len(seed["edges"])
    src, saved, output = [tmp_path / (f + ".fm") for f in ("src", "native", "workbench")]
    igz.save_scene(doc.scene, src)
    batch = [fill(t), *query]
    preview = apply(doc, batch, action="preview", access=False)
    assert preview["ok"], preview.get("error")
    assert group.mesh is before and group.material is paint
    assert apply(doc, batch, action="validate", access=False)["ok"]
    result = apply(doc, batch)
    assert result["results"] == preview["results"]
    assert result["events"][0]["changes"]["updated"] == [uid]
    expected = as_json(result["results"][1:])
    mesh = group.mesh
    assert group.layer == "结构" and group.material == paint and doc.scene.selection == {group}
    assert (lazy_mesh.plan_of(mesh) is not None) is many
    assert as_json(apply(doc, query, action="query")["results"]) == expected
    assert expected[2]["topology"]["area_m2"] == pytest.approx(148 if many else 20)
    for line, face in zip(initial[:2], expected[:2], strict=True):
        for row in line["items"]:
            assert row["faces"] == 0
            row["faces"] = 1
        assert line == face
    other = execute_cli([cli, "run", "--open", src, "--output", saved], recipe("apply", batch))
    assert as_json(result["results"]) == other["results"]
    igz.save_scene(doc.scene, output)
    assert json.loads(saved.read_bytes()) == json.loads(output.read_bytes())
    for path in [output, saved]:
        opened = execute_cli([cli, "run", "--open", path], recipe("query", query))
        assert opened["results"] == expected
        back = Document(path)
        try:
            assert as_json(apply(back, query, action="query")["results"]) == expected
            assert len(back.scene.groups[0].mesh.faces[0].hole_loops) == (32 if many else 1)
            lifted = apply(back, raise_group(t)[1:])
            assert lifted["results"][-1]["topology"]["volume_m3"] == pytest.approx(37 if many else 5)
        finally:
            back.close()
    assert apply(doc, [], action="undo")["ok"] and group.mesh is before and group.material is paint
    assert apply(doc, [], action="redo")["ok"] and group.mesh is mesh
    assert endpoints(before) == endpoints(mesh)


def test_fill_many_cli_guest_rollback_and_replay_share_one_document(document, tmp_path):
    cli, guest = binaries()
    frames = [dict(FRAME, **{"as": f"g{i}"}, origin=[0, 0, i*1000]) for i in range(3)]
    doc = document
    ids = apply(doc, frames)["events"][0]["changes"]["created"]
    original = [g.mesh for g in doc.scene.groups]
    rev = doc.revision
    src, out = tmp_path / "wire.fm", tmp_path / "done.fm"
    igz.save_scene(doc.scene, src)
    steps = [step for uid in ids for step in raise_group({"id": uid})]
    for last in [fill({"id": ids[-1]}), fill({"id": "missing"})]:
        refused = apply(doc, steps + [last])
        assert not refused["ok"] and not refused["results"] and not refused["events"]
        assert doc.revision == rev and [g.mesh for g in doc.scene.groups] == original
    args = {"action": "apply", "arguments": {"ids": ids, "height_mm": 250, "fill_first": True}}
    other = execute_cli([cli, "run", "--open", src, "--output", out, "--plugin", guest,
                         "--command", LIFT], args)
    built = apply(doc, steps)
    assert as_json(built["results"]) == other["results"]
    assert built["events"][0]["changes"] == other["events"][0]["changes"]
    assert built["events"][0]["changes"]["updated"] == ids
    after = [g.mesh for g in doc.scene.groups]
    assert apply(doc, [], action="undo")["ok"] and [g.mesh for g in doc.scene.groups] == original
    assert apply(doc, [], action="redo")["ok"] and [g.mesh for g in doc.scene.groups] == after


@pytest.mark.parametrize("bad", ["open", "branch", "cross", "nonplanar", "disjoint", "shared",
                                 "soft", "hidden", "curve", "layer", "paint", "locked", "nested"])
def test_fill_rejects_ambiguous_or_decorated_graphs_without_changes(document, bad):
    from core.group import Group

    doc = document
    wire = dict(FRAME)
    code = "not_wire"
    if bad == "open":
        wire = {"op": "linework", "points": SQUARE[:-1]}
        code = "open_wire"
    if bad == "branch":
        wire = {"op": "linework", "points": SQUARE[:-1], "edges": [[0, 1], [1, 2], [1, 3]]}
        code = "open_wire"
    if bad == "cross":
        wire = {"op": "linework", "points": [SQUARE[i] for i in [0, 2, 1, 3, 0]]}
        code = "polygon"
    if bad == "nonplanar":
        wire = WIRE[0]
    if bad == "disjoint":
        wire = dict(FRAME, points=[*FRAME["points"][:5], *[[x+10000, y, z] for x,y,z in FRAME["points"][5:]]])
        code = "polygon"
    uid, = apply(doc, [wire])["events"][0]["changes"]["created"]
    t = {"id": uid}
    group, = doc.scene.groups
    if bad == "shared":
        assert apply(doc, [{"op": "make_component", "target": t}])["ok"]
        code = "shared_geometry"
    if bad in ("soft", "hidden", "curve", "layer", "paint"):
        attr, value = {"layer": ("layer", "extra"), "curve": ("curve", 5),
                       "paint": ("material", {"mat": "red"})}.get(bad, (bad, True))
        setattr(group.mesh.edges[0], attr, value)
    if bad == "nested":
        group.children.append(Group())
    if bad == "locked":
        group.locked = True
        code = "locked"
    state = doc.revision, doc.history.state, group.mesh
    initial_layers = list(doc.scene.layers)
    rejected = apply(doc, [{"op": "define_layer", "name": "new"}, fill(t)])
    assert not rejected["ok"] and rejected["error"]["code"] == code, rejected
    assert state == (doc.revision, doc.history.state, group.mesh)
    assert doc.scene.layers == initial_layers and not group.mesh.faces


@pytest.mark.parametrize("width,height", [(1, 1), (4, 3), (8, 4)])
def test_fill_scrambled_cycles_and_reverse_directions_keep_every_connection(document, width, height):
    # For each topology, reverse selected edges and permute hole and shell seeds.
    # The face can change winding. Every original edge has a directed identity.
    shape = _openings(width, height)[0]
    t = {"ref": "seed"}
    inspect = {"op": "inspect", "target": t}
    volume = ((2 * width + 2) * (2 * height + 2) - width * height) / 4
    before = document.revision
    for seed in range(32):
        frame = dict(shuffled(shape, seed), **{"as": "seed"})
        check = [read(t, 0), read(t, 100)]
        steps = [frame, *check, fill(t), *check, inspect, *raise_group(t)[1:]]
        made = apply(document, steps, action="preview", access=False)
        assert made["ok"], (seed, made.get("error"))
        data = made["results"]
        for original, changed in zip(data[1:3], data[4:6], strict=True):
            assert [dict(row, faces=1) for row in original["items"]] == changed["items"]
        assert data[6]["topology"]["boundary_edges"] == len(frame["edges"])
        assert data[6]["topology"]["area_m2"] == pytest.approx(volume * 4)
        assert data[-1]["topology"]["volume_m3"] == pytest.approx(volume)
    assert document.revision == before and not document.scene.groups


def test_fill_rollback_after_publishing_to_workbench_restores_all_mesh_references(document, monkeypatch):
    doc = document
    first = apply(doc, [dict(FRAME, **{"as": "a"}), dict(FRAME, **{"as": "b"})])
    ids = first["events"][0]["changes"]["created"]
    groups = list(doc.scene.groups)
    doc.scene.select([groups[1]])
    meshes = [g.mesh for g in groups]
    state = (doc.revision, doc.history.state, doc.scene.version)
    commands = [step for uid in ids for step in raise_group({"id": uid})]
    assert apply(doc, commands, action="preview")["ok"]
    published = []
    rebind = doc.history._rebind_dimensions

    def interrupted():
        rebind()
        published.append([g.mesh for g in groups])
        raise RuntimeError("injected during publication")

    with monkeypatch.context() as m:
        m.setattr(doc.history, "_rebind_dimensions", interrupted)
        failed = apply(doc, commands)
    assert failed["error"]["code"] == "commit"
    assert all(a is not b for a, b in zip(published[0], meshes, strict=True))
    assert (doc.revision, doc.history.state, doc.scene.version) == state
    assert doc.scene.groups == groups and doc.scene.selection == {groups[1]}
    assert [g.mesh for g in groups] == meshes
    assert not failed["results"] and not failed["events"]
    assert apply(doc, commands)["events"][0]["changes"]["updated"] == ids
