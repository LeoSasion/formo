# SPDX-License-Identifier: GPL-3.0-or-later
"""Extension-owned deletion hooks keep receiving editable rollback dictionaries."""
import pytest
from PySide6.QtGui import QVector3D as V

from core.history import EraseSelectionCommand, History
from core.mesh import Mesh, Vertex
from core.scene import Scene


@pytest.fixture
def scene():
    s = Scene()
    for i in range(144):
        x, y = i % 12, i // 12
        s.mesh.add_face([V(x, y, 0.), V(x+1, y, 0.), V(x+1, y+1, 0.), V(x, y+1, 0.)])
    return s


@pytest.mark.parametrize("target", ["instance", "class"])
def test_custom_delete_receives_the_complete_rollback_dictionary(scene, monkeypatch, target):
    mesh = scene.mesh
    h = History(scene)
    cmd = EraseSelectionCommand([], [mesh.faces[9]])
    before = mesh.capture_state()
    called = []
    original = EraseSelectionCommand.do

    def hook(self, model, *, _rollback_snapshot=None):
        called.append((_rollback_snapshot["vpos"], _rollback_snapshot["face_state"][0][1]))
        return original(self, model, _rollback_snapshot=_rollback_snapshot)

    if target == "instance":
        monkeypatch.setattr(cmd, "do", hook.__get__(cmd))
    else:
        monkeypatch.setattr(EraseSelectionCommand, "do", hook)
    assert h.execute(cmd)
    assert h.undo() and mesh.capture_state() == before
    assert len(called) == 1
    positions, holes = called[0]
    assert type(positions) is dict and positions == before["vpos"]
    assert holes == []


def test_capture_class_hook_observes_an_editable_snapshot(scene, monkeypatch):
    modes = []
    original = Mesh._capture_state

    def capture(self, *, transient):
        modes.append(transient)
        return original(self, transient=transient)

    monkeypatch.setattr(Mesh, "_capture_state", capture)
    h = History(scene)
    cmd = EraseSelectionCommand([], [scene.mesh.faces[8]])
    assert h.execute(cmd)
    assert h.undo() and h.redo()
    assert modes and all(mode is False for mode in modes)


def test_vertex_hash_observes_both_original_maps_on_single_capture(scene, monkeypatch):
    mesh = scene.mesh
    point = mesh.vertex(V(900, 900, 900))
    hits = []
    original = Vertex.__hash__

    def track(self):
        if self is point:
            hits.append(None)
        return original(self)

    monkeypatch.setattr(Vertex, "__hash__", track)
    cmd = EraseSelectionCommand([])
    mesh.capture_state()
    expected = len(hits)
    assert expected == 2
    hits.clear()
    cmd.do(scene)
    # A detached vertex is not used by any ring. The edit still
    # snapshots its position and incident edges before pruning.
    assert len(hits) >= expected
