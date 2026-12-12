# SPDX-License-Identifier: GPL-3.0-or-later
"""Plane ownership, local containment and orientation during group edits."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native, topology
from core.history import AddFaceCommand, RebuildPlaneFacesCommand, _covering_faces, _plane_owners
from core.scene import Scene


def square(x, y, size):
    return [V(x, y, 0), V(x + size, y, 0), V(x + size, y + size, 0), V(x, y + size, 0)]


@pytest.mark.parametrize("qt_projection", [False, True])
def test_plane_ownership_matches_edit_triangles(monkeypatch, qt_projection):
    if qt_projection:
        monkeypatch.setattr(_native, "qt_hypot", lambda **kwargs: None)
    mesh = Scene().mesh
    ring = mesh.add_face(square(0, 0, 5)[::-1], [square(1, 1, 2)])
    inner = mesh.add_face(square(1, 1, 2)[:3])
    mesh.add_face(square(0, 0, 1))
    mesh.add_face([V(6, 0, 0), V(9, 0, 0), V(7, 1, 0), V(6, 3, 0)])
    probes = [V(x / 4, y / 4, 0) for x in range(40) for y in range(22)]
    old = [(f.triangulate(), f) for f in mesh.faces]
    expected = [hit[1] if hit else None for hit in _covering_faces(old, probes)]
    assert _plane_owners(mesh.faces, probes) == expected
    assert _plane_owners(mesh.faces, [V(.5, .5, 0), V(2, 1.2, 0), V(1.2, 2, 0)]) == [
        ring, inner, None]
    assert _plane_owners([], probes) == [None] * len(probes)
    assert _plane_owners(mesh.faces, []) == []


@pytest.mark.parametrize("normal", [V(0, 0, 1), V(1, 0, 0), V(1, 2, 3)])
def test_new_outer_face_contains_tilted_inner_loop_and_undo(normal):
    from core.triangulate import plane_axes

    u, v = plane_axes(normal)

    def loop(x, y, size):
        return [u * p.x() + v * p.y() for p in square(x, y, size)]

    scene = Scene()
    inner = scene.mesh.add_face(loop(1, 1, 1))
    distant = scene.mesh.add_face(loop(1, 10, 1))
    cmd = AddFaceCommand(loop(0, 0, 4))
    cmd.do(scene)
    assert cmd.face.hole_loops == [inner.loop]
    assert not distant.holes
    cmd.undo(scene)
    assert scene.mesh.faces == [inner, distant]


def test_uniform_new_normals_still_respect_mixed_old_winding():
    scene = Scene()
    mesh = scene.mesh
    a, b = square(0, 0, 1), square(1, 0, 1)
    mesh.add_face(a)
    old = mesh.add_face(b[::-1])
    footprint = topology.winding_footprint(mesh)
    mesh.remove_face(old)
    mesh.add_face(b).attrs["mat"] = "oak"
    topology.heal_overlapping_faces(mesh, footprint=footprint)
    assert [f.normal().z() for f in mesh.faces] == [1., -1.]
    assert mesh.faces[-1].attrs["mat"] == "oak"


def test_shared_vertices_classified_once_and_rechecked_after_move(monkeypatch):
    scene = Scene()
    mesh = scene.mesh
    original = [mesh.add_face(square(i, 0, 1)) for i in range(4)]
    cmd = RebuildPlaneFacesCommand(V(), V(0, 0, 1))
    calls = []
    classify = cmd._on_plane
    monkeypatch.setattr(cmd, "_on_plane", lambda p: calls.append(p) or classify(p))
    cmd.do(scene)
    assert len(calls) == len(mesh.vertices)
    assert cmd.rebuilt == 4
    cmd.undo(scene)
    assert mesh.faces == original
    for vertex in mesh.vertices:
        vertex.position.setZ(1.)
    cmd.do(scene)
    assert mesh.faces == original
