# SPDX-License-Identifier: GPL-3.0-or-later
"""Temporary error recovery must give the same public snapshot as a retained edit."""
import struct

import pytest
from PySide6.QtGui import QVector3D as V

from core.history import AddEdgeCommand, CommandRejected, History, SnapshotMutation
from core.mesh import Mesh
from core.scene import Scene


def panel(size):
    scene = Scene()
    mesh = scene.mesh
    face = mesh.add_face([V(), V(6, 0, 0), V(6, 6, 0), V(0, 6, 0)],
                         [[V(1, 1, 0), V(1, 3, 0), V(3, 3, 0), V(3, 1, 0)]])
    face.attrs.update(layer="East", mat="Wood", opacity=0.3)
    mesh.edges[0].material = {"mat": "Foil"}
    for j in range(size - len(mesh.vertices)):
        mesh.vertex(V(8 + j, -0., -1.e-43))
    assert len(mesh.vertices) == size
    return scene


def bits(vertices):
    return b"".join(struct.pack("=fff", *v.position.toTuple()) for v in vertices)


@pytest.mark.parametrize("size", (8, 127, 128, 513))
@pytest.mark.parametrize("error", (CommandRejected, RuntimeError))
def test_recovery_after_in_place_edits(size, error, monkeypatch):
    scene = panel(size)
    mesh = scene.mesh
    history = History(scene)
    monkeypatch.setattr(history, "_log_failure", lambda *args: None)
    before = mesh.capture_state()
    raw = bits(mesh.vertices)

    class Broken(AddEdgeCommand):
        def do(self, scene):
            super().do(scene)
            mesh.vertices[-3].position.setX(42.)
            mesh.vertices[0].edges.clear()
            mesh.edges[0].faces.clear()
            mesh.edges[-1].soft = True
            mesh.edges[0].material = {"mat": "Glass"}
            mesh.faces[0].interior = True
            mesh.faces[0].loop.reverse()
            mesh.faces[0].hole_loops[0].clear()
            mesh.faces[0].attrs.clear()
            mesh.clear()
            raise error("broken edit")

    assert not history.execute(Broken(V(-3, 0, 0), V(-5, 0, 0)))
    assert not history.undo_stack and not history.redo_stack
    assert "broken edit" in (history.last_error or history.last_rejected)
    assert mesh.capture_state() == before and bits(mesh.vertices) == raw


def test_dynamic_request_gets_a_full_snapshot_in_original_order():
    scene = panel(400)
    history = History(scene)
    mesh = scene.mesh
    before = mesh.capture_state()

    class Retain(AddEdgeCommand):
        @property
        def uses_rollback_snapshot(self):
            mesh.vertices[-1].position.setX(-30.)
            return True

        def do(self, scene, *, _rollback_snapshot=None):
            self.guard = _rollback_snapshot
            super().do(scene)

    cmd = Retain(V(), V(-1, 0, 0))
    assert history.execute(cmd)
    assert cmd.guard == before and list(cmd.guard) == list(before)
    assert all(type(p) is V and v.position is not p for v, p in cmd.guard["vpos"].items())
    mesh.restore_state(cmd.guard)
    assert mesh.capture_state() == before


def test_retained_state_and_override_keep_the_public_api(monkeypatch):
    scene = panel(384)
    history = History(scene)
    mesh = scene.mesh
    public = mesh.capture_state
    calls = []

    def capture():
        state = public()
        calls.append(state)
        return state

    monkeypatch.setattr(mesh, "capture_state", capture)
    assert history.execute(AddEdgeCommand(V(), V(-1, 0, 0)))
    assert len(calls) == 1 and type(calls[0]["vpos"]) is dict
    cmd = SnapshotMutation(lambda sc: sc.mesh.add_edge(V(), V(-2, 0, 0)))
    assert history.execute(cmd)
    assert len(calls) == 3 and history.undo()
    assert mesh.capture_state() == calls[1]
    assert history.redo() and public() == calls[2]


def test_rollback_snapshot_is_idempotent():
    mesh = panel(1024).mesh
    state = mesh._capture_state(transient=True)
    normal = mesh.capture_state()
    assert Mesh.rollback_snapshot(state) == normal
    assert Mesh.rollback_snapshot(state) == normal
    assert Mesh.rollback_snapshot(None) is None


def test_guard_uses_vector_copy_semantics_even_for_subclasses_and_nan_payloads():
    class Alternate(V):
        def toTuple(self):
            return (10., 20., 30.)

    mesh = panel(128).mesh
    first = mesh.vertices[0]
    first.position = Alternate(-4., 5., 6.)
    quiet = struct.unpack("=f", struct.pack("=I", 0xffc12345))[0]
    mesh.vertices[1].position = V(float("inf"), -float("inf"), quiet)
    expected = mesh.capture_state()
    guard = Mesh.rollback_snapshot(mesh._capture_state(transient=True))
    assert guard["vpos"][first] == expected["vpos"][first] == V(-4., 5., 6.)
    for i in range(2):
        vertex = mesh.vertices[i]
        raw = struct.pack("=fff", *expected["vpos"][vertex].toTuple())
        assert struct.pack("=fff", *guard["vpos"][vertex].toTuple()) == raw

def test_packed_positions_preserve_order_and_do_not_alias_the_mesh():
    import numpy as np
    from core._native import require

    batch = require().checkpoint_positions
    mesh = panel(256).mesh
    a, b = mesh.vertices[:2]
    mesh.vertices[-1].position = V(-0., 2**-149, 3.4e38)
    rows = mesh.vertices + [b, a, a]
    expected = bits(rows)
    data = batch(rows, V)
    assert data.dtype == np.float32
    assert data.flags.c_contiguous and data.shape == (259, 3)
    assert data.tobytes() == expected
    a.position.setX(12.)
    assert data.tobytes() == expected
    assert batch([], V).shape == (0, 3)
    with pytest.raises(AttributeError):
        batch([a, None], V)
