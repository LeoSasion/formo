# SPDX-License-Identifier: GPL-3.0-or-later
"""Reusing checked incidence cannot change a single original row or bypass a guard."""

import pytest

from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_attributes import PANEL, REF, assign, read
from tests.test_formo_model_build_mesh import NONMANIFOLD, TILTED, WIRE
from tests.test_formo_model_edit_topology import edit, graph, matches, resolve, results, split


@pytest.mark.parametrize("mesh", [PANEL["mesh"], NONMANIFOLD, TILTED, WIRE])
def test_explicit_area_or_wire_keeps_the_same_element_locations_after_many_stamps(
    document, tmp_path, mesh
):
    cli, _ = binaries()
    palette = {"op": "define_layer", "name": "Control"}
    row = {"edge": 0, "layer": "Control"}
    initial = dict(PANEL, mesh=mesh)
    changes = [edit(REF, assign(edges=[row if i % 2 == 0 else {"edge": 0}])) for i in range(67)]
    _, _, *history = results(document, [palette, initial, *changes])
    stamps = [item["handle"]["stamp"] for item in history]
    assert len(set(stamps)) == len(history)
    digest = history[0]["change"]["before"]
    for i, item in enumerate(history):
        change = item["change"]
        assert change["before"] == (stamps[i - 1] if i else digest)
        assert change["after"] == stamps[i] and change["graph"] == digest
        assert change["input"] == change["output"] and change["relations"] == []
    (group,) = document.scene.groups
    assert len(group.ext["formo.topology.v1"]) == 64
    t = {"id": group.uid}
    checks = [
        read(t),
        resolve(t, history[1]["handle"], ("edge", 0)),
        resolve(t, history[2]["handle"], ("edge", 0), ("vertex", 1)),
        {"op": "inspect", "target": t},
    ]
    expected = results(document, checks, "query")
    assert expected[0]["attributes"] == [{"edges": [row]}]
    assert matches(expected[1]) == [("stale", [])]
    assert matches(expected[2]) == [("unique", [0]), ("unique", [1])]
    dest = tmp_path / "confirmed.fm"
    igz.save_scene(document.scene, dest)
    assert execute_cli([cli, "run", "--open", dest], recipe("query", checks))["results"] == expected
    current = history[-1]["handle"]
    remove_layer = edit(t, assign(edges=[{"edge": 0}]), current)
    last = results(document, [remove_layer], "preview")[0]
    check = edit(t, split(0), last["handle"])
    rejected = apply(document, [remove_layer, edit(t, split(0), current)])
    assert rejected["error"]["code"] == "conflict" and not rejected["events"]
    assert results(document, checks, "query") == expected
    updated = results(document, [remove_layer, check, *checks])
    assert updated[0] == last and updated[1]["change"]["graph"] != digest
    assert document.history.undo() and results(document, checks, "query") == expected
    assert document.history.redo() and results(document, checks, "query") == updated[2:]
    out = tmp_path / "updated.fm"
    actual = execute_cli(
        [cli, "run", "--open", dest, "--output", out], recipe("apply", [remove_layer, check, *checks])
    )
    assert actual["ok"] and actual["results"] == updated
    reopened = Document(out)
    try:
        assert results(reopened, checks, "query") == updated[2:]
    finally:
        reopened.close()


def test_metadata_only_change_verifies_graph_lineage_before_reusing_it(document):
    results(document, [PANEL, edit(REF, assign(faces=[{"face": 0, "hidden": True}]))])
    (group,) = document.scene.groups
    target = {"id": group.uid}
    current, _ = graph(document, target)
    revision = document.revision
    group.ext["formo.topology.v1"][-1]["graph"] = "f" * 32
    attempt = apply(document, [edit(target, assign(faces=[{"face": 0}]), current)])
    assert attempt["error"]["code"] == "topology_history"
    assert attempt["revision"] == revision and not attempt["events"]
    assert len(document.history.undo_stack) == 1
