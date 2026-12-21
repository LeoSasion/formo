# SPDX-License-Identifier: GPL-3.0-or-later
"""A public read-only WASM guest groups original attributes by definition."""
import pytest

from tests.test_formo_model_api import binaries, execute_cli, recipe
from tests.test_formo_model_build_mesh import PANEL, SPLIT
from tests.test_formo_model_members import FILE, PAIR
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import bound_flags, guest
from tests.test_formo_wasm_plugins import modules
from tests.test_formo_workbench import request_workbench  # noqa: F401


TOOL = "formo.solid.attributes"
ATTRS = {
    "edges": [{"edge": i, "material": "深蓝", "layer": "轮廓"} for i in (0, 1)],
    "faces": [{"face": 0, "layer": "面板", "material": "砂岩", "back_material": "深蓝"}],
}
SETUP = [
    {"op": "define_layer", "name": "轮廓"},
    {"op": "define_layer", "name": "面板"},
    {"op": "define_material", "name": "深蓝", "rgb": [0, 32, 96]},
    {"op": "define_material", "name": "砂岩", "rgb": [227, 197, 149]},
    dict(PANEL, attributes=ATTRS),
    {"op": "make_component", "target": {"ref": "panel"}},
    {"op": "instance", "target": {"ref": "panel"}, "as": "copy", "origin": [5000, 0, 0]},
    {"op": "mirror", "target": {"ref": "copy"}, "axis": "x"},
    {"op": "build_mesh", "mesh": SPLIT, "attributes": {"faces": [
        {"face": 0, "material": "砂岩", "double_sided": True},
        {"face": 1, "material": "深蓝", "hidden": True},
    ]}},
]


@pytest.mark.parametrize("bound", [False, True])
def test_query_properties_from_a_mirrored_occurrence_without_exporting_the_definition(request, bound):
    flags, env = bound_flags(request, bound)
    _, _, inspector = modules()
    with connect(*flags, "--plugin", inspector, env=env) as call:
        base = call(body=recipe("query"))["revision"]
        made = call(body=recipe("apply", SETUP[:8], base))
        first, second = made["events"][0]["changes"]["created"]
        rev = made["revision"]
        pick = {"op": "snap_points", "targets": [{"id": first}, {"id": second}],
                "points": [[5000, 2000, 1500]], "tolerance": 0, "with_handles": True,
                "include_hidden": True, "feature": "midpoint"}
        snap, = call(body=recipe("query", [pick], rev))["results"]
        hit, = snap["items"]
        assert hit["target"] == 1 and hit["edge"] == 0 and hit["hidden"]
        handle = snap["targets"][hit["target"]]
        args = {"target": {"id": second}, "expected": handle, "with_attributes": True,
                "elements": [{"kind": "edge", "index": hit["edge"]}]}
        raw = call(body=recipe("query", [{"op": "adjacency", **args}], rev))
        invocation = {"action": "query", "base": rev, "arguments": args}
        plugin = call("formo.inspect.adjacency", invocation)
        assert plugin["ok"] and plugin["revision"] == rev and not plugin["events"]
        assert raw["results"] == plugin["results"]
        row, = raw["results"]
        assert row["handle"] == handle and row["attributes"] == {"edges": [ATTRS["edges"][0]]}
        assert not row["items"][0]["faces"] and not row["items"][0]["edges"]
        wrong = dict(invocation, arguments=dict(args, expected=snap["targets"][0]))
        assert call("formo.inspect.adjacency", wrong)["error"]["code"] == "stale"
        assert call("formo.inspect.adjacency", dict(invocation, base=base))["error"]["code"] == "conflict"


def query(targets, **options):
    return {"action": "query", "arguments": {"targets": targets}, **options}


def properties(graph):
    tables = []
    for mesh, rows in zip(graph["definitions"], graph["attributes"], strict=True):
        flags = {key: mesh[key] for key in ("hidden", "soft", "curved") if mesh.get(key)}
        tables.append(dict(edge_count=len(mesh["edges"]), face_count=len(mesh["faces"]),
                           attributes=rows, **flags))
    return {"kind": "mesh_properties", "instances": graph["instances"], "definitions": tables}


def verify(call, targets, base):
    raw = call(body=recipe("query", [{"op": "read_meshes", "targets": targets,
                                      "with_attributes": True}], base))
    assert raw["ok"], raw.get("error")
    graph, = raw["results"]
    compact = call(body=recipe("query", [{"op": "read_mesh_attributes", "targets": targets}], base))
    assert compact["ok"] and not compact["events"] and compact["revision"] == base
    assert compact["results"] == [properties(graph)]
    result = call(TOOL, query(targets, base=base))
    assert result["ok"], result.get("error")
    assert result["events"] == result["results"] == []
    assert result["revision"] == result["plugin"]["source_revision"] == base
    data = result["plugin"]["data"]
    assert data["instances"] == [{"handle": i["handle"], "definition": i["definition"]}
                                 for i in graph["instances"]]
    assert len(data["definitions"]) == len(graph["definitions"]) == len(graph["attributes"])
    return data


@pytest.mark.parametrize("bound", [False, True])
def test_attributes_use_one_snapshot_and_preserve_history_and_grants(request, bound):
    flags, env = bound_flags(request, bound)
    with connect(*flags, env=env) as call:
        start = call(body=recipe("query"))["revision"]
        created = call(body=recipe("apply", SETUP, start))
        assert created["ok"], created.get("error")
        base = created["revision"]
        targets = [{"id": uid} for uid in created["events"][0]["changes"]["created"]]
        data = verify(call, targets, base)
        assert [p["definition"] for p in data["instances"]] == [0, 0, 1]
        panel, split = data["definitions"]
        assert panel == {
            "attributed_edges": 2, "attributed_faces": 1,
            "edge_materials": [{"name": "深蓝", "indices": [0, 1]}],
            "front_materials": [{"name": "砂岩", "indices": [0]}],
            "back_materials": [{"name": "深蓝", "indices": [0]}],
            "edge_layers": [{"name": "轮廓", "indices": [0, 1]}],
            "face_layers": [{"name": "面板", "indices": [0]}],
            "hidden_edges": [0], "hidden_faces": [], "double_sided_faces": [],
            "protected_edges": [], "protected_faces": [],
        }
        assert split["attributed_edges"] == 0 and split["attributed_faces"] == 2
        assert split["hidden_faces"] == [1] and split["double_sided_faces"] == [0]
        assert split["back_materials"] == []
        assert split["front_materials"] == [{"name": "深蓝", "indices": [1]},
                                             {"name": "砂岩", "indices": [0]}]
        assert verify(call, {"filter": {"instances_of": targets[0]}, "expected": 2}, base)[
            "definitions"] == [panel]
        for action in ("apply", "undo", "redo"):
            assert call(TOOL, query(targets, base=base, action=action))["error"]["code"] == "permission"
        assert call(TOOL, query(targets, base=start))["error"]["code"] == "conflict"
        assert call(TOOL, query(targets[:1] * 2))["error"]["code"] == "duplicate_target"
        assert call(TOOL, {"action": "query", "arguments": {"targets": targets, "grants": ["model_write"]}})[
            "error"]["code"] == "plugin_arguments"
        fork = {"op": "make_unique", "target": targets[1]}
        bad = call(body=recipe("apply", [fork, {"op": "get", "target": {"id": "missing"}}], base))
        assert not bad["ok"] and not bad["events"] and verify(call, targets, base) == data
        changed = call(body=recipe("apply", [fork], base))
        assert changed["ok"], changed.get("error")
        separate = verify(call, targets, changed["revision"])
        assert separate["definitions"] == [panel, panel, split]
        undo = call(body=recipe("undo", base=changed["revision"]))
        assert undo["ok"] and verify(call, targets, undo["revision"]) == data
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert redo["ok"] and verify(call, targets, redo["revision"]) == separate
        replay = call(body=recipe("query", [{"op": "changes_since", "since": start}]))
        assert replay["results"][0]["items"] == [
            r["events"][0] for r in (created, changed, undo, redo)]


def test_read_only_schema_cli_and_mcp_keep_nested_occurrence_paths():
    cli, _ = binaries()
    flags = ["--plugin", guest()]
    command = execute_cli([cli, "schema", *flags, "--command", TOOL], None)
    assert command["_meta"]["formo/execution"] == "extension"
    assert command["_meta"]["formo/permissions"] == ["model_read"]
    assert set(command["_meta"]["formo/entries"]) == {"workbench", "cli", "mcp"}
    assert "apply" not in command["inputSchema"]["properties"]["action"]["enum"]
    flags += ["--open", FILE]
    disk = execute_cli([cli, "run", *flags, "--command", TOOL], query(PAIR))
    with connect(*flags, "--compact") as call:
        assert call("formo_describe", {"command": TOOL}) == command
        revision = call(body=recipe("query"))["revision"]
        data = verify(call, PAIR, revision)
        assert data == disk["plugin"]["data"] and len(data["definitions"]) == 1
        assert [p["handle"]["path"] for p in data["instances"]] == [
            [t["root_id"], *t["path"]] for t in PAIR]
        assert call(TOOL, query(PAIR, action="apply", base=revision))["error"]["code"] == "permission"
