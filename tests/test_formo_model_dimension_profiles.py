# SPDX-License-Identifier: GPL-3.0-or-later
"""A measured boundary keeps its actual bottom vertices after filling or raising."""

import json
import math

import pytest
from PySide6.QtGui import QVector3D as V

from core.dimension import Dimension, VertexAnchor
from core.scene import Scene
from formats import igz
from tests.test_formo_model_api import _openings, apply, binaries, document, execute_cli  # noqa: F401
from tests.test_formo_model_dimension_native import identical, run
from tests.test_formo_model_edit_topology import edit, results, split
from tests.test_formo_model_fill import FRAME, LIFT, fill, raise_group, shuffled
from tests.test_formo_model_linework import SQUARE
from tests.test_formo_model_mirror import mirror
from tests.test_formo_model_topology import meshes


def measure_boundary(scene, group):
    mesh = group.mesh
    ends = [VertexAnchor(vertex, mesh, [group]) for vertex in mesh.vertices]
    expected = []
    for i, (a, b) in enumerate(zip(ends, ends[1:] + ends[:1], strict=True)):
        dim = Dimension(a.position(), b.position(), V(0, -0.5, 0), text=f"轮廓 {i}")
        dim._scene = scene
        dim._hold("a", a)
        dim._hold("b", b)
        scene.dimensions.append(dim)
        expected.append([(v.vertex.position.toTuple(), v.position().toTuple()) for v in (a, b)])
    return expected


def check_boundary(scene, expected):
    group = scene.groups[0]
    for i, (d, ends) in enumerate(zip(scene.dimensions, expected, strict=True)):
        assert d.text == f"轮廓 {i}"
        for anchor, (local, world) in zip((d.anchor_a, d.anchor_b), ends, strict=True):
            assert anchor is not None and anchor.chain == (group,)
            assert anchor.mesh is group.mesh and anchor.alive()
            assert anchor.vertex.position.toTuple() == local
            assert anchor.position().toTuple() == world
            assert local[2] == 0


@pytest.mark.parametrize(
    ("mode", "seed"),
    [
        ("flat", 0),
        ("fill_extrude", 0),
        ("extrude", 0),
        ("split", 0),
        ("split", 1),
        ("split", 2),
        ("extrude", 3),
        ("fill_extrude", 3),
        ("flat", 3),
        ("rectangle", 1),
    ],
)
def test_every_corner_including_holes_matches_after_reopen_and_history(document, tmp_path, mode, seed):
    frame = {
        0: FRAME,
        1: {"op": "linework", "points": SQUARE},
        2: shuffled(_openings(2, 1)[0], 97),
        3: shuffled(_openings(8, 4)[0], 98),
    }[seed]
    if mode == "rectangle":
        frame = {"op": "rectangle", "size": [3000, 1000]}
    ref = {"ref": "panel"}
    results(
        document,
        [
            {"op": "define_material", "name": "石材", "rgb": [230, 200, 160]},
            {"op": "define_layer", "name": "结构"},
            {"op": "activate_layer", "name": "结构"},
            {**frame, "as": "panel", "origin": [3000, 4000, 500]},
            {"op": "paint", "target": ref, "material": "石材"},
            {"op": "rotate_z", "target": ref, "degrees": 90},
            mirror(ref, "x", 2000),
        ],
    )
    (group,) = document.scene.groups
    target = {"id": group.uid}
    flat, extrude = raise_group(target)[:2]
    if mode == "extrude":
        results(document, [flat])
    before = group.mesh
    expected = measure_boundary(document.scene, group)
    check_boundary(document.scene, expected)
    old_holds = [d.anchor_a for d in document.scene.dimensions]
    ops = [] if mode in ("extrude", "rectangle") else [flat]
    if mode != "flat":
        ops.append(extrude)
    if mode == "split":
        preview = results(document, [*ops, meshes(target)], "preview")[-1]
        handle = preview["instances"][0]["handle"]
        ops.append(edit(target, split(0), handle))
    depth = len(document.history.undo_stack)
    _, output = run(document, tmp_path, ops)
    assert len(document.history.undo_stack) == depth + 1
    after = group.mesh
    assert after is not before and group.layer == "结构"
    assert len(after.vertices) == len(expected) * (1 if mode == "flat" else 2) + (mode == "split")
    check_boundary(document.scene, expected)
    new_holds = [d.anchor_a for d in document.scene.dimensions]
    assert new_holds != old_holds
    for action, mesh, anchors in (("undo", before, old_holds), ("redo", after, new_holds)):
        assert apply(document, [], action=action)["ok"]
        assert group.mesh is mesh
        assert [d.anchor_a for d in document.scene.dimensions] == anchors
        check_boundary(document.scene, expected)
    reopened = Scene()
    igz.load_into(reopened, output)
    check_boundary(reopened, expected)


def test_wasm_fill_and_extrude_keeps_the_same_dimension_targets(document, tmp_path):
    cli, guest = binaries()
    results(document, [FRAME])
    (group,) = document.scene.groups
    expect = measure_boundary(document.scene, group)
    target = {"id": group.uid}
    source, expected = run(document, tmp_path, raise_group(target))
    output = tmp_path / "guest.fm"
    args = {"action": "apply", "arguments": {"ids": [group.uid], "height_mm": 250, "fill_first": True}}
    answer = execute_cli(
        [cli, "run", "--open", source, "--output", output, "--plugin", guest, "--command", LIFT], args
    )
    assert answer["ok"] and len(answer["events"]) == 1
    identical(output, expected)
    reopened = Scene()
    igz.load_into(reopened, output)
    check_boundary(reopened, expect)


@pytest.mark.parametrize("axis", range(3))
def test_signed_boundary_zero_survives_fill_reopen_raise_and_resize(document, tmp_path, axis):
    from tests.test_formo_model_height import change

    first = [0.0, 0.0, 0.0]
    first[axis] = -0.0
    results(document, [{"op": "linework", "points": [first, *SQUARE[1:-1], first]}])
    (group,) = document.scene.groups
    expected = measure_boundary(document.scene, group)
    target = {"id": group.uid}
    for i, op in enumerate([*raise_group(target)[:2], change(target)]):
        step = tmp_path / f"step-{i}"
        step.mkdir()
        source, saved = run(document, step, [op])
        for file in (source, saved):
            dim = json.loads(file.read_bytes())["scene"]["dimensions"][0]
            assert math.copysign(1, dim["anchors"]["a"]["local"][axis]) == -1
        check_boundary(document.scene, expected)


@pytest.mark.parametrize("bad", ["open", "hidden", "shared"])
def test_unproven_edits_keep_holds_and_document_unchanged(document, bad):
    results(document, [{"op": "linework", "points": SQUARE[:-1] if bad == "open" else SQUARE}])
    (group,) = document.scene.groups
    target = {"id": group.uid}
    if bad == "hidden":
        group.mesh.edges[0].hidden = True
    if bad == "shared":
        results(document, [{"op": "make_component", "target": target}])
    expected = measure_boundary(document.scene, group)
    before = document.revision, group.mesh, len(document.history.undo_stack)
    old = [d.anchor_a for d in document.scene.dimensions]
    reply = apply(document, [{"op": "rename", "target": target, "name": "tentative"}, fill(target)])
    assert not reply["ok"] and not reply["results"] and not reply["events"]
    assert (
        reply["error"]["code"]
        == {"open": "open_wire", "hidden": "not_wire", "shared": "shared_geometry"}[bad]
    )
    assert before == (document.revision, group.mesh, len(document.history.undo_stack))
    assert group.name != "tentative" and [d.anchor_a for d in document.scene.dimensions] == old
    check_boundary(document.scene, expected)


@pytest.mark.parametrize("stage", ["wire", "polygon"])
def test_live_vertex_list_order_can_differ_from_edges_and_rings(document, tmp_path, stage):
    results(document, [FRAME])
    (group,) = document.scene.groups
    target = {"id": group.uid}
    flat, extrude = raise_group(target)[:2]
    if stage == "polygon":
        results(document, [flat])
    # The graph is unchanged. An existing workbench vertex list does not
    # have to follow FM's first use in the edge table.
    group.mesh.vertices.reverse()
    expected = measure_boundary(document.scene, group)
    run(document, tmp_path, [extrude] if stage == "polygon" else [flat, extrude])
    check_boundary(document.scene, expected)


@pytest.mark.parametrize("action", ["apply", "undo", "redo"])
def test_failure_after_binding_restores_all_holds_and_the_retry_path(document, monkeypatch, action):
    results(document, [FRAME])
    (group,) = document.scene.groups
    expected = measure_boundary(document.scene, group)
    steps = raise_group({"id": group.uid})[:2]
    if action != "apply":
        results(document, steps)
        steps = []
    if action == "redo":
        assert apply(document, [], action="undo")["ok"]
    history = document.history

    def snapshot():
        return (
            document.revision,
            group.mesh,
            document.scene.version,
            history.state,
            history.undo_stack[:],
            history.redo_stack[:],
            [(d.endpoint_state("a"), d.endpoint_state("b")) for d in document.scene.dimensions],
        )

    initial, rebind = snapshot(), history._rebind_dimensions
    seen = []

    def interrupt():
        rebind()
        check_boundary(document.scene, expected)
        seen.append(group.mesh)
        raise RuntimeError("Stop after rebinding a measured profile")

    with monkeypatch.context() as m:
        m.setattr(history, "_rebind_dimensions", interrupt)
        answer = apply(document, steps, action=action)
    assert seen and seen[0] is not initial[1]
    assert not answer["ok"] and not answer["events"] and not answer["results"]
    assert initial == snapshot()
    check_boundary(document.scene, expected)
    assert apply(document, steps, action=action)["ok"]
    check_boundary(document.scene, expected)
