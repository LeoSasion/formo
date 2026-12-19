# SPDX-License-Identifier: GPL-3.0-or-later
"""Active-mesh edit transactions keep object identity and one before-state."""
import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core.group import Group
from core.history import (
    AddEdgeCommand, CommandRejected, CompoundCommand, FlipVerticesCommand, History,
    HideCommand, HideEdgesCommand,
    MoveGroupCommand, RebuildPlanarFacesCommand, RebuildPlaneFacesCommand,
    RotateVerticesCommand, ScaleVerticesCommand, SnapshotCompound, SnapshotMutation,
    SoftenEdgesCommand, make_edges_visible_command,
)
from core.mesh import Mesh
from core.scene import Scene


def _panel(mesh):
    outer = [V(), V(3, 0, 0), V(3, 3, 0), V(0, 3, 0)]
    hole = [V(1, 1, 0), V(1, 2, 0), V(2, 2, 0), V(2, 1, 0)]
    face = mesh.add_face(outer, [hole])
    face.attrs.update(mat="red", layer="Panel", color=[.8, 0., .2])
    mesh.edges[0].layer, mesh.edges[0].soft = "Trim", True
    mesh.edges[0].material = {"mat": "blue"}
    return face


def _state(mesh):
    return (
        [(v, v.position.toTuple(), set(v.edges)) for v in mesh.vertices],
        [(e, e.v0, e.v1, tuple(e.faces), e.soft, e.hidden, e.curve, e.layer, e.material)
         for e in mesh.edges],
        [(f, list(f.loop), [list(h) for h in f.hole_loops], dict(f.attrs), f.interior)
         for f in mesh.faces],
        dict(mesh._registry),
    )


@pytest.mark.parametrize("operation", ["hide", "soften", "restore"])
def test_edge_flag_transactions_preserve_topology_without_copying_it(monkeypatch, operation):
    from core import layers

    scene = Scene()
    history = History(scene)
    mesh = scene.mesh
    _panel(mesh)
    scene.layers.append(layers.Layer("Details"))
    layers.set_active(scene, "Details")
    monkeypatch.setattr(layers, "object_ids", lambda _: pytest.fail("full geometry layer scan"))
    a, b, c = mesh.edges[:3]
    a.hidden = b.hidden = True
    commands = {
        "hide": HideEdgesCommand([a, c, c]),
        "soften": SoftenEdgesCommand([a, b, c]),
        "restore": make_edges_visible_command([a, b, c]),
    }
    monkeypatch.setattr(mesh, "capture_state", lambda: pytest.fail("full mesh copy"))
    before = _state(mesh)
    assert history.execute(commands[operation])
    after = _state(mesh)
    assert after != before
    for _ in range(3):
        assert history.undo() and _state(mesh) == before
        assert history.redo() and _state(mesh) == after


@pytest.mark.parametrize("error", [ValueError, CommandRejected])
@pytest.mark.parametrize("fail_at", [1, 2])
def test_edge_flag_failure_restores_even_the_unfinished_child(tmp_path, monkeypatch, error, fail_at):
    from core import history as history_module

    scene = Scene()
    history = History(scene)
    history.error_log = str(tmp_path / "edge-flag.log")
    mesh = scene.mesh
    _panel(mesh)
    a, b = mesh.edges[:2]
    a.hidden = b.hidden = True
    earlier = AddEdgeCommand(V(8, 9, 0), V(9, 9, 0))
    assert history.execute(earlier) and history.undo()
    before = _state(mesh)
    calls = 0

    def fail_at_invalidation(_scene):
        nonlocal calls
        calls += 1
        if calls == fail_at:
            assert not a.soft
            assert a.hidden == b.hidden == (fail_at == 1)
            raise error("injected during invalidation")

    monkeypatch.setattr(history_module, "_dirty_group_chunks", fail_at_invalidation)
    monkeypatch.setattr(mesh, "capture_state", lambda: pytest.fail("full mesh copy"))
    assert not history.execute(make_edges_visible_command([a, b]))
    assert "injected during invalidation" in (history.last_error or history.last_rejected)
    assert _state(mesh) == before
    assert not history.undo_stack and history.redo_stack == [earlier]
    assert mesh._chunk_dirty and mesh._attrs_dirty


@pytest.mark.parametrize("operation", ["mixed", "subclass", "custom", "compound"])
def test_edge_flag_snapshot_excludes_other_writers(monkeypatch, tmp_path, operation):
    scene = Scene()
    history = History(scene)
    history.error_log = str(tmp_path / "mixed.log")
    mesh = scene.mesh
    face = _panel(mesh)
    edge = mesh.edges[0]

    def fail(s):
        s.mesh.remove_face(face)
        raise ValueError("topology changed")

    class CustomHide(HideEdgesCommand):
        def do(self, scene):
            fail(scene)

    custom = HideEdgesCommand([edge])
    custom.do = fail
    commands = {
        "mixed": HideCommand([edge, face]),
        "subclass": CustomHide([edge]),
        "custom": custom,
        "compound": CompoundCommand([SoftenEdgesCommand([edge]), custom]),
    }
    capture = mesh.capture_state
    copies = []

    def counted():
        copies.append(capture())
        return copies[-1]

    monkeypatch.setattr(mesh, "capture_state", counted)
    before = _state(mesh)
    if operation == "mixed":
        assert history.execute(commands[operation]) and history.undo()
    else:
        assert not history.execute(commands[operation])
        assert "topology changed" in history.last_error
    assert len(copies) == 1
    assert _state(mesh) == before


@pytest.mark.parametrize("operation", ["mutation", "plan", "rotate", "scale", "flip"])
def test_active_mesh_rollback_is_exactly_the_undo_state(monkeypatch, operation):
    scene = Scene()
    history = History(scene)
    mesh = scene.mesh
    face = _panel(mesh)
    points = [v.position for v in mesh.vertices]
    at = V(1, 1, 0)
    cmd = {
        "mutation": SnapshotMutation(lambda s: s.mesh.add_edge(V(5, 5, 0), V(5, 6, 0))),
        "plan": SnapshotCompound([AddEdgeCommand(V(5, 5, 0), V(5, 6, 0))], heal=False),
        "rotate": RotateVerticesCommand(points, at, V(0, 0, 1), 45),
        "scale": ScaleVerticesCommand(points, at, .5),
        "flip": FlipVerticesCommand(points, at, V(1, 0, 0), [face]),
    }[operation]
    snapshots = []
    capture = mesh.capture_state

    def measured():
        snapshots.append(capture())
        return snapshots[-1]

    monkeypatch.setattr(mesh, "capture_state", measured)
    before = _state(mesh)
    assert history.execute(cmd)
    after = _state(mesh)
    assert before != after
    shared = operation in ("rotate", "scale", "flip")
    assert len(snapshots) == (1 if shared else 2)
    assert getattr(cmd, "before", getattr(cmd, "_before", None)) is snapshots[0]
    saved = getattr(cmd, "after", getattr(cmd, "_after", None))
    assert saved == capture()
    if shared:
        assert saved["edge_state"] is snapshots[0]["edge_state"]
        if operation == "flip":
            assert saved["face_state"] is not snapshots[0]["face_state"]
            loop, holes, attrs, _ = saved["face_state"][0]
            old, voids, original_attrs, _ = snapshots[0]["face_state"][0]
            assert loop == old[::-1] and holes == [h[::-1] for h in voids]
            assert attrs is original_attrs and attrs is not face.attrs
        else:
            assert saved["face_state"] is snapshots[0]["face_state"]
    else:
        assert saved is snapshots[1]
    for _ in range(3):
        assert history.undo() and _state(mesh) == before
        assert history.redo() and _state(mesh) == after
    assert len(snapshots) == (1 if shared else 2)


def test_snapshot_mutation_distinguishes_closed_group_and_preapplied_edit():
    scene = Scene()
    history = History(scene)
    root = scene.mesh
    _panel(root)
    other = Mesh()
    _panel(other)
    root_state = _state(root)
    group_state = _state(other)
    cmd = SnapshotMutation(lambda _: other.clear(), mesh=other)
    assert history.execute(cmd) and not other.faces
    assert history.undo() and _state(other) == group_state
    assert history.redo() and not other.faces
    assert _state(root) == root_state

    before = root.capture_state()
    root.clear()
    preview = SnapshotMutation.from_states(before, root.capture_state())
    assert history.execute(preview) and not root.faces
    assert preview.before is before
    assert history.undo() and _state(root) == root_state


@pytest.mark.parametrize("error", [ValueError, CommandRejected])
def test_failed_edit_restores_topology_and_preserves_redo(tmp_path, error):
    scene = Scene()
    history = History(scene)
    history.error_log = str(tmp_path / "failure.log")
    face = _panel(scene.mesh)
    earlier = AddEdgeCommand(V(8, 9, 0), V(9, 9, 0))
    assert history.execute(earlier)
    assert history.undo()
    before = _state(scene.mesh)

    def fail(s):
        face.attrs["mat"] = "changed"
        face.hole_loops.clear()
        s.mesh.edges[0].hidden = True
        s.mesh.edges[0].material = {"mat": "changed"}
        s.mesh.move_vertex(face.loop[0], V(0, 0, 2))
        s.mesh.add_edge(V(7, 9, 0), V(9, 9, 0))
        raise error("stop after mutation")

    assert not history.execute(SnapshotMutation(fail))
    assert _state(scene.mesh) == before
    assert not history.undo_stack and history.redo_stack == [earlier]
    assert "stop after mutation" in (history.last_error or history.last_rejected)
    assert history.redo() and history.undo()
    assert _state(scene.mesh) == before


@pytest.mark.parametrize("error", [ValueError, CommandRejected])
def test_failure_in_closed_component_restores_all_placements_and_mesh(tmp_path, error):
    scene = Scene()
    history = History(scene)
    history.error_log = str(tmp_path / "failure.log")
    first = Group()
    _panel(first.mesh)
    second = Group(first.mesh)
    scene.groups = [first, second]
    for index, group in enumerate(scene.groups):
        group.component = True
        group.xform = QMatrix4x4()
        group.xform.translate(5 * index, 0, 0)
    before = _state(first.mesh)
    matrices = [QMatrix4x4(g.xform) for g in scene.groups]

    def fail(_scene):
        second.mesh.clear()
        raise error("component edit interrupted")

    command = CompoundCommand([MoveGroupCommand(first, V(3, 4, 5)),
                               SnapshotMutation(fail, mesh=second.mesh)])
    assert not history.execute(command)
    assert not history.undo_stack and not history.redo_stack
    assert [g.xform for g in scene.groups] == matrices
    assert first.mesh is second.mesh and _state(first.mesh) == before
    assert "component edit interrupted" in (history.last_error or history.last_rejected)


def test_repainting_edge_is_reversible():
    scene = Scene()
    history = History(scene)
    _panel(scene.mesh)
    edge = scene.mesh.edges[0]
    assert history.execute(SnapshotMutation(lambda _: setattr(edge, "material", None)))
    assert edge.material is None
    for _ in range(2):
        assert history.undo() and edge.material == {"mat": "blue"}
        assert history.redo() and edge.material is None


def test_inner_edit_snapshots_include_previous_changes():
    scene = Scene()
    history = History(scene)
    first = AddEdgeCommand(V(), V(2, 0, 0))
    second = SnapshotMutation(lambda s: s.mesh.add_edge(V(0, 1, 0), V(2, 1, 0)))
    command = CompoundCommand([first, second])
    assert history.execute(command)
    assert second.before["edges"] == scene.mesh.edges[:1]
    assert len(scene.mesh.edges) == 2
    assert history.undo() and not scene.mesh.edges
    assert history.redo() and len(scene.mesh.edges) == 2


@pytest.mark.parametrize("flat", [True, False])
def test_only_enclosing_drawing_plan_keeps_mesh_state(flat):
    scene = Scene()
    history = History(scene)
    mesh = scene.mesh
    mesh.add_face([V(), V(2, 0, 0), V(2, 2, 0), V(0, 2, 0)])
    before = _state(mesh)
    rebuild = (RebuildPlanarFacesCommand() if flat else
               RebuildPlaneFacesCommand(V(), V(0, 0, 1)))
    plan = SnapshotCompound([AddEdgeCommand(V(), V(2, 2, 0)), rebuild])
    assert history.execute(plan)
    assert len(mesh.faces) == 2
    after = _state(mesh)
    assert rebuild.snapshot is None
    assert history.undo() and _state(mesh) == before
    assert history.redo() and _state(mesh) == after
    # Enclosing the rebuild must not turn off its independent undo.
    rebuild.do(scene)
    assert rebuild.snapshot is not None
    rebuild.undo(scene)
    assert _state(mesh) == after


@pytest.mark.parametrize("operation", ["rotate", "scale"])
@pytest.mark.parametrize("texture", [False, True])
def test_whole_group_history_restores_shared_topology_and_transformed_uvs(operation, texture):
    from core.history import RotateGroupCommand, ScaleGroupCommand

    scene = Scene()
    group = Group(Mesh())
    scene.groups.append(group)
    mesh = group.mesh
    face = _panel(mesh)
    group.axes = QMatrix4x4()
    group.axes.translate(3., 2., -1.)
    if texture:
        face.attrs["texture"] = {"path": "tile", "uvw": [.25, .6, 0., .125, 0., .4, .9, -.2]}
    hist = History(scene)
    before, axes = _state(mesh), group.axes
    cmd = (RotateGroupCommand(group, V(1., .5, 1.), V(0., 0., 1.), 37.)
           if operation == "rotate" else ScaleGroupCommand(group, V(1., 1., 0.), (-1., .75, 1.5)))
    assert hist.execute(cmd), hist.last_error
    after, moved_axes = _state(mesh), group.axes
    assert before != after and axes != moved_axes
    for name in ("vertices", "edges", "faces", "vedges", "edge_state"):
        assert cmd._before[name] is cmd._after[name]
    assert cmd._before["vpos"] is not cmd._after["vpos"]
    if texture:
        assert before[2][0][3]["texture"]["uvw"] != after[2][0][3]["texture"]["uvw"]
    for _ in range(2):
        # Simulate replacement of the group's geometry and damage to the
        # old objects. The next restore must still have the original fields.
        face.hole_loops.clear()
        face.attrs.clear()
        mesh.edges[0].faces.clear()
        mesh.vertices[-1].edges.clear()
        mesh.clear()
        assert hist.undo() and _state(mesh) == before and group.axes == axes
        mesh.faces[0].interior = True
        mesh.vertices[0].position.setX(999.)
        assert hist.redo() and _state(mesh) == after and group.axes == moved_axes


@pytest.mark.parametrize("operation", ["rotate", "scale"])
def test_failed_group_transform_restores_its_own_mesh_and_axes(monkeypatch, tmp_path, operation):
    from core import group as groups
    from core.history import RotateGroupCommand, ScaleGroupCommand

    scene = Scene()
    _panel(scene.mesh)
    source = Group(Mesh())
    face = _panel(source.mesh)
    face.attrs["texture"] = {"path": "tile", "uvw": [1., 0., 0., 0., 0., 1., 0., 0.]}
    source.axes = QMatrix4x4()
    source.axes.translate(0., 0., -3.)
    scene.groups.append(source)
    hist = History(scene)
    hist.error_log = str(tmp_path / "transform.log")
    before = _state(scene.mesh), _state(source.mesh), source.axes
    original = groups.carry_axes

    def fail(group, matrix):
        original(group, matrix)
        assert group.axes != before[2] and _state(group.mesh) != before[1]
        raise ValueError("Injected failure after updating group axes")

    monkeypatch.setattr(groups, "carry_axes", fail)
    cmd = (RotateGroupCommand(source, V(), V(0., 1., 0.), 37.) if operation == "rotate"
           else ScaleGroupCommand(source, V(), 1.5))
    assert not hist.execute(cmd) and "Injected failure" in hist.last_error
    assert (_state(scene.mesh), _state(source.mesh), source.axes) == before
    assert not hist.undo_stack and not hist.redo_stack


def test_mirror_replays_the_actual_winding_for_a_repeated_face():
    scene = Scene()
    mesh = scene.mesh
    face = _panel(mesh)
    untouched = mesh.add_face([V(10, 0, 0), V(12, 0, 0), V(10, 2, 0)])
    original = _state(mesh)
    positions = [v.position for v in face.loop + face.hole_loops[0]]
    cmd = FlipVerticesCommand(positions, V(), V(1, 0, 0), faces=[face, face])
    h = History(scene)
    assert h.execute(cmd)
    after = _state(mesh)
    assert cmd._after == mesh.capture_state() and after != original
    assert cmd._before["face_state"] == cmd._after["face_state"]
    assert cmd._before["edge_state"] is cmd._after["edge_state"]
    face.hole_loops[0].reverse()
    untouched.attrs.clear()
    face.attrs["mat"] = "new paint"
    mesh.edges[0].faces.clear()
    assert h.undo() and _state(mesh) == original
    assert h.redo() and _state(mesh) == after


def test_mirror_folding_a_neighbour_still_captures_all_incidence():
    scene = Scene()
    mesh = scene.mesh
    face = mesh.add_face([V(), V(2, 0, 0), V(2, 2, 0), V(0, 2, 0)])
    h = History(scene)
    before = _state(mesh)
    cmd = FlipVerticesCommand([face.vertices[0]], V(0, 0, .5), V(0, 0, 1))
    assert h.execute(cmd)
    assert len(mesh.faces) >= 2 and cmd._before["edge_state"] is not cmd._after["edge_state"]
    after = _state(mesh)
    assert cmd._after == mesh.capture_state()
    assert h.undo() and _state(mesh) == before
    assert h.redo() and _state(mesh) == after
