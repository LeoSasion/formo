# SPDX-License-Identifier: GPL-3.0-or-later
"""A stacked-face merge keeps one input; a later erase must still see it."""
import pytest
from PySide6.QtGui import QVector3D as V

from core.history import EraseSelectionCommand, History
from core.scene import Scene


def _square(low, high):
    return [V(low, low, 0), V(high, low, 0), V(high, high, 0), V(low, high, 0)]


def _edge(mesh, a, b):
    return mesh.find_edge(mesh.vertex_at(a), mesh.vertex_at(b))


@pytest.mark.parametrize("indexed", [False, True], ids=["merge-first", "index-first"])
@pytest.mark.parametrize("next_edge", ["none", "outer", "hole"])
def test_surviving_face_remains_live_in_the_segment_index(indexed, next_edge):
    scene = Scene()
    mesh = scene.mesh
    hist = History(scene)
    outer = _square(0, 4)
    inner = _square(1, 2)
    lower = mesh.add_face(outer, [inner])
    upper = mesh.add_face(outer, [inner])
    lower.attrs = {"material": "brick"}
    request = []
    if indexed:
        # An unrelated boundary forces the lazy index to be built first.
        other = _square(6, 7)
        mesh.add_face(other)
        request.append(_edge(mesh, *other[:2]))
    request.append(_edge(mesh, *outer[:2]))
    if next_edge == "outer":
        request.append(_edge(mesh, *outer[1:3]))
    elif next_edge == "hole":
        request.append(_edge(mesh, *inner[:2]))
    original = mesh.capture_state()

    def check():
        if next_edge == "outer":
            assert not mesh.faces
        else:
            assert mesh.faces == [lower]
            assert lower.attrs == {"material": "brick"}
            assert len(lower.hole_loops) == (1 if next_edge == "none" else 0)
        if next_edge != "none":
            assert request[-1] not in mesh.edges
        for face in mesh.faces:
            for loop in [face.loop, *face.hole_loops]:
                for u, v in zip(loop, loop[1:] + loop[:1]):
                    edge = mesh.find_edge(u, v)
                    assert edge is not None and edge.faces == [face]
        assert all(f in mesh.faces for e in mesh.edges for f in e.faces)

    assert hist.execute(EraseSelectionCommand(request))
    check()
    for _ in range(2):
        assert hist.undo() and mesh.capture_state() == original
        assert mesh.faces[:2] == [lower, upper]
        assert hist.redo()
        check()
