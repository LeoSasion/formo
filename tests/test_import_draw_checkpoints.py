# SPDX-License-Identifier: GPL-3.0-or-later
"""Edit history retained by an import or a drawing must still be script-editable."""
import pytest
from PySide6.QtGui import QVector3D as V

from core.group import Group
from core.history import Command, CommandRejected, History, SnapshotCompound, SnapshotImport
from core.mesh import Mesh
from core.scene import Scene


def scene_with_vertices(n):
    s = Scene()
    m = s.mesh
    m.add_face([V(), V(4, 0, 0), V(4, 4, 0), V(0, 4, 0)],
               [[V(1, 1, 0), V(1, 2, 0), V(2, 2, 0)]])
    for i in range(n - len(m.vertices)):
        m.vertex(V(i, -5, -1.))
    return s


def command(kind, action):
    class Edit(Command):
        def do(self, scene):
            action(scene)

        def undo(self, scene):
            raise AssertionError("draw undo must restore the enclosing snapshot")

    if kind == "import":
        return SnapshotImport(action)
    return SnapshotCompound([Edit()], heal=False)


@pytest.mark.parametrize("kind", ["import", "draw"])
@pytest.mark.parametrize("count", [125, 127, 128, 129, 561])
def test_command_owns_reusable_snapshots_with_public_mutation(kind, count):
    scene = scene_with_vertices(count)
    m = scene.mesh
    history = History(scene)
    before = m.capture_state()
    owner = Group(Mesh())
    refs = m.vertices, m.edges, m.faces, m._registry, scene.groups
    calls = []

    def change(s):
        calls.append(1)
        if kind == "import":
            s.groups.append(owner)
        m.add_edge(V(10., 14., 1.), V(11., 16., 3.))
        m.faces[0].hole_loops[0].reverse()
        m.faces[0].attrs["paint"] = "yellow"
        m.edges[0].material = {"mat": "blue"}
        m.move_vertex(m.vertices[0], V(-1., 0., 0.))

    cmd = command(kind, change)
    assert history.execute(cmd)
    after = m.capture_state()
    for _ in range(3):
        m.faces[0].hole_loops.clear()
        m.vertices[0].position.setY(4.)
        assert history.undo() and m.capture_state() == before and not scene.groups
        assert history.redo() and m.capture_state() == after
        assert scene.groups == ([owner] if kind == "import" else [])
        assert all(a is b for a, b in zip(refs, (m.vertices, m.edges, m.faces, m._registry, scene.groups)))
    assert cmd.before == before and cmd.after == after
    assert cmd.before is cmd.before and cmd.after is cmd.after
    assert type(cmd.after["face_state"][0][0]) is list
    assert type(cmd.after["vpos"]) is dict
    assert type(cmd.after["face_state"][0][2]) is dict
    cmd.after["face_state"][0][2]["paint"] = "green"
    assert m.faces[0].attrs["paint"] == "yellow"
    assert history.undo() and m.capture_state() == before
    assert history.redo() and m.faces[0].attrs["paint"] == "green"
    assert calls == [1]


def test_unchanged_import_and_list_only_change():
    s = scene_with_vertices(265)
    history = History(s)
    unchanged = SnapshotImport(lambda scene: None)
    assert history.execute(unchanged)
    assert not unchanged.changed
    assert unchanged.before is not unchanged.after
    group = Group(Mesh())
    add = SnapshotImport(lambda scene: scene.groups.append(group))
    assert history.execute(add) and add.changed
    assert history.undo() and not s.groups
    assert history.redo() and s.groups == [group]


@pytest.mark.parametrize("kind", ["import", "draw"])
def test_rejection_rolls_back_mesh_and_import_membership(kind):
    s = scene_with_vertices(310)
    s.groups.extend([Group(Mesh()), Group(Mesh())])
    owners = s.groups.copy()
    history = History(s)
    before = s.mesh.capture_state()

    def reject(scene):
        scene.mesh.faces[0].attrs["mat"] = "Cloth"
        scene.mesh.faces[0].loop.reverse()
        scene.mesh.vertices[0].position.setZ(5.)
        if kind == "import":
            scene.groups[:] = [Group(Mesh())]
        raise CommandRejected("invalid import")

    cmd = command(kind, reject)
    assert not history.execute(cmd)
    assert s.mesh.capture_state() == before == cmd.before
    assert cmd.after is None and s.groups == owners
    assert not history.undo_stack and not history.redo_stack

@pytest.mark.parametrize("kind", ["import", "draw"])
def test_special_mesh_capture_and_custom_execution_still_receive_full_state(kind):
    s = scene_with_vertices(175)
    m = s.mesh
    history = History(s)
    original = m.capture_state
    called = []

    def capture():
        called.append(1)
        return original()

    m.capture_state = capture
    cmd = command(kind, lambda scene: scene.mesh.vertex(V(0., 3., 4.)))
    assert history.execute(cmd)
    assert len(called) == 2
    del m.capture_state
    other = command(kind, lambda scene: None)
    received = []
    do = other.do

    def custom(scene, *, _rollback_snapshot=None):
        received.append(_rollback_snapshot)
        assert type(_rollback_snapshot["vpos"]) is dict
        do(scene, _rollback_snapshot=_rollback_snapshot)

    other.do = custom
    assert history.execute(other)
    assert received[0] is other.before
