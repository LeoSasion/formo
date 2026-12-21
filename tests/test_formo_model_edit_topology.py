# SPDX-License-Identifier: GPL-3.0-or-later
"""Local graph edits with explicit, occurrence-scoped correspondence."""
from copy import deepcopy

import pytest

from core import layers, lazy_mesh
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import COLOR, apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_build_mesh import NONMANIFOLD, PANEL, SPLIT, TILTED, WIRE
from tests.test_formo_model_edges import read
from tests.test_formo_model_linework import SQUARE, as_json
from tests.test_formo_model_members import PAIR, tower  # noqa: F401
from tests.test_formo_model_topology import meshes


WALL = {"op": "rectangle", "as": "wall", "size": [4000, 2000]}
DIAGONAL = {"kind": "split_face", "face": 0, "vertices": [0, 2]}
COMBINE = {"kind": "merge_faces", "edge": 4}


def split(i, t=0.5):
    return {"kind": "split_edge", "edge": i, "parameter": t}


def move(*pairs):
    return {"kind": "move_vertices", "positions": [
        {"vertex": i, "point": point} for i, point in pairs]}


def edit(target, op, expected=None):
    data = {"op": "edit_topology", "target": target, "edit": op}
    if expected is not None:
        data["expected"] = expected
    return data


def resolve(target, handle, *pairs):
    return {"op": "resolve_elements", "target": target, "from": handle,
            "elements": [{"kind": kind, "index": i} for kind, i in pairs]}


def results(doc, steps, action="apply"):
    reply = apply(doc, steps, action=action, access=action == "apply")
    assert reply["ok"], reply.get("error")
    return as_json(reply["results"])


def graph(doc, target):
    row, = results(doc, [meshes(target)], "query")
    return row["instances"][0]["handle"], row["definitions"][0]


def matches(report):
    return [(item["state"], item["targets"]) for item in report["matches"]]


def test_snap_handle_tracks_staged_splits_rollback_and_history(document):
    made = apply(document, [{"op": "linework", "points": [[0, 0, 0], [1000, 0, 0]]}])
    target = {"id": made["events"][0]["changes"]["created"][0]}
    step = {"op": "snap_points", "targets": [target], "points": [[500, 0, 0]],
            "tolerance": 0, "with_handles": True}
    before, = results(document, [step], "query")
    handle, = before["targets"]
    hit, = before["items"]
    assert (hit["feature"], hit["edge"], hit["target"]) == ("midpoint", 0, 0)
    changes = [edit(target, split(hit["edge"], hit["parameter"]), handle), step]
    staged = results(document, changes, "preview")[-1]
    assert staged["items"][0]["feature"] == "vertex"
    assert staged["targets"][0]["stamp"] != handle["stamp"]
    rev = document.revision
    stale = apply(document, changes + [{"op": "adjacency", "target": target, "expected": handle,
                                      "elements": [{"kind": "edge", "index": 0}]}])
    assert stale["error"]["code"] == "stale" and not stale["events"] and not stale["results"]
    assert document.revision == rev and results(document, [step], "query") == [before]
    assert results(document, changes)[-1] == staged
    assert document.history.undo() and results(document, [step], "query") == [before]
    assert document.history.redo() and results(document, [step], "query") == [staged]


def test_face_lineage_roundtrip_undo_and_redo(document, tmp_path):
    cli, _ = binaries()
    document.scene.layers.append(layers.Layer("保留"))
    document.scene.active_layer = "保留"
    results(document, [WALL, *COLOR])
    group, = document.scene.groups
    target = {"id": group.uid}
    before, raw = graph(document, target)
    assert before["path"] == [group.uid]
    saved = group.mesh
    base, native, live = [tmp_path / f"{name}.fm" for name in ("original", "cli", "live")]
    igz.save_scene(document.scene, base)
    prior = resolve(target, before, ("face", 0), ("vertex", 3), ("edge", 0), ("face", 1))
    steps = [edit(target, DIAGONAL, before), prior, meshes(target), read(target)]
    preview = results(document, steps, "preview")
    assert len(document.history.undo_stack) == 1 and group.mesh is saved
    assert execute_cli([cli, "run", "--open", base], recipe("preview", steps))["results"] == preview
    direct = execute_cli([cli, "run", "--open", base, "--output", native], recipe("apply", steps))
    changed = results(document, steps)
    assert changed == preview == direct["results"]
    new = changed[0]["handle"]
    assert matches(changed[1]) == [("ambiguous", [0, 1]), ("unique", [3]),
                                   ("unique", [0]), ("stale", [])]
    assert new["stamp"] != before["stamp"] and new["owner"] == before["owner"]
    assert new == changed[1]["handle"] == changed[2]["instances"][0]["handle"]
    assert changed[3]["items"][4]["faces"] == 2
    assert group.layer == "保留" and group.material["mat"] == "砖红"
    assert len(document.history.undo_stack) == 2
    assert document.history.undo() and group.mesh is saved and not group.ext
    assert graph(document, target) == (before, raw)
    new_refs = resolve(target, new, ("face", 0), ("face", 1), ("edge", 4))
    assert matches(results(document, [new_refs], "query")[0]) == [("stale", [])]*3
    assert document.history.redo()
    assert graph(document, target)[0] == new
    igz.save_scene(document.scene, live)
    for path in (native, live):
        assert execute_cli([cli, "run", "--open", path], recipe("query", steps[1:]))["results"] == changed[1:]
        reopened = Document(path)
        try:
            assert results(reopened, steps[1:], "query") == changed[1:]
        finally:
            reopened.close()
    more = [edit(target, COMBINE, new), new_refs, prior, meshes(target)]
    merged = results(document, more)
    assert matches(merged[1]) == [("unique", [0]), ("unique", [0]), ("removed", [])]
    assert matches(merged[2])[0] == ("unique", [0])
    assert merged[3]["definitions"][0] == raw
    assert merged[0]["handle"]["stamp"] not in (before["stamp"], new["stamp"])
    assert len(document.history.undo_stack) == 3
    assert results(document, [new_refs, prior, meshes(target)], "query") == merged[1:]
    assert document.history.undo() and graph(document, target)[0] == new
    assert document.history.redo() and graph(document, target)[0] == merged[0]["handle"]


@pytest.mark.parametrize("mesh,edge,incidence", [
    (NONMANIFOLD, 1, 3), (PANEL["mesh"], 6, 1), (WIRE, 0, 0), (TILTED, 2, 1), (SPLIT, 2, 2),
])
def test_edge_split_updates_all_loops_and_reorders_vertices(document, tmp_path, mesh, edge, incidence):
    cli, _ = binaries()
    results(document, [dict(PANEL, mesh=mesh)])
    group, = document.scene.groups
    target = {"id": group.uid}
    old, raw = graph(document, target)
    plan = lazy_mesh.plan_of(group.mesh)
    ne = len(raw["edges"])
    steps = [edit(target, split(edge, 0.25), old),
             resolve(target, old, ("edge", edge), *(("vertex", i) for i in range(len(raw["points"])))),
             meshes(target), read(target)]
    dry = results(document, steps, "preview")
    assert lazy_mesh.plan_of(group.mesh) is plan
    data = results(document, steps)
    assert dry == data
    refs = matches(data[1])
    assert refs[0] == ("ambiguous", [edge, ne])
    new = data[2]["definitions"][0]
    assert len(new["points"]) == len(raw["points"])+1 and len(new["edges"]) == ne+1
    for p, (state, ids) in zip(raw["points"], refs[1:], strict=True):
        assert state == "unique" and new["points"][ids[0]] == p
    a, b = (raw["points"][i] for i in raw["edges"][edge])
    v = new["edges"][edge][1]
    assert new["edges"][ne][0] == v
    assert new["points"][v] == pytest.approx([x+(y-x)*0.25 for x, y in zip(a, b)])
    assert sum(v in ring for face in new["faces"] for ring in face) == incidence
    edges = data[3]["items"]
    assert edges[edge]["faces"] == edges[ne]["faces"] == incidence
    for key in ("soft", "hidden"):
        assert (ne in new.get(key, [])) == (edge in raw.get(key, []))
    assert results(document, steps[1:], "query") == data[1:]
    file = tmp_path / "split.fm"
    igz.save_scene(document.scene, file)
    assert execute_cli([cli, "run", "--open", file], recipe("query", steps[1:]))["results"] == data[1:]
    assert len(group.mesh.edges[edge].faces) == incidence
    assert results(document, steps[1:], "query") == data[1:]


def test_staged_edits_share_one_undo_slot_and_refresh_queries(document, tmp_path):
    cli, _ = binaries()
    ref = {"ref": "wall"}
    measure = {"op": "inspect", "target": ref}
    steps = [WALL, measure, edit(ref, DIAGONAL), measure, edit(ref, COMBINE),
             edit(ref, move((0, [0, -500, 0]), (1, [4000, -500, 0]))), measure, meshes(ref)]
    dry = results(document, steps, "preview")
    assert not document.scene.groups and not document.history.undo_stack
    assert execute_cli([cli, "run"], recipe("preview", steps))["results"] == dry
    data = results(document, steps)
    assert [data[i]["topology"]["area_m2"] for i in (1, 3, 6)] == pytest.approx([8, 8, 10])
    assert len(document.history.undo_stack) == 1
    group, = document.scene.groups
    assert len(group.ext["formo.topology.v1"]) == 3
    assert document.history.undo() and not document.scene.groups
    assert document.history.redo()
    target = {"id": group.uid}
    assert graph(document, target) == (data[5]["handle"], data[-1]["definitions"][0])
    native = tmp_path / "native.fm"
    direct = execute_cli([cli, "run", "--output", native], recipe("apply", steps))
    obj = direct["results"][-1]["instances"][0]
    check = [meshes({"id": obj["object"]["id"]})]
    assert execute_cli([cli, "run", "--open", native], recipe("query", check))["results"] == direct["results"][-1:]


def test_hole_partition_and_reunion_stay_on_the_same_side(document):
    ref = {"ref": "panel"}
    hole = [[125, 600, 0], [125, 800, 0], [250, 800, 0], [250, 600, 0]]
    mesh = {"points": SQUARE[:-1]+hole, "faces": [[[0, 1, 2, 3], [4, 5, 6, 7]]]}
    steps = [dict(PANEL, mesh=mesh), edit(ref, DIAGONAL), meshes(ref),
             edit(ref, {"kind": "merge_faces", "edge": 8}), meshes(ref)]
    rows = results(document, steps)
    first, final = [rows[i]["definitions"][0] for i in (2, 4)]
    assert [len(r) for r in first["faces"]] == [1, 2]
    assert first["faces"][1][1] == mesh["faces"][0][1]
    assert final["faces"] == mesh["faces"]
    uid = document.scene.groups[0].uid
    t = {"id": uid}
    wrong = dict(DIAGONAL, vertices=[1, 3])
    failed = apply(document, [edit(t, wrong, rows[3]["handle"])])
    assert not failed["ok"] and failed["error"]["code"] == "diagonal"
    assert graph(document, t)[1] == final


@pytest.mark.parametrize("bad,code", [
    (split(0, 0), "parameter"), (split(0, 1), "parameter"), (split(15), "edge"),
    (split(0, 1e-10), "size"), (dict(DIAGONAL, vertices=[0, 3]), "diagonal"),
    (dict(DIAGONAL, vertices=[0, 12]), "diagonal"),
    (dict(COMBINE, edge=0), "seam"), (dict(DIAGONAL, face=8), "face"),
    (move((1, [0, 0, 0])), "size"), (move((0, [0, 0, 0])), "unchanged"),
    (move((0, [0, 0, 1])), "non_planar"), (move(), "vertex"),
    (move((1, [100, 0, 0]), (1, [900, 0, 0])), "vertex"),
])
def test_reject_invalid_geometry_before_publishing_any_step(document, bad, code):
    results(document, [WALL])
    group, = document.scene.groups
    t = {"id": group.uid}
    expected, original = graph(document, t)
    revision, history = document.revision, document.history.state
    keep = group.mesh
    fail = apply(document, [dict(WALL, name="uncommitted"), edit(t, bad, expected)])
    assert not fail["ok"] and fail["error"]["code"] == code, fail.get("error")
    assert fail["error"]["step"] == 1 and not fail["events"] and not fail["results"]
    assert document.scene.groups == [group] and group.mesh is keep
    assert document.revision == revision and document.history.state == history
    assert graph(document, t) == (expected, original)


def test_expected_mesh_document_and_shared_definition_guards(document):
    results(document, [WALL, dict(WALL, **{"as": "other"})])
    a, b = ({"id": g.uid} for g in document.scene.groups)
    old, raw = graph(document, a)
    other, _ = graph(document, b)
    assert old["stamp"] == other["stamp"] and old["owner"] != other["owner"]
    for invalid in (None, other, dict(old, path=[b["id"]]), dict(old, owner="another_document")):
        fail = apply(document, [edit(a, DIAGONAL, invalid)])
        assert fail["error"]["code"] == "conflict"
    assert not apply(document, [edit(a, DIAGONAL, old)], access=False)["ok"]
    result = apply(document, [edit(a, DIAGONAL, old), edit(a, split(0), old)])
    assert result["error"]["step"] == 1 and result["error"]["code"] == "conflict"
    assert graph(document, a) == (old, raw)
    assert matches(results(document, [resolve(b, old, ("edge", 0))], "query")[0]) == [("stale", [])]
    results(document, [{"op": "make_component", "target": a}])
    now, _ = graph(document, a)
    assert now["owner"] != old["owner"]
    assert matches(results(document, [resolve(a, old, ("edge", 0))], "query")[0]) == [("stale", [])]
    assert apply(document, [edit(a, DIAGONAL, now)])["error"]["code"] == "shared_geometry"
    assert document.history.undo() and graph(document, a) == (old, raw)


def test_record_verification_and_expiration(document):
    ref = {"ref": "wall"}
    steps = [WALL, *[edit(ref, move((0, [0, -i, 0]))) for i in range(1, 68)]]
    rows = results(document, steps)
    group, = document.scene.groups
    assert len(group.ext["formo.topology.v1"]) == 64
    t = {"id": group.uid}
    a, b = results(document, [resolve(t, row["handle"], ("vertex", 0)) for row in rows[2:4]], "query")
    assert matches(a) == [("stale", [])] and matches(b) == [("unique", [0])]
    prior = deepcopy(group.ext)
    group.ext["formo.topology.v1"][0]["output"] = [4, 5, 1]
    failure = apply(document, [edit(t, split(1), rows[-1]["handle"])])
    assert failure["error"]["code"] == "topology_history"
    assert len(document.history.undo_stack) == 1
    group.ext = prior
    assert graph(document, t)[0] == rows[-1]["handle"]


def test_member_scope_cannot_be_reused_for_another_occurrence(tower):
    placements = results(tower, [meshes(*PAIR)], "query")[0]["instances"]
    old = placements[0]["handle"]
    assert old["path"] == [PAIR[0]["root_id"], *PAIR[0]["path"]]
    resolve_a, resolve_b = results(tower, [resolve(t, old, ("vertex", 0)) for t in PAIR], "query")
    assert matches(resolve_a) == [("unique", [0])]
    assert matches(resolve_b) == [("stale", [])]
    assert not apply(tower, [edit(PAIR[0], split(0), old)])["ok"]


@pytest.mark.parametrize("field", ["face", "edge", "extension", "locked"])
def test_preserve_unsupported_mesh_metadata(document, field):
    results(document, [WALL])
    group, = document.scene.groups
    t = {"id": group.uid}
    h, raw = graph(document, t)
    if field == "face":
        group.mesh.faces[0].attrs["uv"] = [[0, 1]]
    elif field == "edge":
        group.mesh.edges[0].layer = "preserve"
    elif field == "extension":
        group.ext = {"original.plugin": {"v": 7}}
    else:
        group.locked = True
    source = group.mesh
    fail = apply(document, [edit(t, DIAGONAL, h)])
    assert fail["error"]["code"] == ("locked" if field == "locked" else "protected_mesh")
    assert group.mesh is source and len(document.history.undo_stack) == 1
    assert graph(document, t) == (h, raw)


def test_reverse_authored_face_keeps_holes_flags_and_prior_vertex_handles(document):
    results(document, [PANEL])
    t = {"id": document.scene.groups[0].uid}
    handle, raw = graph(document, t)
    for faces in ([], [1], [0, 0]):
        bad = apply(document, [edit(t, {"kind": "reverse_faces", "faces": faces}, handle)])
        assert bad["error"]["code"] == "face"
    reverse = {"kind": "reverse_faces", "faces": [0]}
    reply = results(document, [edit(t, reverse, handle), resolve(t, handle, ("face", 0), ("vertex", 5))])
    assert matches(reply[1]) == [("unique", [0]), ("unique", [5])]
    after, aligned = graph(document, t)
    expected = deepcopy(raw)
    for ring in expected["faces"][0]:
        ring[1:] = reversed(ring[1:])
    assert aligned == expected
    assert document.history.undo() and graph(document, t) == (handle, raw)
    assert document.history.redo() and graph(document, t) == (after, aligned)


def test_seam_removed_in_middle_shifts_later_indices(document):
    results(document, [dict(PANEL, mesh=dict(SPLIT, soft=[2, 3], hidden=[2, 4]))])
    t = {"id": document.scene.groups[0].uid}
    before, raw = graph(document, t)
    rows = results(document, [edit(t, dict(COMBINE, edge=2), before),
                              resolve(t, before, ("edge", 2), ("edge", 3), ("edge", 4), ("face", 1))])
    assert matches(rows[1]) == [("removed", []), ("unique", [2]), ("unique", [3]), ("unique", [0])]
    _, after = graph(document, t)
    assert after["edges"] == raw["edges"][:2] + raw["edges"][3:]
    assert after["soft"] == [2] and after["hidden"] == [3]


def test_reject_branch_conflict_and_folding_across_planes(document):
    cases = [(NONMANIFOLD, 1, "seam"), (dict(SPLIT, faces=[[[0, 1, 2]], [[0, 3, 2]]]), 2, "winding"),
             (dict(SPLIT, points=SQUARE[:3]+[[0, 1000, 200]]), 2, "non_planar")]
    for mesh, edge, code in cases:
        ref = {"ref": "panel"}
        result = apply(document, [dict(PANEL, mesh=mesh), edit(ref, dict(COMBINE, edge=edge))])
        assert result["error"]["code"] == code
        assert not document.scene.groups and not document.history.undo_stack


@pytest.mark.parametrize("x,parameter", [(2048, 0.50011), (4096, 0.0012), (-4097, 0.9988)])
def test_split_rejects_rounding_along_a_distant_edge(document, x, parameter):
    source = {"op": "linework", "points": [[x * 1000, 0, 0], [(x + 1) * 1000, 0, 0]]}
    made = apply(document, [source])
    target = {"id": made["events"][0]["changes"]["created"][0]}
    current, initial = graph(document, target)
    bad = edit(target, split(0, parameter), current)
    good = edit(target, split(0, 0.5), current)
    assert apply(document, [good])["ok"]
    assert document.history.undo()
    base = document.revision
    for action in ("preview", "apply"):
        result = apply(document, [bad], action=action)
        assert result["error"]["code"] == "precision" and result["revision"] == base
        assert not result["events"] and graph(document, target) == (current, initial)
    assert document.history.redo()
    assert graph(document, target)[1]["points"][1] == [x + 0.5, 0.0, 0.0]
