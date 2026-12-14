# SPDX-License-Identifier: GPL-3.0-or-later
"""Workbench selection across transforms which may replace only some targets."""
import pytest
from PySide6.QtGui import QVector3D as V

from core.group import Group
from core.history import SnapshotMutation
from scripts.formo_workbench import Document


@pytest.fixture
def doc():
    d = Document()
    try:
        yield d
    finally:
        d.close()


def panel(mesh, x=0):
    outer = [V(x, 0, 0), V(x+4, 0, 0), V(x+4, 4, 0), V(x, 4, 0)]
    hole = [V(x+1, 1, 0), V(x+1, 3, 0), V(x+3, 3, 0), V(x+3, 1, 0)]
    return mesh.add_face(outer, [hole])


def test_transform_selects_surviving_objects_in_request_order(doc, monkeypatch):
    scene = doc.scene
    mesh = scene.mesh
    stay = panel(mesh)
    old = panel(mesh, 4)
    first = mesh.edges[0]
    last = mesh.add_edge(V(10, 0, 0), V(11, 0, 0))
    group = Group()
    scene.groups.append(group)
    before = mesh.capture_state()
    targets = [old, first, group, last, stay]
    original = scene.select
    selections = []

    def record(objects, *args, **kwargs):
        selections.append(list(objects))
        original(selections[-1], *args, **kwargs)

    monkeypatch.setattr(scene, 'select', record)

    def replace(s):
        mesh.remove_face(old)
        mesh.remove_edge(last)
        panel(mesh, 4)
        mesh.add_edge(V(10, 0, 0), V(11, 0, 0))

    doc._apply_transform(targets, [SnapshotMutation(replace)])
    assert selections[-1] == [first, group, stay]
    assert scene.selection == {first, group, stay}
    assert mesh.edges[-1] is not last and mesh.faces[-1] is not old
    after = mesh.capture_state()
    assert doc.history.undo() and mesh.capture_state() == before
    assert doc.history.redo() and mesh.capture_state() == after


@pytest.mark.parametrize('op', ['move', 'rotate', 'scale', 'flip'])
def test_shared_edges_holes_and_group_follow_one_transform(doc, op, monkeypatch):
    from core._native import native

    scene = doc.scene
    m = scene.mesh
    group = Group()
    panel(group.mesh, 12)
    scene.groups.append(group)
    a, b = panel(m), panel(m, 4)
    a.attrs["texture"] = dict(path="tile", uvw=[1., 0., 0., 0., 0., 1., 0., 0.])
    doc.snapshot("test", prototypes=True)
    targets = [b, group, *m.edges, a]
    ids = [group.uid if obj is group else doc.edge_ids.get(obj) or doc.face_ids[obj]
           for obj in targets]
    args = dict(op=op, ids=ids + ids[:3], center=[0, 0, 0], axis=[0, 0, 1],
                angle_deg=90., factor=2., delta=[.25, .75, .125])
    if op == 'flip':
        args["axis"] = 'X'
    original = m.capture_state()
    first = [v.position.toTuple() for v in group.mesh.vertices]
    calls = []
    resolve = native.motion_targets

    def record(points, saved, decimals, delta):
        calls.append((len(points), len(saved), delta is not None))
        return resolve(points, saved, decimals, delta)

    monkeypatch.setattr(native, "motion_targets", record)
    doc.command(args)
    assert scene.selection == set(targets)
    assert len(doc.history.undo_stack) == 1
    assert [v.position.toTuple() for v in group.mesh.vertices] != first
    after = m.capture_state()
    assert len(a.hole_loops[0]) == 4 and len(b.hole_loops[0]) == 4
    assert after != original
    if op == 'move':
        for vertex, p in original["vpos"].items():
            assert vertex.position == p + V(*args["delta"])
    doc.command(dict(op="undo"))
    assert m.capture_state() == original
    assert [v.position.toTuple() for v in group.mesh.vertices] == first
    doc.command(dict(op="redo"))
    assert m.capture_state() == after
    # Hole vertices are included exactly once. Redo needs no fresh search.
    assert calls == [(14, 14, op == "move")]


def test_unique_positions_retain_distinct_vertices_in_one_weld_cell(doc):
    from core.mesh import Edge, Vertex
    mesh = doc.scene.mesh
    face = panel(mesh)
    edge = mesh.edges[0]
    close = Vertex(V(.000049, 0., 0.))
    extra = Edge(close, edge.v1)
    vertices = [*face.loop, *face.hole_loops[0], close]
    positions = doc._vertices([face, edge, extra, face])
    assert len(positions) == len(vertices)
    assert all(p is v.position for p, v in zip(positions, vertices))
    assert doc._vertices([Group()]) == []


@pytest.mark.parametrize('operation', ['move', 'rotate', 'scale'])
def test_unfolded_transform_shares_only_private_history(doc, operation):
    from core.history import MoveVerticesCommand, RotateVerticesCommand, ScaleVerticesCommand

    m = doc.scene.mesh
    a, b = panel(m), panel(m, 12)
    for f in (a, b):
        f.attrs["texture"] = dict(path="tile", uvw=[1., 0., 0., 0., 0., 1., 0., 0.])
    m.edges[2].layer, m.edges[4].hidden = 'rim', True
    points = [v.position for ring in (a.loop, *a.hole_loops) for v in ring]
    cmd = {
        'move': MoveVerticesCommand(points, V(.5, .75, 1), carry_textures=True),
        'rotate': RotateVerticesCommand(points, V(2, 2, 0), V(0, 1, 1), 24., carry_textures=True),
        'scale': ScaleVerticesCommand(points, V(), .95),
    }[operation]
    before = m.capture_state()
    assert doc.history.execute(cmd)
    after = m.capture_state()
    assert after != before and before == cmd._before and after == cmd._after
    assert cmd._after['edge_state'] is cmd._before['edge_state']
    assert cmd._after['vedges'] is cmd._before['vedges']
    assert cmd._after['vpos'] is not cmd._before['vpos']
    for v in a.loop + a.hole_loops[0]:
        assert cmd._after['vpos'][v] is not cmd._before['vpos'][v]
    for v in b.loop + b.hole_loops[0]:
        assert cmd._after['vpos'][v] is cmd._before['vpos'][v]
        assert cmd._after['vpos'][v] is not v.position
    assert b.attrs == before['face_state'][1][2]
    assert (a.attrs != before['face_state'][0][2]) == (operation != 'scale')

    def damage_live_fields():
        b.loop[0].position.setX(-71)
        a.hole_loops[0].reverse()
        b.attrs.clear()
        m.edges[4].hidden = False
        m.edges[2].faces.clear()
        m.vertices[0].edges.clear()

    for _ in range(2):
        damage_live_fields()
        assert doc.history.undo() and m.capture_state() == before
        damage_live_fields()
        assert doc.history.redo() and m.capture_state() == after


@pytest.mark.parametrize('change', ['fold', 'weld'])
def test_topology_changes_still_capture_the_full_result(doc, change):
    from core.history import MoveVerticesCommand

    m = doc.scene.mesh
    a = [V(), V(2, 0, 0), V(2, 2, 0), V(0, 2, 0)]
    m.add_face(a)
    m.add_face([p + V(5, 0, 0) for p in a])
    before = m.capture_state()
    cmd = (MoveVerticesCommand(a[:1], V(0, 0, 1)) if change == 'fold'
           else MoveVerticesCommand(a, V(3, 0, 0)))
    assert doc.history.execute(cmd)
    assert cmd.welded == (change == 'weld')
    after = m.capture_state()
    assert cmd._after == after
    assert cmd._after['edge_state'] is not cmd._before['edge_state']
    assert len(after['faces']) == (3 if change == 'fold' else 2)
    assert len(after['vertices']) == (8 if change == 'fold' else 6)
    assert doc.history.undo() and m.capture_state() == before
    assert doc.history.redo() and m.capture_state() == after


def test_snapshot_failure_after_moving_textures_rolls_back(doc, tmp_path, monkeypatch):
    from core.history import MoveVerticesCommand

    mesh = doc.scene.mesh
    a = panel(mesh)
    a.attrs["texture"] = dict(path="tile", uvw=[1., 0., 0., 0., 0., 1., 0., 0.])
    doc.history.error_log = str(tmp_path / "failed-transform.log")
    points = [v.position for v in mesh.vertices]
    before = mesh.capture_state()

    def fail(*args, **kwargs):
        assert mesh.capture_state() != before
        assert a.attrs != before["face_state"][0][2]
        raise RuntimeError('failed transform snapshot')

    monkeypatch.setattr(mesh, 'capture_transform', fail)
    assert not doc.history.execute(MoveVerticesCommand(points, V(.25, .5, 1), True))
    assert 'failed transform snapshot' in doc.history.last_error
    assert not doc.history.undo_stack and not doc.history.redo_stack
    assert mesh.capture_state() == before


def test_flip_positions_use_six_places_but_keep_the_first_unrounded_point(doc):
    from core.mesh import Edge, Vertex
    from tools.flip import flip_command

    face = panel(doc.scene.mesh)
    first = face.loop[0]
    first.position.setX(.0000499)
    second = Vertex(V(.0000501, 0, 0))
    third = Vertex(V(.000051, 0, 0))
    assert round(first.position.x(), 4) != round(second.position.x(), 4)
    assert round(first.position.x(), 6) == round(second.position.x(), 6)
    assert round(third.position.x(), 6) != round(second.position.x(), 6)
    extra = Edge(second, third)
    cmd = flip_command([extra, face, extra, doc.scene.mesh.edges[-1]], V(1, 0, 0))
    wanted = face.loop + face.hole_loops[0] + [third]
    frozen = [v.position.toTuple() for v in wanted]
    assert [v.toTuple() for v in cmd.src] == frozen
    assert cmd._faces == [face]
    first.position.setX(15)
    assert [v.toTuple() for v in cmd.src] == frozen


def test_flip_key_is_ordered_and_matches_float32_equality():
    from core._native import native
    import math

    unusual = [0., -0., .0078125, -.0078125, .0234375, -.0234375,
               1e-30, .0000499, .0000501, .000051, 1e13, 3e38,
               math.nan, math.nan, math.inf, -math.inf]
    values = [V(x, -x, 0.).toTuple() for x in unusual * 2]
    for decimals in range(9):
        want = {}
        for i, row in enumerate(values):
            want.setdefault(tuple(round(v, decimals) for v in row), i)
        assert native.first_rounded_points(values, decimals) == list(want.values())
    assert native.first_rounded_points([], 6) == []
    with pytest.raises(ValueError, match="invalid point rounding"):
        native.first_rounded_points(values, 9)


def test_flip_plane_uses_outer_ring_and_edge_extents_but_not_holes(doc):
    from tools.flip import flip_command, _selection_bounds

    face = panel(doc.scene.mesh)
    face.hole_loops[0][0].position.setX(-224.)
    tail = doc.scene.mesh.add_edge(V(-5., .5, 0.), V(0., .5, 0.))
    low, high = _selection_bounds([face, tail, tail])
    assert low.x() == -5.
    assert high.x() == max(p.x() for p in face.vertices)
    cmd = flip_command([face, tail], V(1, 0, 0))
    assert cmd.centre == (low + high) * .5
    assert any(p.x() == -224. for p in cmd.src)
    assert _selection_bounds([]) == (None, None)
