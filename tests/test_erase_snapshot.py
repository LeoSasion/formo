# SPDX-License-Identifier: GPL-3.0-or-later
"""Erase snapshots retain vertex and incidence identity on rollback and replay."""
import pytest
from PySide6.QtGui import QVector3D as V

from core._native import native
from core.history import EraseSelectionCommand, History
from core.scene import Scene


def _grid(n=16):
    scene = Scene()
    m = scene.mesh
    for j in range(n):
        for i in range(n):
            face = m.add_face([V(i, j, -0.), V(i+1, j, 0.),
                               V(i+1, j+1, 0.), V(i, j+1, 0.)])
            if i % 4 == 1:
                face.attrs["layer"] = "Walls"
    return scene, m, History(scene)


def test_restore_the_same_objects_and_fields_through_three_redos():
    scene, m, h = _grid()
    faces = m.faces[4::16]
    v = m.vertices[-1]
    prev = v.position
    before = m.capture_state()
    cmd = EraseSelectionCommand([], faces)
    assert cmd.snapshot is None
    assert h.execute(cmd)
    after = m.capture_state()
    for _ in range(3):
        assert type(cmd._snapshot["vpos"]) is native.PositionSnapshot
        v.position.setY(300.)
        assert h.undo()
        assert m.capture_state() == before and v.position is not prev
        assert h.redo() and m.capture_state() == after
    assert h.undo()
    assert m.capture_state() == before


def test_public_snapshot_vector_map_and_face_fields_are_mutable_copies():
    s, m, h = _grid()
    v = m.vertices[-1]
    before = m.capture_state()
    cmd = EraseSelectionCommand([], m.faces[:5])
    assert h.execute(cmd)
    view = cmd.snapshot
    assert type(view["vpos"]) is dict and view is cmd.snapshot and view == before
    view["vpos"][v].setY(-55.)
    view["face_state"][-1][2]["layer"] = "Other"
    assert v.position.y() != -55.
    assert "layer" not in m.faces[-1].attrs
    assert h.undo()
    assert v.position.y() == -55.
    assert m.faces[-1].attrs["layer"] == "Other"
    assert cmd.snapshot is view and v.position is not view["vpos"][v]
    assert h.redo() and h.undo()
    assert cmd.snapshot is not view


@pytest.mark.parametrize("when", ["before", "between"])
def test_a_custom_restore_sees_the_public_dictionary(monkeypatch, when):
    s, m, h = _grid()
    cmd = EraseSelectionCommand([], [m.faces[0]])
    seen = []
    restore = m.restore_state

    def custom(snapshot):
        seen.append(snapshot)
        assert type(snapshot["vpos"]) is dict
        restore(snapshot)

    if when == "before":
        monkeypatch.setattr(m, "restore_state", custom)
    assert h.execute(cmd)
    if when == "between":
        monkeypatch.setattr(m, "restore_state", custom)
    assert h.undo() and seen == [cmd.snapshot]


def test_failed_branch_preserves_existing_redo_and_the_entire_mesh(tmp_path, monkeypatch):
    s, m, h = _grid()
    h.error_log = str(tmp_path / "expected-erase.log")
    prev = EraseSelectionCommand([], [m.faces[-1]])
    assert h.execute(prev) and h.undo()
    state = m.capture_state()
    erase = EraseSelectionCommand([], m.faces[:5])
    detach = m._detach_face
    called = []

    def fail(face):
        detach(face)
        called.append(face)
        if len(called) == 3:
            raise RuntimeError("partial erase")

    with monkeypatch.context() as ctx:
        ctx.setattr(m, "_detach_face", fail)
        assert not h.execute(erase)
    assert "partial erase" in h.last_error
    assert m.capture_state() == state
    assert not h.undo_stack and h.redo_stack == [prev]
    assert h.redo() and h.undo() and m.capture_state() == state
    assert h.execute(erase) and not h.redo_stack
    assert h.undo() and m.capture_state() == state


def test_custom_capture_and_small_edits_keep_the_public_shape(monkeypatch):
    for n in (3, 15):
        scene, m, h = _grid(n)
        before = m.capture_state()
        seen = []
        if n == 15:
            def capture():
                seen.append(True)
                return before
            monkeypatch.setattr(m, "capture_state", capture)
        cmd = EraseSelectionCommand([], [m.faces[1]])
        assert h.execute(cmd)
        assert type(cmd._snapshot["vpos"]) is dict
        assert cmd.snapshot == before
        assert h.undo() and h.redo() and h.undo()
        if n == 15:
            assert seen == [True, True]

def test_a_dynamic_coordinate_is_copied_without_asking_for_an_extra_tuple():
    s, m, h = _grid()
    # An isolated vertex participates in the rollback but is never a corner.
    v = m.vertex(V(888., -3., 8.))
    reads = []

    def changed():
        reads.append("read")
        return 333., 0., 0.

    v.position.toTuple = changed
    cmd = EraseSelectionCommand([], [m.faces[18]])
    assert h.execute(cmd)
    assert cmd.snapshot["vpos"][v] == V(888., -3., 8.)
    assert h.undo()
    # The original T-junction sweep reads every vertex once. Taking the
    # undo snapshot must not call the override a second time.
    assert reads == ["read"] and v.position == V(888., -3., 8.)


def test_hooks_installed_on_mesh_after_erase_receive_a_public_copy(monkeypatch):
    s, m, h = _grid()
    cmd = EraseSelectionCommand([], [m.faces[18]])
    assert h.execute(cmd)
    cls = type(m)
    old = cls.restore_state
    called = []

    def hook(mesh, state):
        called.append(state)
        assert type(state["vpos"]) is dict
        assert all(type(row) is tuple for row in state["edge_state"])
        old(mesh, state)

    monkeypatch.setattr(cls, "restore_state", hook)
    assert h.undo() and called == [cmd.snapshot]
