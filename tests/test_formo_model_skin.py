# SPDX-License-Identifier: GPL-3.0-or-later
"""The same compact skin report in live, file, batch and plugin views."""

from copy import deepcopy
import json

import pytest

from core import lazy_mesh
from formats import igz
from plugins.solid_inspector import internal_faces
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_build_mesh import NONMANIFOLD, PANEL, WIRE
from tests.test_formo_model_edit_topology import edit, split
from tests.test_formo_model_linework import EXAMPLES, as_json
from tests.test_formo_model_members import FILE, PAIR, tower  # noqa: F401
from tests.test_formo_model_topology import meshes
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import INSPECT, bound_flags, guest, inspect
from tests.test_formo_workbench import request_workbench  # noqa: F401


def skin(*targets):
    return {"op": "inspect_skin", "targets": list(targets)}


PAIR_EXAMPLE = json.loads((EXAMPLES / "inspect-skin.json").read_bytes())


def twins():
    return deepcopy(PAIR_EXAMPLE["steps"][0]["mesh"])


def report(doc, *targets):
    result = apply(doc, [skin(*targets), meshes(*targets)], action="query", access=False)
    assert result["ok"] and not result["events"], result.get("error")
    found, raw = as_json(result["results"])
    assert found["kind"] == "skin" and found["instances"] == raw["instances"]
    return found


def check_twins(d):
    assert (d["edges"], d["faces"]) == (20, 12)
    assert d["duplicate_faces"] == [6] and d["internal_walls"] == [1]
    assert len(d["non_manifold"]) == 4
    assert not any(d[k] for k in ("boundary", "same_direction", "loose", "xy_cycles"))


def test_packaged_non_destructive_example():
    cli, _ = binaries()
    p = execute_cli([cli, "run"], PAIR_EXAMPLE)
    assert p["ok"] and not p["events"]
    check_twins(p["results"][-1]["definitions"][0])


def concave(in_hole):
    points = [[0, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0], [1, 2, 0]]
    walks = [[0, 1, 2, 3, 4], [0, 1, 2, 4, 3], [1, 0, 4, 3, 2]]
    if in_hole:
        points += [[-2, -2, 0], [6, -2, 0], [6, 6, 0], [-2, 6, 0]]
    faces = [[walk] for walk in walks]
    if in_hole:
        # The third walk reverses the first. Reverse its outer ring too.
        faces = [[[8, 7, 6, 5], walks[0]], [[8, 7, 6, 5], walks[1]], [[5, 6, 7, 8], walks[2]]]
    return {"points": points, "faces": faces}


@pytest.mark.parametrize("in_hole", [False, True])
def test_cyclic_boundaries_survive_lazy_geometry_edits_and_files(document, tmp_path, in_hole):
    cli, _ = binaries()
    rows = [dict(PANEL, mesh=concave(in_hole)), skin({"ref": "panel"})]
    native = execute_cli([cli, "run"], recipe("preview", rows))
    dry = apply(document, rows, action="preview", access=False)
    assert native["ok"] and dry["ok"], (native.get("error"), dry.get("error"))
    assert as_json(dry["results"]) == native["results"]
    assert not document.history.undo_stack
    made = apply(document, rows)
    assert made["ok"] and len(made["events"]) == 1
    (g,) = document.scene.groups
    target = {"id": g.uid}
    found = report(document, target)
    assert found == as_json(made["results"][-1])
    assert found["definitions"][0]["duplicate_faces"] == [2]
    assert found["definitions"][0]["faces"] == 3
    assert internal_faces(g.mesh) == [g.mesh.faces[2]]
    assert report(document, target) == found
    assert apply(document, [], action="undo")["ok"] and not document.scene.groups
    assert apply(document, [], action="redo")["ok"] and report(document, target) == found
    path = tmp_path / "concave.fm"
    igz.save_scene(document.scene, path)
    direct = execute_cli([cli, "run", "--open", path], recipe("query", [skin(target)]))
    assert direct["ok"] and direct["results"] == [found], direct.get("error")
    reopened = Document(path)
    try:
        assert report(reopened, target) == found
    finally:
        reopened.close()


@pytest.mark.parametrize("bound", [False, True])
def test_cyclic_walks_match_both_mcp_hosts_and_the_compiled_guest(request, bound):
    flags, env = bound_flags(request, bound)
    with connect(*flags, env=env) as call:
        start = call(body=recipe("query"))["revision"]
        steps = [{**PANEL, "mesh": concave(flag), "as": key}
                 for flag, key in [(False, "outer"), (True, "inner")]]
        made = call(body=recipe("apply", steps, start))
        assert made["ok"], made.get("error")
        ids = made["events"][0]["changes"]["created"]
        result = call(body=recipe("query", [skin(*({"id": uid} for uid in ids))]))
        definitions = result["results"][0]["definitions"]
        assert [d["duplicate_faces"] for d in definitions] == [[2], [2]]
        guest_result = call(INSPECT, inspect(ids))
        assert guest_result["ok"] and not guest_result["events"]
        assert guest_result["plugin"]["data"]["definitions"] == definitions
        assert guest_result["revision"] == made["revision"]


@pytest.mark.parametrize("graph", [NONMANIFOLD, WIRE, PANEL["mesh"], twins()])
def test_diagnostic_works_in_preview_lazy_live_and_reopened_documents(document, tmp_path, graph):
    cli, _ = binaries()
    spec = dict(PANEL, mesh=graph)
    rows = [spec, skin({"ref": "panel"})]
    dry = apply(document, rows, action="preview", access=False)
    assert dry["ok"], dry.get("error")
    assert as_json(dry["results"]) == execute_cli([cli, "run"], recipe("preview", rows))["results"]
    assert not document.scene.groups and not document.history.undo_stack
    made = apply(document, rows)
    assert made["ok"], made.get("error")
    (g,) = document.scene.groups
    plan = lazy_mesh.plan_of(g.mesh)
    current = document.revision
    q = {"id": g.uid}
    found = report(document, q)
    assert found == as_json(made["results"][-1])
    assert document.revision == current and lazy_mesh.plan_of(g.mesh) is plan
    (d,) = found["definitions"]
    assert not ({"points", "instances", "axes", "handle"} & d.keys())
    if graph == NONMANIFOLD:
        assert d["non_manifold"] == [1] and d["loose"] == [0] and len(d["boundary"]) == 6
    elif graph == WIRE:
        assert d["loose"] == [0, 1, 2, 3] and not d["xy_cycles"]
    elif graph == PANEL["mesh"]:
        assert len(d["boundary"]) == 9 and not d["non_manifold"]
    else:
        check_twins(d)
    path = tmp_path / "skin.fm"
    igz.save_scene(document.scene, path)
    assert execute_cli([cli, "run", "--open", path], recipe("query", [skin(q)]))["results"] == [found]
    reopened = Document(path)
    try:
        assert report(reopened, q) == found
    finally:
        reopened.close()
    assert g.mesh.faces or g.mesh.edges
    assert report(document, q) == found


def test_nested_reuse_matches_the_source_path_and_definition(tower):
    found = report(tower, *PAIR)
    assert len(found["definitions"]) == 1
    assert [p["definition"] for p in found["instances"]] == [0, 0]
    assert [p["handle"]["path"] for p in found["instances"]] == [[t["root_id"], *t["path"]] for t in PAIR]
    cli, _ = binaries()
    assert execute_cli([cli, "run", "--open", FILE], recipe("query", [skin(*PAIR)]))["results"] == [found]


@pytest.mark.parametrize("bound", [False, True])
def test_shared_diagnostic_handles_retain_every_parent_in_cli_and_mcp(request, bound):
    flags, env = bound_flags(request, bound, source=FILE)
    query = {"action": "query", "arguments": {"targets": PAIR}}
    with connect(*flags, env=env) as call:
        reference = call(body=recipe("query", [skin(*PAIR)]))
        direct = reference["results"][0]
        data = call(INSPECT, query)
        assert data["ok"] and not data["events"] and not data["results"], data.get("error")
        assert data["plugin"]["source_revision"] == reference["revision"]
        found = data["plugin"]["data"]
        assert found["definitions"] == direct["definitions"] and len(found["definitions"]) == 1
        assert [r["handle"] for r in found["instances"]] == [r["handle"] for r in direct["instances"]]
        assert [r["definition"] for r in found["instances"]] == [0, 0]
        assert [r["id"] for r in found["instances"]] == [t["path"][-1] for t in PAIR]
        explicit = dict(query, arguments={"targets": PAIR, "with_handles": False})
        assert call(INSPECT, explicit) == data
        assert call(body=recipe("query"))["revision"] == reference["revision"]
    if not bound:
        cli, _ = binaries()
        row = execute_cli([cli, "run", "--open", FILE, "--plugin", guest(), "--command", INSPECT], query)
        assert row["ok"] and row["plugin"]["data"] == found


def test_materialized_partitions_keep_original_face_numbers(document):
    assert apply(document, [dict(PANEL, mesh=twins())])["ok"]
    (g,) = document.scene.groups
    q = {"id": g.uid}
    faces = g.mesh.faces
    check_twins(report(document, q)["definitions"][0])
    for marked in ([0], [1], [6], [1, 6], list(range(12))):
        for i, face in enumerate(faces):
            face.interior = i in marked
        (d,) = report(document, q)["definitions"]
        assert d["partitions"] == marked and d["faces"] == 12
        expected = [faces.index(f) for f in internal_faces(g.mesh)]
        assert d.get("duplicate_faces", []) + d.get("internal_walls", []) == expected
        if marked == [1, 6]:
            assert not d["non_manifold"] and not d["boundary"] and not d["loose"]
        if len(marked) == 12:
            assert len(d["loose"]) == 20 and not d["xy_cycles"]


def test_staged_graph_replacement_rollback_and_history(document):
    add = dict(PANEL, mesh=NONMANIFOLD)
    assert apply(document, [add])["ok"]
    q = {"id": document.scene.groups[0].uid}
    initial = report(document, q)
    handle = initial["instances"][0]["handle"]
    split_step = edit(q, split(1), handle)
    steps = [skin(q), split_step, skin(q)]
    revision = document.revision
    bad = apply(document, [*steps, skin(q, q)])
    assert not bad["ok"] and bad["error"]["code"] == "duplicate_target"
    assert not bad["results"] and not bad["events"] and document.revision == revision
    assert report(document, q) == initial
    ok = apply(document, steps)
    assert ok["ok"] and len(ok["events"]) == 1, ok.get("error")
    before, _, after = as_json(ok["results"])
    assert initial == before and after == report(document, q)
    assert len(after["definitions"][0]["non_manifold"]) == 2
    assert handle != after["instances"][0]["handle"]
    assert not apply(document, [split_step])["ok"]
    assert apply(document, [], action="undo")["ok"] and report(document, q) == before
    assert apply(document, [], action="redo")["ok"] and report(document, q) == after


@pytest.mark.parametrize("bound", [False, True])
def test_live_or_native_guest_gets_the_same_compact_diagnosis(request, bound):
    flags, env = bound_flags(request, bound)
    with connect(*flags, env=env) as call:
        start = call(body=recipe("query"))["revision"]
        made = call(body=recipe("apply", [dict(PANEL, mesh=twins())], start))
        assert made["ok"], made.get("error")
        rev = made["revision"]
        (uid,) = made["events"][0]["changes"]["created"]
        query = {"op": "inspect_skin", "targets": {"filter": {"hidden": False}, "expected": 1}}
        result = call(body=recipe("query", [query], rev))
        assert result["ok"] and result["revision"] == rev, result.get("error")
        (d,) = result["results"][0]["definitions"]
        check_twins(d)
        guest = call(INSPECT, inspect([uid]))
        assert guest["ok"] and not guest["events"] and not guest["results"], guest.get("error")
        assert guest["plugin"]["data"]["definitions"] == [d] and guest["plugin"]["source_revision"] == rev
        bad = deepcopy(query)
        bad["targets"]["expected"] = 2
        assert not call(body=recipe("query", [bad], rev))["ok"]
        assert call(body=recipe("query"))["revision"] == rev


def test_large_sparse_issues_charge_delivered_rows_and_resume_in_groups():
    n = 8192
    graph = {
        "points": [[i * 10, i % 2 * 10, 0] for i in range(n)],
        "edges": [[i, i + 1] for i in range(n - 1)],
    }
    with connect("--allow-modeling", "--plugin", guest()) as call:
        revision = call(body=recipe("query"))["revision"]
        ids = []
        for i in range(5):
            create = {"op": "build_mesh", "mesh": graph, "origin": [0, i * 100, 0]}
            made = call(body=recipe("apply", [create], revision))
            assert made["ok"], made.get("error")
            revision = made["revision"]
            ids.extend(made["events"][0]["changes"]["created"])
        # The direct query has room for five graphs. The guest must still
        # honor its independent execution limit, including output formatting.
        all_rows = call(body=recipe("query", [skin(*[{"id": i} for i in ids])], revision))
        assert all_rows["ok"], all_rows.get("error")
        expected = all_rows["results"][0]["definitions"]
        assert len(expected) == 5 and all(row["loose"] == list(range(n - 1)) for row in expected)
        too_much = call(INSPECT, inspect(ids))
        if not too_much["ok"]:
            assert too_much["error"]["code"] == "plugin_budget"
            assert not too_much["results"] and not too_much["events"] and "plugin" not in too_much
        else:
            assert too_much["plugin"]["data"]["definitions"] == expected
        actual = []
        for start in range(0, 5, 2):
            checked = call(INSPECT, inspect(ids[start : start + 2]))
            assert checked["ok"] and checked["plugin"]["source_revision"] == revision, checked.get(
                "error"
            )
            actual.extend(checked["plugin"]["data"]["definitions"])
        assert actual == expected and call(body=recipe("query"))["revision"] == revision
