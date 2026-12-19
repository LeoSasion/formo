# SPDX-License-Identifier: GPL-3.0-or-later
"""Read-only placement geometry and the ordinary document representation."""
import json
import math

import numpy as np
import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core import _native
from core.group import Group
from core.mesh import DeferredMesh
from formats import igz
from scripts import formo_workbench as wb


def _arrays():
    return (np.array([[-0., 0., 0.], [4., 0., 0.], [4., 4., 0.], [0., 4., 0.]]),
            np.array([[0, 1], [1, 2], [2, 3], [3, 0]], dtype="i8"),
            np.arange(4, dtype="i8"), np.array([4], dtype="i8"), np.array([1], dtype="i8"))


@pytest.mark.parametrize("hypot", ["msvc", "libstdc++", "libc++"])
def test_drawing_owns_arrays_and_checks_before_reuse(hypot):
    native = _native.require()
    make = native.placement_snapshot
    inputs = _arrays()
    xyz, edges, corners, sizes, counts = inputs
    snapshot = make(*inputs, hypot, 0.)
    assert make(*(a.copy() for a in inputs), hypot, 0., snapshot) is snapshot
    assert snapshot.triangle_count == 2 and snapshot.edge_count == 4
    tris = native.placement_triangles(xyz, corners, sizes, counts, hypot, 0.)
    original = native.workbench_placement_points(xyz, tris, edges)
    assert snapshot.points() == original
    assert snapshot.bounds() == native.placement_bounds(xyz)
    assert math.copysign(1., snapshot.bounds()[0][0]) == -1.
    assert make(*inputs, hypot, 9., snapshot).triangle_count == 0
    assert make(*inputs, "msvc" if hypot != "msvc" else "libc++", 0., snapshot) is not snapshot
    xyz[0, 0] = 0.
    plus = make(*inputs, hypot, 0., snapshot)
    assert plus is not snapshot and math.copysign(1., plus.bounds()[0][0]) == 1.
    xyz[0, 0] = -0.
    edges[0] = [1, 0]
    assert make(*inputs, hypot, 0., snapshot).points()[1][0] == original[1][0][::-1]
    edges[0] = [0, 1]
    corners[:] = corners[::-1]
    reverse = make(*inputs, hypot, 0., snapshot)
    assert reverse is not snapshot and reverse.points()[0] != original[0]
    corners[:] = np.arange(4)
    sizes[0] = 3
    with pytest.raises(ValueError, match="rings"):
        make(*inputs, hypot, 0., snapshot)
    sizes[0] = 4
    counts[0] = 2
    with pytest.raises(ValueError, match="rings"):
        make(*inputs, hypot, 0., snapshot)
    # Older replies never observe subsequent array or consumer writes.
    xyz[:] = 9.
    snapshot.bounds()[0].clear()
    snapshot.points()[0][0].clear()
    assert snapshot.points() == original
    assert snapshot.bounds() == [[0., 0., 0.], [4., 4., 0.]]


def test_empty_and_malformed_placement_snapshots():
    make = _native.require().placement_snapshot
    data = _arrays()
    blank = make(*(a[:0] for a in data), "msvc", 0.)
    assert blank.points() == ([], []) and blank.bounds() is None
    pos, lines, *rest = data
    for bad in (lines[::-1], lines[:, :1], np.frombuffer(bytearray(65), "i8", offset=1).reshape(4, 2)):
        with pytest.raises(ValueError, match="packed, aligned"):
            make(pos, bad, *rest, "msvc", 0.)
    for i in (-1, 4, 2**63 - 1):
        lines[0, 0] = i
        with pytest.raises(ValueError, match="invalid placement vertex"):
            make(*data, "msvc", 0., blank)


def _handler():
    handler = object.__new__(wb.WorkbenchHandler)
    handler.headers = {"X-Formo-Sync": "3", "X-Formo-Geometry": "prototypes-v1"}
    handler.path = "/api/session"
    return handler


def _tile(i):
    group = Group(name=f'窗 {i} "A"', uid=f"g{i}")
    igz._load_mesh(group.mesh, {"faces": [{"vertices": [[i, -0., 0], [i+1, 0, 0],
                                                        [i+1, 1, 0], [i, 1, 0]]}]})
    assert type(group.mesh) is DeferredMesh
    return group


def _wire(handler, doc):
    return handler._versioned(doc, handler._document_snapshot(doc, "test"))


def _ordinary(handler, doc):
    state = handler._versioned(doc, doc.snapshot("test", prototypes=True))
    assert type(state["mesh"]["triangles"]) is type(state["mesh"]["edges"]) is list
    return state


def _calibrate():
    if _native.qt_hypot() is None:
        pytest.skip("display indices need a calibrated platform formula")


def test_mixed_prototype_offsets_and_previous_response_survive_a_new_edit():
    _calibrate()
    doc = wb.Document()
    handler = _handler()
    try:
        tiles = [_tile(i) for i in range(70)]
        source = Group(name="Source")
        source.mesh.add_face([V(), V(0., 4., 0.), V(0., 4., 2.)])
        other = Group(mesh=source.mesh, name="Other")
        for idx, group in enumerate([source, other]):
            group.component = True
            group.xform = QMatrix4x4()
            group.xform.translate(idx * 6, 0., 0.)
        doc.scene.groups = [tiles[0], source, *tiles[1:25], other, *tiles[25:]]
        first = _wire(handler, doc)
        mesh = first["mesh"]
        assert [p["triangles_at"] for p in mesh["prototype_placements"]] == [2, 50]
        assert [p["edges_at"] for p in mesh["prototype_placements"]] == [4, 100]
        assert len(mesh["triangles"]) == 140 and len(mesh["edges"]) == 280
        assert doc.group_sizes[tiles[0].uid] == (2, 4)
        assert doc.group_sizes[other.uid] == (1, 3)
        expected = wb._compact_json(_ordinary(handler, doc)).encode()
        assert wb._snapshot_json(first) == expected
        plan = tiles[0].mesh.__dict__["_deferred_plan"]
        saved = plan.extra["workbench_drawing"]
        assert wb._snapshot_json(_wire(handler, doc)) == expected
        assert plan.extra["workbench_drawing"] is saved
        # No revision change. Both new bounds and the new payload must see this.
        plan.pos[:, 0] += 7.
        changed = _wire(handler, doc)
        assert changed["objects"][0]["bounds"][0][0] == 7.
        assert plan.extra["workbench_drawing"] is not saved
        assert wb._snapshot_json(changed) == wb._compact_json(_ordinary(handler, doc)).encode()
        assert wb._snapshot_json(first) == expected
        assert wb._compact_json({"current": first}).encode() == b'{"current":' + expected + b'}'
        doc.command({"op": "enter_group", "id": tiles[0].uid})
        assert wb._snapshot_json(_wire(handler, doc)) == wb._compact_json(_ordinary(handler, doc)).encode()
        assert type(tiles[0].mesh) is not DeferredMesh
        assert "_deferred_plan" not in tiles[0].mesh.__dict__
        assert saved.bounds()[0][0] == 0.
        for strength in (0, 23, 100):
            doc.edit_preferences.update(mode="fade", fade_strength=strength)
            assert wb._snapshot_json(_wire(handler, doc)) == wb._compact_json(_ordinary(handler, doc)).encode()
    finally:
        doc.close()


@pytest.mark.parametrize("count", [1, 2, 40, 130])
def test_nested_and_small_json_expand_to_fresh_records(count):
    _calibrate()
    doc = wb.Document()
    h = _handler()
    try:
        doc.scene.groups = [_tile(i) for i in range(count)]
        doc.scene.mesh.add_edge(V(3., 4., 5.), V(4., 4., 5.))
        expected = _ordinary(h, doc)
        reply = _wire(h, doc)
        assert json.dumps(reply, allow_nan=False) == json.dumps(expected, allow_nan=False)
        assert wb._snapshot_json(_wire(h, doc)) == wb._compact_json(expected).encode()
        reply["mesh"]["triangles"][0]["points"].clear()
        assert len(_ordinary(h, doc)["mesh"]["triangles"][0]["points"]) == 3
        doc.scene.groups[0].hidden = True
        assert wb._snapshot_json(_wire(h, doc)) == wb._compact_json(_ordinary(h, doc)).encode()
    finally:
        doc.close()


def test_full_snapshot_uses_one_current_terrain_walk_even_when_there_are_no_surfaces(monkeypatch):
    from scripts import workbench_terrain as terrain

    doc = wb.Document()
    visits = []
    walk = terrain._terrain_groups

    def count(scene):
        groups = walk(scene)
        visits.append(tuple(groups))
        return groups

    monkeypatch.setattr(terrain, "_terrain_groups", count)
    try:
        parent = Group(name="Parent")
        child = Group(name="Slope", uid="tin")
        child.mesh.add_face([V(0., 0., 0.), V(2., 0., 2.), V(2., 2., 0.)])
        parent.adopt([child])
        doc.scene.groups = [parent]
        assert not doc.snapshot("s")["terrain"]["surfaces"]
        assert visits == [()]
        child.ext = {terrain.KEY: {"spacing": 0.5}}
        state = doc.snapshot("s")
        assert visits == [(), ("tin",)]
        assert state["terrain"]["surfaces"][0]["id"] == child.uid
        assert any(row.get("decorative") for row in state["mesh"]["edges"])
        child.hidden = True
        state = doc.snapshot("s", metadata_only=True)
        assert not state["terrain"]["surfaces"][0]["visible"]
        assert visits[-1] == ("tin",) and len(visits) == 3
        child.ext.clear()
        state = doc.snapshot("s")
        assert not state["terrain"]["surfaces"]
        assert not any(row.get("decorative") for row in state["mesh"]["edges"])
        assert visits[-1] == () and len(visits) == 4
    finally:
        doc.close()
