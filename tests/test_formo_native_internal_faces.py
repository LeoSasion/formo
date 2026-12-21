# SPDX-License-Identifier: GPL-3.0-or-later
"""The inspector returns existing faces in original diagnostic order."""

from types import SimpleNamespace

import pytest

from core._native import native
from core.mesh import Face, Vertex
from plugins.solid_inspector import internal_faces


def ring(x=0, size=2):
    return [Vertex([x + a, b, 0]) for a, b in [(0, 0), (size, 0), (size, size), (0, size)]]


def check(faces, *expected):
    before = [(id(f), tuple(map(id, f.loop)), [tuple(map(id, h)) for h in f.hole_loops]) for f in faces]
    for found in (native.inspector_internal_faces(faces), internal_faces(SimpleNamespace(faces=faces))):
        assert len(found) == len(expected)
        assert all(a is b for a, b in zip(found, expected, strict=True))
    assert before == [
        (id(f), tuple(map(id, f.loop)), [tuple(map(id, h)) for h in f.hole_loops]) for f in faces
    ]


def test_identity_hole_groups_and_marked_partitions():
    outside = ring(size=10)
    left, right = ring(1), ring(5)
    a = Face(outside, [left, right])
    a.interior = True
    first = Face(outside, [right, left])
    other = Face(ring(size=10), [ring(1), ring(5)])
    copy = Face(outside[1:] + outside[:1], [left[::-1], right[2:] + right[:2]])
    check([a, first, other, copy], copy)
    a.interior = False
    check([a, first, other, copy], first, copy)
    copy.interior = True
    check([a, first, other, copy], first)
    # Exchanging the outer and hole identities does not create a duplicate.
    check([a, Face(left, [right, outside])])
    # An extra loop on damaged input must not authorize a removal.
    check([Face(outside, [left, right, left]), a])


def test_originals_keep_the_same_vertices_connected_in_different_orders():
    p = [Vertex([x, y, 0]) for x, y in [(0, 0), (4, 0), (4, 4), (0, 4), (1, 2)]]
    other = [p[i] for i in (0, 1, 2, 4, 3)]
    back = [p[i] for i in (1, 0, 4, 3, 2)]
    outer = ring(size=20)
    for block in (lambda walk: Face(walk), lambda walk: Face(outer, [walk])):
        first, second, copy = map(block, (p, other, back))
        faces = [first, second, copy]
        check(faces, copy)
        a, b = native.inspector_duplicate_faces(faces)[0]
        assert a is first and b is copy
        first.interior = True
        check(faces)
        assert native.inspector_duplicate_faces(faces) == [(first, copy)]


@pytest.mark.parametrize("single", [False, True])
def test_repair_keeps_both_concave_boundaries_through_history(single):
    from PySide6.QtGui import QVector3D

    from core.history import History
    from core.scene import Scene
    from plugins.solid_inspector import RepairSolidsCommand, repair_item

    scene = Scene()
    mesh = scene.mesh
    history = History(scene)
    p = [QVector3D(x, y, 0) for x, y in [(0, 0), (4, 0), (4, 4), (0, 4), (1, 2)]]
    first = mesh.add_face(p)
    other = mesh.add_face([p[i] for i in (0, 1, 2, 4, 3)])
    assert not internal_faces(mesh)
    stale = {"kind": "internal", "ents": [other]}
    assert not any(repair_item(mesh, stale).values())
    assert not any(repair_item(mesh, dict(stale, kind="duplicate")).values())
    assert not other.interior and mesh.faces == [first, other]
    copy = mesh.add_face([p[i] for i in (1, 0, 4, 3, 2)])
    assert internal_faces(mesh) == [copy]
    item = {"kind": "internal", "ents": [copy]}
    fix = (lambda m: repair_item(m, item)) if single else None
    cmd = RepairSolidsCommand([mesh], fix)
    assert history.execute(cmd)
    assert cmd.done["duplicates"] == 1
    assert first in mesh.faces and other in mesh.faces and copy not in mesh.faces
    assert history.undo() and mesh.faces == [first, other, copy]
    assert history.redo()
    assert first in mesh.faces and other in mesh.faces and copy not in mesh.faces


def adjacent(points):
    return [
        Face([a, b, Vertex([0, 0, z])]) for a, b in zip(points, points[1:] + points[:1]) for z in (-1, 1)
    ]


def test_only_distinct_faces_contribute_and_every_hole_step_matters():
    outer = ring(size=10)
    hole = ring(1)
    wall = Face(outer, [hole])
    doubled = Face(outer[::-1], [hole])
    panels = adjacent(outer) + adjacent(hole)
    check([wall, doubled, *panels], doubled, wall)
    check([wall, doubled, *panels[:-1]], doubled)
    check([wall, *panels[:-1]])
    panels[-1].interior = True
    check([wall, doubled, *panels], doubled)
    check([wall, wall, wall], wall, wall)


def test_legacy_missing_flag_and_no_partial_output():
    old = SimpleNamespace(loop=ring(), hole_loops=[])
    copy = Face(old.loop)
    check([old, copy], copy)
    check([])
    with pytest.raises(AttributeError):
        native.inspector_internal_faces([old, copy, SimpleNamespace(loop=[])])
    check([old, copy], copy)


def test_raw_links_and_skin_degree_preserve_identity_and_last_row():
    # Equal records are still distinct objects. A marked partition connects
    # orientation components, while a stale incident cannot join an island.
    a, b, other, stale = (SimpleNamespace() for _ in range(4))
    partition = SimpleNamespace(interior=True)
    faces = [a, partition, b, a, other]
    edges = [
        SimpleNamespace(faces=items)
        for items in (
            [a, partition, b],
            [partition, a],
            [partition, partition],
            [b, stale],
            [a, b, stale],
            [stale, other],
            [a, partition],
        )
    ]
    loose, border, over, labels, water = native.inspector_edge_incidence(faces, edges)
    assert len(loose) == 1 and loose[0] is edges[2]
    assert len(border) == 2 and border[0] is edges[1] and border[1] is edges[6]
    assert len(over) == 1 and over[0] is edges[4]
    assert labels == [0, 1, 1, 1, 4] and water is False
    assert native.face_incidence(faces, [e.faces for e in edges], True)[1] == labels
    assert native.inspector_edge_incidence(faces, edges[:1]) == ([], [], [], labels, True)
    assert native.inspector_edge_incidence([], []) == ([], [], [], None, False)


def test_incidence_failure_is_not_swallowed_as_a_missing_flag():
    class Damaged:
        @property
        def interior(self):
            raise ValueError("damaged partition")

    face = SimpleNamespace(interior=False)
    edge = SimpleNamespace(faces=[face, face])
    with pytest.raises(ValueError, match="damaged partition"):
        native.inspector_edge_incidence([face], [edge, SimpleNamespace(faces=[Damaged()])])
    assert native.inspector_edge_incidence([face], [edge]) == ([], [], [], [0], True)
