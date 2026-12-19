# SPDX-License-Identifier: GPL-3.0-or-later
"""Only identical top-level group edits may share History's mesh guard."""
import pytest
from PySide6.QtGui import QVector3D as V

from core.group import Group
from core.history import ExplodeGroupCommand, History, MakeGroupCommand
from core.mesh import Mesh
from core.scene import Scene


def _prepare(n, explode):
    scene = Scene()
    face = scene.mesh.add_face([V(), V(4, 0, 0), V(0, 4, 0)])
    for j in range(n - 3):
        scene.mesh.vertex(V(2, 3, j+5))
    if explode:
        group = Group(Mesh())
        group.mesh.add_edge(V(2, 0, 0), V(-5, 0, 0))
        scene.groups.append(group)
        cmd = ExplodeGroupCommand(group)
    else:
        cmd = MakeGroupCommand([face], [])
    return scene, cmd


@pytest.mark.parametrize("explode", (False, True))
@pytest.mark.parametrize("count", (127, 128, 385))
def test_top_level_group_commands_capture_once_per_step(monkeypatch, explode, count):
    scene, cmd = _prepare(count, explode)
    mesh = scene.mesh
    history = History(scene)
    original = mesh.capture_state()
    capture = Mesh._capture_state
    calls = []

    def observe(self, *, transient):
        if self is mesh:
            calls.append(transient)
        return capture(self, transient=transient)

    monkeypatch.setattr(Mesh, "_capture_state", observe)
    assert history.execute(cmd)
    assert len(calls) == 1
    assert history.undo() and mesh.capture_state() == original
    calls.clear()
    assert history.redo()
    assert len(calls) == 1
    assert cmd.snapshot == original and cmd.snapshot is cmd.snapshot
    assert list(cmd.snapshot) == list(original)
    assert history.undo() and mesh.capture_state() == original


@pytest.mark.parametrize("explode", (False, True))
def test_replaced_capture_or_do_keeps_independent_guards(monkeypatch, explode):
    scene, cmd = _prepare(132, explode)
    mesh = scene.mesh
    first_state = mesh.capture_state()
    capture = mesh.capture_state
    apply = cmd.do
    calls = []

    def edited(s):
        mesh.vertices[-1].position.setX(8.)
        apply(s)

    def observe():
        result = capture()
        calls.append(result)
        return result

    monkeypatch.setattr(mesh, "capture_state", observe)
    monkeypatch.setattr(cmd, "do", edited)
    history = History(scene)
    assert history.execute(cmd)
    assert calls[0] == first_state and cmd.snapshot is calls[1]
    assert cmd.snapshot != first_state
    assert history.undo()
    assert mesh.vertices[-1].position.x() == 8.


def test_explode_custom_mesh_checkpoint_may_wrap_the_state(monkeypatch):
    scene, command = _prepare(315, True)
    mesh = scene.mesh
    capture = mesh.capture_state
    restore = mesh.restore_state
    initial = capture()

    def custom_capture():
        return {"saved_mesh": capture()}

    def custom_restore(record):
        restore(record["saved_mesh"])

    monkeypatch.setattr(mesh, "capture_state", custom_capture)
    monkeypatch.setattr(mesh, "restore_state", custom_restore)
    h = History(scene)
    assert h.execute(command)
    assert command.snapshot["saved_mesh"] == initial
    # Explode appends new vertices on redo. Only the original entities
    # belong to the restored checkpoint, including their identities.
    after = [(e.a.toTuple(), e.b.toTuple()) for e in mesh.edges]
    assert len(after) == len(initial["edges"]) + 1
    assert h.undo() and capture() == initial
    assert h.redo()
    assert [(e.a.toTuple(), e.b.toTuple()) for e in mesh.edges] == after
    assert h.undo() and capture() == initial

@pytest.mark.parametrize("explode", (False, True))
def test_group_snapshot_exposes_mutable_vectors_even_after_redo(explode):
    scene, cmd = _prepare(320, explode)
    mesh = scene.mesh
    history = History(scene)
    original = mesh.capture_state()
    last = mesh.vertices[-1]
    assert history.execute(cmd)
    assert history.undo() and mesh.capture_state() == original
    assert history.redo()
    assert cmd.snapshot == original and last in cmd.snapshot["vpos"]
    old = cmd.snapshot["vpos"][last]
    old.setX(10.)
    assert history.undo() and last.position.x() == 10.
    assert old is not last.position
