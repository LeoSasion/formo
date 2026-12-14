# SPDX-License-Identifier: GPL-3.0-or-later
"""Make Group resolves all equal outer rings before considering free edges."""
import pytest
from PySide6.QtGui import QVector3D as V

from core.history import History, MakeGroupCommand
from core.scene import Scene


@pytest.mark.parametrize("component", [False, True])
def test_all_equal_rings_holes_shared_edges_and_redo(component):
    scene = Scene()
    m = scene.mesh
    a, b, c, d = V(), V(8, 0, 0), V(8, 8, 0), V(0, 8, 0)
    r, s, t = V(2, 3, 0), V(4, 5, 0), V(6, 3, 0)
    outer = m.add_face([a, b, c, d], [[r, s, t]])
    outer.attrs["mat"] = "Cedar"
    # An unselected duplicate still matches by its outer vertex set.
    other = m.add_face([c, b, a, d])
    shared = m.add_face([b, a, V(5, -1, 1)])
    live = m.find_edge(*outer.loop[:2])
    explicit = m.add_edge(V(-7, -2, 0), V(-5, -1, 0))
    bridge = m.add_edge(b, r)
    unselected = m.add_edge(s, V(-2, -1, 0))
    unselected.soft = True
    scene.selection.update([outer, other, shared, live, explicit, bridge, unselected])
    source = m.capture_state()
    refs = m.vertices, m.edges, m.faces, m._registry
    history = History(scene)
    cmd = MakeGroupCommand([outer], [explicit, live], component=component)
    assert history.execute(cmd)
    group = cmd.group
    assert m.faces == [shared]
    assert unselected in m.edges and unselected.soft
    assert live in m.edges and live.faces == [shared]
    assert explicit not in m.edges and bridge not in m.edges
    assert group.mesh.faces[0].attrs["mat"] == "Cedar"
    assert len(group.mesh.faces[0].hole_loops) == 1
    after = m.capture_state()
    for _ in range(3):
        assert history.undo() and m.capture_state() == source
        assert scene.groups == []
        assert live.faces == [outer, other, shared]
        assert history.redo() and m.capture_state() == after
        assert scene.groups == [group]
        assert all(a is b for a, b in zip(refs, (m.vertices, m.edges, m.faces, m._registry)))


def test_moved_mesh_is_matched_by_current_positions_against_saved_geometry():
    scene = Scene()
    m = scene.mesh
    face = m.add_face([V(), V(1, 0, 0), V(0, 1, 0)])
    cmd = MakeGroupCommand([face], [])
    m.move_vertex(face.loop[0], V(0, 0, 3))
    before = m.capture_state()
    cmd.do(scene)
    assert m.faces == [face] and m.capture_state() == before
    cmd.undo(scene)
    assert m.capture_state() == before


def test_free_edges_must_be_explicit_or_between_grouped_corners():
    scene = Scene()
    m = scene.mesh
    a, b, c = V(), V(1, 0, 0), V(2, 0, 0)
    first = m.add_edge(a, b)
    middle = m.add_edge(b, c)
    last = m.add_edge(c, V(3, 0, 0))
    cmd = MakeGroupCommand([], [first, last])
    before = m.capture_state()
    cmd.do(scene)
    assert m.edges == [middle]
    cmd.undo(scene)
    assert m.capture_state() == before

def test_cut_query_matches_in_mesh_order_and_validates_inputs():
    import numpy as np
    from core._native import require

    query = require().GroupCutQuery
    a, b, c, d = (0., 0., 0.), (1., 0., 0.), (1., 1., 0.), (2., 3., 0.)
    q = query([[a, b, c]], [d], [(b, (4., 0., 0.))], 4)
    corners = np.asarray([a, b, c, d, c, b, a], dtype="f4")
    for _ in range(2):
        assert q.faces(corners, [0, 3, 4, 7]) == [0, 2]
        assert q.faces(corners[::-1], [0, 3, 4, 7]) == [0, 2]
        assert q.free_edges([(d, b), (b, (5., 0., 0.)), ((4., 0., 0.), b)]) == [0, 2]
    for offsets in ([], [1, 7], [0, 8], [0, 5, 2, 7]):
        with pytest.raises(ValueError):
            q.faces(corners, offsets)
    with pytest.raises(ValueError):
        q.faces(corners[:, :2], [0, 7])
    with pytest.raises(ValueError):
        query([], [], [], 9)

@pytest.mark.parametrize("component", [False, True])
def test_boundary_plan_preserves_loose_paint_holes_and_order(component):
    scene = Scene()
    m = scene.mesh
    a, b, c, d = V(2, 2, 3), V(8, 2, 3), V(8, 8, 3), V(2, 8, 3)
    h = [V(3, 3, 3), V(3, 4, 3), V(5, 3, 3)]
    face = m.add_face([a, b, c, d], [h])
    face.attrs["mat"] = "Pine"
    shared = m.add_face([b, a, V(5, 2, 5)])
    first, hole = m.edges[0], m.edges[4]
    # Both endpoints were part of the boundary plan, but the line wasn't.
    diagonal = m.add_edge(a, c)
    wire = m.add_edge(d, V(4, 9, 12))
    first.soft, first.curve = True, 17
    first.material = {"mat": "Gold", "color": [.2, .5, .8]}
    hole.hidden = True
    diagonal.layer = "Inlay"
    wire.material = {"mat": "Walnut"}
    command = MakeGroupCommand([face, shared], [diagonal, wire], component=component)
    first.material["color"][1] = .8
    before = m.capture_state()
    command.do(scene)
    parent = command.group.mesh
    assert parent.faces[0].attrs["mat"] == "Pine"
    assert len(parent.faces[0].hole_loops) == 1
    assert parent.edges[0].faces == parent.faces
    assert parent.edges[0].soft and parent.edges[0].curve == 17
    assert parent.edges[0].material["color"] == [.2, .5, .8]
    assert parent.edges[4].hidden
    assert parent.edges[-2].layer == "Inlay"
    assert parent.edges[-1].material == wire.material
    assert parent.edges[-1].material is not wire.material
    assert all(v is not w for v in parent.vertices for w in before["vertices"])
    command.undo(scene)
    assert m.capture_state() == before
    command.do(scene)
    assert parent is command.group.mesh


def test_group_strict_region_path_keeps_invalid_point_errors():
    scene = Scene()
    face = scene.mesh.add_face([V(), V(1, 0, 0), V(0, 1, 0)])
    face.loop[1].position.setX(float("nan"))
    cmd = MakeGroupCommand([face], [])
    with pytest.raises(ValueError):
        cmd.do(scene)
    assert not scene.groups and scene.mesh.faces == [face]
