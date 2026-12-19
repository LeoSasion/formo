# SPDX-License-Identifier: GPL-3.0-or-later
"""First-use order, edge attributes and identity of placed component meshes."""

import numpy as np
import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core.group import Group, _bulk_placement_rows, np_affine, transformed_mesh
from core.history import ChangeAxesCommand, History
from core.mesh import Edge, Mesh
from core.scene import Scene


def _square(x=0., y=0., size=2.):
    return [V(x, y, 0.), V(x + size, y, 0.), V(x + size, y + size, 0.), V(x, y + size, 0.)]


def test_mirrored_small_part_keeps_hole_order_and_painted_wires():
    source = Mesh()
    # The first edge predates the face. The small-part contract orders faces
    # first, then introduces loose wires, in source edge order.
    wire = source.add_edge(V(0., 0., 0.), V(0., 0., 3.))
    wire.soft, wire.curve, wire.hidden, wire.layer = True, 44, True, "old"
    wire.material = {"mat": "line", "color": [.3, .4, .5]}
    face = source.add_face(_square(), [_square(.2, .2, .5), _square(1., 1., .5)])
    face.attrs["mat"] = "front"
    # A stale nested hole can survive in an edited source file.
    face.hole_loops.append([source.vertex(p) for p in _square(.3, .3, .1)])
    transform = QMatrix4x4()
    transform.translate(2.25, -3., 8.)
    transform.rotate(27., 1., 0., 1.)
    transform.scale(-1., .7, 1.5)

    copied = transformed_mesh(source, transform)
    first, = copied.faces
    assert first.vertices == [transform.map(p) for p in face.vertices[::-1]]
    assert first.holes == [[transform.map(p) for p in ring[::-1]] for ring in face.holes[:2]]
    assert first.attrs == face.attrs and first.attrs is not face.attrs
    assert list(copied._registry.values()) == copied.vertices
    assert copied.vertices[:4] == first.loop and len(copied.vertices) == 13
    assert len(copied.edges) == 13
    assert all(e.faces == [first] for e in copied.edges[:-1])
    last = copied.edges[-1]
    assert last.v0 is first.loop[-1] and last.v1 is copied.vertices[-1]
    assert last.soft and last.curve == 44 and not last.faces
    assert not last.hidden and last.layer == wire.layer == "old"
    assert last.material == wire.material and last.material["color"] is not wire.material["color"]
    assert len(face.holes) == 3 and wire.hidden and wire.layer == "old"


def test_edge_flags_follow_the_final_weld_registry_and_source_order():
    src = Mesh()
    # X=.000051 initially probes the previous cell. The third point later
    # claims its cell. Edge lookup must use the final registration.
    for x in (-4., 5.1, 14.9):
        src.add_face([V(x, 0., 0.), V(0., 1., 0.), V(1., 2., 0.)])
    second = src.find_edge(*src.faces[1].loop[:2])
    second.material = {"mat": "late cell"}
    last = src.find_edge(*src.faces[2].loop[:2])
    last.soft = True
    duplicate = Edge(last.v1, last.v0)
    duplicate.curve = 123
    src.edges.append(duplicate)
    transform = QMatrix4x4()
    transform.scale(.00001, 1., 1.)
    copy = transformed_mesh(src, transform)

    a, b, c = copy.faces
    assert a.loop[0] is b.loop[0] and a.loop[0] is not c.loop[0]
    assert a.loop[1] is b.loop[1] is c.loop[1]
    early = copy.find_edge(*a.loop[:2])
    late = copy.find_edge(*c.loop[:2])
    assert early.faces == [a, b] and early.material is None
    assert late.faces == [c] and late.material == second.material
    assert not late.soft and late.curve == 123
    assert list(copy._registry.values()) == copy.vertices


@pytest.mark.parametrize("count", [0, 1, 2])
def test_wire_only_or_singular_placements(count):
    mesh = Mesh()
    for i in range(count):
        mesh.add_edge(V(i, 0., 0.), V(i + 1, 0., 0.)).soft = True
    copy = transformed_mesh(mesh, QMatrix4x4())
    assert len(copy.edges) == count and all(e.soft for e in copy.edges)
    squash = QMatrix4x4()
    squash.scale(0., 1., 1.)
    copy = transformed_mesh(mesh, squash)
    assert len(copy.vertices) == int(count > 0) and not copy.edges
    assert not copy.faces and len(mesh.edges) == count


def test_irregular_region_replays_early_points_and_keeps_empty_rings():
    mesh = Mesh()
    mesh.add_face(_square())
    mesh.add_face([], [[]])
    mesh.add_face([V(1.e16, 1., 0.), V(3., 0., 0.), V(5., 0., 0.)])
    copy = transformed_mesh(mesh, QMatrix4x4())
    assert copy._mut_serial == mesh._mut_serial + 1  # resplit_curves
    assert list(copy._registry) == list(mesh._registry)
    assert [(f.vertices, f.holes) for f in copy.faces] == [(f.vertices, f.holes) for f in mesh.faces]
    assert [(e.a, e.b) for e in copy.edges] == [(e.a, e.b) for e in mesh.edges]


@pytest.mark.parametrize("face_count", [253, 254])
def test_bulk_threshold_and_vertex_gather_preserve_row_order(face_count):
    src = Mesh()
    for _ in range(face_count):
        src.add_face(_square())
    src.edges[0].hidden = True
    transform = QMatrix4x4()
    transform.translate(9., 11., -2.)
    transform.rotate(33., 1., -2., .5)
    transform.scale(-1.3, .8, 1.1)
    e, f, sizes, counts = _bulk_placement_rows(src, transform)
    rot, trans = np_affine(transform)
    order = [p for edge in src.edges for p in (edge.a, edge.b)]
    order += [p for face in src.faces for p in reversed(face.vertices)]
    expected = np.array([p.toTuple() for p in order], np.float64) @ rot.T + trans
    assert np.concatenate((e, f)).tobytes() == expected.tobytes()
    assert counts == [1] * face_count and sizes == [4] * face_count
    result = transformed_mesh(src, transform)
    assert len(result.vertices) == len(result.edges) == 4
    assert len(result.faces) == face_count
    assert all(edge.faces == result.faces for edge in result.edges)
    if face_count == 254:  # 2 * 4 + 4 * 254 == 1024
        assert result.edges[0].hidden
        assert result.faces[0].loop == result.vertices[::-1]
    else:
        assert not any(edge.hidden for edge in result.edges)
        assert result.faces[0].loop == result.vertices


def test_publish_temporary_geometry_refreshes_shared_lists_and_restores_old_identity():
    mesh = Mesh()
    original = mesh.add_face(_square())
    snap = mesh.capture_state()
    containers = mesh.vertices, mesh.edges, mesh.faces, mesh._registry
    serial = mesh._mut_serial
    mesh._displaced[(1, 2, 3)] = [mesh.vertices[0]]
    mesh._chunk_dirty = mesh._attrs_dirty = False
    built = Mesh()
    edited = built.add_face(_square(8.))
    edited.attrs["layer"] = "new"
    mesh.adopt_geometry(built)
    assert mesh._mut_serial == serial + 1 and mesh._attrs_dirty and mesh._chunk_dirty
    assert not mesh._displaced and mesh.faces == [edited]
    assert all(mesh.registers(v) for v in edited.loop)
    assert all(edge.faces == [edited] for edge in mesh.edges)
    with pytest.raises(ValueError):
        mesh.adopt_geometry(mesh)
    mesh.restore_state(snap)
    assert mesh.faces == [original] and list(mesh._registry.values()) == original.loop
    assert all(x is y for x, y in zip(containers, (mesh.vertices, mesh.edges, mesh.faces, mesh._registry)))


def test_changing_axes_and_history_keep_the_shared_definition():
    mesh = Mesh()
    mesh.add_face(_square())
    scene = Scene()
    first, other = Group(mesh), Group(mesh)
    scene.groups.extend([first, other])
    for i, group in enumerate(scene.groups):
        group.xform = QMatrix4x4()
        group.xform.translate(10. * i, 2., 0.)
    frame = QMatrix4x4()
    frame.translate(7., -4., 3.)
    history = History(scene)
    objects = mesh.vertices, mesh.edges, mesh.faces, mesh._registry

    def world():
        return [[g.xform.map(p) for p in g.mesh.faces[0].vertices] for g in (first, other)]

    before = world()
    for action in (lambda: history.execute(ChangeAxesCommand(first, frame)), history.undo, history.redo):
        assert action()
        assert first.mesh is other.mesh is mesh and world() == before
        assert all(x is y for x, y in zip(objects, (mesh.vertices, mesh.edges, mesh.faces, mesh._registry)))
