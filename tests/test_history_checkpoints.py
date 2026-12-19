# SPDX-License-Identifier: GPL-3.0-or-later
"""Retained mutation snapshots must remain public, independent and reusable."""
import pytest
from PySide6.QtGui import QVector3D as V

from core.history import CommandRejected, History, SnapshotMutation
from core.mesh import Mesh
from core.scene import Scene


def _fill(mesh, count):
    face = mesh.add_face([V(0, 0, 0), V(10, 0, 0), V(10, 10, 0), V(0, 10, 0)],
                         [[V(2, 2, 0), V(2, 3, 0), V(3, 3, 0), V(3, 2, 0)]])
    face.attrs.update(index=37, mat="Pine")
    for i in range(count - len(mesh.vertices)):
        mesh.vertex(V(i, -4, -0.))
    assert len(mesh.vertices) == count


def _edit(mesh):
    mesh.move_vertex(mesh.vertices[-1], V(133.5, 133.2, 0.))
    mesh.add_edge(V(-5, 0, 10), V(-4, 0, 6))
    mesh.faces[0].attrs["index"] = 3
    mesh.faces[0].hole_loops[0].reverse()
    mesh.edges[0].soft = True


@pytest.mark.parametrize("count", [124, 126, 127, 128, 129, 512])
def test_repeat_before_and_after_public_access(count):
    scene = Scene()
    history = History(scene)
    mesh = scene.mesh
    _fill(mesh, count)
    objs = (mesh.vertices, mesh.edges, mesh.faces, mesh._registry)
    first = mesh.capture_state()
    cmd = SnapshotMutation(lambda s: _edit(s.mesh))
    assert history.execute(cmd)
    last = mesh.capture_state()
    for _ in range(3):
        mesh.vertices[0].position.setX(177.)
        mesh.faces[0].hole_loops.clear()
        mesh.edges[0].faces.clear()
        assert history.undo() and mesh.capture_state() == first
        assert history.redo() and mesh.capture_state() == last
    assert cmd.before == first and cmd.after == last
    assert cmd.before is cmd.before and cmd.after is cmd.after
    assert list(cmd.after) == list(last)
    for v, p in cmd.after["vpos"].items():
        assert type(p) is V and p is not v.position
    assert all(a is b for a, b in zip(objs, (mesh.vertices, mesh.edges, mesh.faces, mesh._registry)))
    assert history.undo() and mesh.capture_state() == first
    assert history.redo() and mesh.capture_state() == last


def test_explicit_states_remain_owned_by_the_caller():
    scene = Scene()
    mesh = scene.mesh
    _fill(mesh, 256)
    first = mesh.capture_state()
    _edit(mesh)
    last = mesh.capture_state()
    command = SnapshotMutation.from_states(first, last)
    assert command.before is first and command.after is last
    command.undo(scene)
    assert mesh.capture_state() == first
    command.do(scene)
    assert mesh.capture_state() == last


def test_caller_metadata_on_explicit_records_is_untouched():
    scene = Scene()
    mesh = scene.mesh
    _fill(mesh, 129)
    first = mesh.capture_state()
    _edit(mesh)
    last = mesh.capture_state()
    first["_packed"] = True
    last["_packed"] = False
    command = SnapshotMutation.from_states(first, last)
    command.undo(scene)
    assert command.before is first and first["_packed"] is True
    assert mesh.capture_state()["vpos"] == first["vpos"]
    command.do(scene)
    assert command.after is last and last["_packed"] is False
    assert mesh.capture_state()["vpos"] == last["vpos"]
