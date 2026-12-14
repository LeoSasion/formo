# SPDX-License-Identifier: GPL-3.0-or-later
"""Erasing a boundary must include the face just merged across its other sides."""
from itertools import permutations

import pytest
from PySide6.QtGui import QVector3D as V

from core import history
from core.mesh import Face
from core.scene import Scene


def _tile(x, y):
    return [V(x, y, 0), V(x + 1, y, 0), V(x + 1, y + 1, 0), V(x, y + 1, 0)]


def _sides(mesh, loop):
    vertices = [mesh.vertex_at(p) for p in loop]
    return [mesh.find_edge(a, b) for a, b in zip(vertices, vertices[1:] + vertices[:1])]


@pytest.mark.parametrize("phase", ["delete", "redo"])
@pytest.mark.parametrize("order", ["".join(p) for p in permutations("012")])
def test_recycled_face_address_cannot_hide_a_live_boundary_face(monkeypatch, phase, order):
    scene = Scene()
    mesh = scene.mesh
    hist = history.History(scene)
    cells = {(x, y): mesh.add_face(_tile(x, y)) for y in range(5) for x in range(5)}
    sides = _sides(mesh, _tile(0, 3))
    request = [sides[int(i)] for i in order + "3"]
    removed = {(0, 2), (0, 3), (0, 4), (1, 3)}
    survivors = [face for key, face in cells.items() if key not in removed]
    original = mesh.capture_state()

    def recycled_address(obj):
        # The 6-corner intermediate face dies in the second merge. Force
        # reuse of its address by the 10-corner face from the third merge.
        if isinstance(obj, Face) and len(obj.loop) > 4:
            return -6 if reuse and len(obj.loop) == 10 else -len(obj.loop)
        return id(obj)

    def check():
        assert mesh.faces == survivors
        assert len(mesh.vertices) == 36
        assert mesh.edges == [e for e in original["edges"] if e not in request]
        assert all(f in survivors for e in mesh.edges for f in e.faces)

    reuse = phase == "delete"
    monkeypatch.setattr(history, "id", recycled_address, raising=False)
    assert hist.execute(history.EraseSelectionCommand(request))
    check()
    assert hist.undo() and mesh.capture_state() == original
    reuse = phase == "redo"
    assert hist.redo()
    check()
    assert hist.undo() and mesh.capture_state() == original
