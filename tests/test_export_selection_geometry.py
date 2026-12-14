# SPDX-License-Identifier: GPL-3.0-or-later
"""Selection exports preserve weld, material and interleaved edge order."""
from types import SimpleNamespace

import pytest
from PySide6.QtGui import QVector3D as V

from core.mesh import Edge, Face, Vertex
from core.scene import Scene
from scripts.workbench_exchange import scoped_scene


def selected(scene, targets):
    doc = SimpleNamespace(scene=scene, _targets=lambda _: (targets, []))
    return scoped_scene(doc, ["selection"]).mesh


def square(x=0):
    return [V(x, 0, 0), V(x + 1, 0, 0), V(x + 1, 1, 0), V(x, 1, 0)]


def test_scope_holes_and_paint_do_not_alias_sources():
    scene = Scene()
    paint = {"color": [.4, .5, .6], "mat": "shared"}
    scene.open_group_paint = lambda: paint
    hole = [p * .5 + V(.25, .25, 0) for p in reversed(square())]
    panel = scene.mesh.add_face(square(), [hole])
    plain = scene.mesh.add_face(square(1))
    plain.attrs["back"] = {"color": [.1, .25, .7]}
    out = selected(scene, [panel, plain])
    assert len(out.vertices) == 10 and len(out.edges) == 11
    assert out.faces[0].loop[1] is out.faces[1].loop[0]
    assert out.faces[0].holes == [hole]
    assert out.faces[0].attrs["color"] == paint["color"]
    out.faces[0].attrs["color"][1] = .25
    out.faces[1].attrs["back"]["color"][1] = .6
    out.vertices[0].position.setZ(8)
    assert paint["color"][1] == .5 and plain.attrs["back"]["color"][1] == .25
    assert panel.loop[0].position.z() == 0.


@pytest.mark.parametrize("edge_last", [False, True])
def test_scope_explicit_edge_writes_follow_selection_order(edge_last):
    scene = Scene()
    soft = scene.mesh.add_face(square(1))
    hard = scene.mesh.add_face(square())
    source = scene.mesh.find_edge(soft.loop[0], soft.loop[1])
    source.soft = True
    edge = Edge(Vertex(source.a), Vertex(source.b))
    edge.hidden = True
    targets = [hard, soft, edge] if edge_last else [edge, hard, soft]
    out = selected(scene, targets)
    a, b = out.faces[1].loop[:2]
    result = out.find_edge(a, b)
    assert result.hidden and result.soft == (not edge_last)
    assert source.soft and not source.hidden
    assert out.edges[0].hidden == (not edge_last)


@pytest.mark.parametrize("coordinate,error", [(float("inf"), OverflowError),
                                               (float("nan"), ValueError)])
def test_selection_rejects_invalid_vertices(coordinate, error):
    f = Face([Vertex(p) for p in square()])
    f.loop[-1].position.setX(coordinate)
    with pytest.raises(error):
        selected(Scene(), [f])


def test_selection_preserves_positions_outside_i64_grid():
    f = Face([Vertex(V(1.e22, p.x(), p.y())) for p in square()])
    out = selected(Scene(), [f])
    assert out.faces[0].vertices == f.vertices


def test_multiple_source_edges_obey_first_incidence():
    f = Face([Vertex(p) for p in square()])
    a, b = f.loop[:2]
    one, two = Edge(a, b), Edge(b, a)
    a.edges.update([one, two])
    b.edges.update([one, two])
    for flag in (True, False):
        first, second = a.edges
        first.soft, second.soft = flag, not flag
        copy = selected(Scene(), [f]).faces[0]
        assert next(e for e in copy.loop[0].edges if e.other(copy.loop[0]) is copy.loop[1]).soft == flag



def test_external_selection_cannot_inherit_dense_mesh_softness():
    scene = Scene()
    f = scene.mesh.add_face(square())
    other = Scene().mesh
    g = other.add_face(square(1))
    other.find_edge(g.loop[2], g.loop[3]).soft = True
    out = selected(scene, [f, g])
    assert len(out.faces) == 2
    a, b = out.faces[1].loop[2:4]
    assert out.find_edge(a, b).soft
    assert not any(e.soft for e in scene.mesh.edges)
