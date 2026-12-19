# SPDX-License-Identifier: GPL-3.0-or-later
"""Boolean attribution follows pick order and splits only broken source runs."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import solids
from core._native import native
from core.mesh import Mesh


def test_coverage_checks_both_ends_and_preserves_global_source_order():
    target = [((0., 0., 0.), (1., 0., 0.))]
    assert native.solid_edge_sources([], target, 1e-7) == [-1]
    assert native.solid_edge_sources(target, [], 1e-7) == []
    src = [((i, -1., -1.), (i, 1., 1.)) for i in range(-64, 65)]
    assert native.solid_edge_sources(src, target, 1e-7) == [-1]
    src.insert(9, ((5., 0., 0.), (-5., 0., 0.)))
    src += target
    assert native.solid_edge_sources(src, target, 1e-7) == [9]
    with pytest.raises((TypeError, ValueError)):
        native.solid_edge_sources(src, [((0., 0.), (0., 0.))], 0.)


def test_broken_runs_hidden_tags_and_coincident_candidates():
    src = solids._Sources()
    src.flagged = [
        ((0., 0., 0.), (8., 0., 0.), (0, 75), "first", True),
        ((0., 0., 0.), (8., 0., 0.), (1, 75), "second", False),
        ((8., 0., 0.), (9., 0., 0.), (1, 75), "second", False),
        ((9., 0., 0.), (9., 1., 0.), None, "hidden", True),
    ]
    mesh = Mesh()
    a = mesh.add_edge(V(0., 0., 0.), V(1., 0., 0.))
    b = mesh.add_edge(V(2., 0., 0.), V(1., 0., 0.))
    c = mesh.add_edge(V(7., 0., 0.), V(8., 0., 0.))
    d = mesh.add_edge(V(8., 0., 0.), V(9., 0., 0.))
    e = mesh.add_edge(V(9., 0., 0.), V(9., 1., 0.))
    other = mesh.add_edge(V(1., 0., 0.), V(1., 2., 0.))
    solids._carry_edge_flags(mesh, src)
    assert a.curve == b.curve
    assert None not in {a.curve, c.curve, d.curve}
    assert len({a.curve, c.curve, d.curve}) == 3
    assert all(x.layer == "first" and x.hidden for x in (a, b, c))
    assert d.layer == "second" and not d.hidden
    assert e.layer == "hidden" and e.hidden and e.curve is None
    assert other.layer is None and not other.hidden and other.curve is None


def test_three_edges_of_the_same_curve_meeting_at_a_vertex_break_the_run():
    ends = [V(1., 0., 0.), V(0., 1., 0.), V(0., 0., 1.)]
    mesh = Mesh()
    src = solids._Sources()
    for p in ends:
        mesh.add_edge(V(), p)
        src.flagged.append((V().toTuple(), p.toTuple(), (0, 1), None, False))
    solids._carry_edge_flags(mesh, src)
    assert all(edge.curve is not None for edge in mesh.edges)
    assert len({edge.curve for edge in mesh.edges}) == 3


def test_world_placement_runs_once_per_operand_and_checks_all_first(monkeypatch):
    from PySide6.QtGui import QMatrix4x4
    from core.group import Group

    def cube(x):
        g = Group()
        pts = [V(i, j, k) for k in (0, 1) for i, j in ((0, 0), (1, 0), (1, 1), (0, 1))]
        for ids in ((0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4),
                    (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)):
            g.mesh.add_face([pts[i] for i in ids])
        g.xform = QMatrix4x4()
        g.xform.translate(x, 0., 0.)
        return g

    original = solids.world_mesh
    placed = []

    def tracked(g):
        placed.append(g)
        return original(g)

    monkeypatch.setattr(solids, "world_mesh", tracked)
    a, b = cube(.25), cube(.75)
    _, (out,) = solids.run(solids.UNION, [a, b])
    assert placed == [a, b]
    assert solids.solid_volume(out) == pytest.approx(1.5)

    def bad(*args):
        pytest.fail("boolean invoked before rejecting a bad operand")

    monkeypatch.setattr(solids, "_to_manifold", bad)
    with pytest.raises(solids.SolidError, match="not a solid"):
        solids.run(solids.UNION, [a, b, Group()])


def test_boolean_buffers_first_corner_and_empty_face_numbering():
    import numpy as np

    a, b, c = (-0., 0., 0.), (2., 0., 0.), (0., 3., 0.)
    p, t, f = native.solid_triangles([[], [(a, b, c)], [], [(b, (0., 0., 0.), c)]], 7)
    assert np.signbit(p[0, 0])
    assert p.dtype == np.float64
    assert t.dtype == f.dtype == np.uint32
    assert p.tolist() == [list(a), list(b), list(c)]
    assert t.tolist() == [[0, 1, 2], [1, 0, 2]]
    assert f.tolist() == [8, 10]
    p, t, f = native.solid_triangles([], 0)
    assert p.shape == t.shape == (0, 3) and f.shape == (0,)
    with pytest.raises(ValueError, match="face id"):
        native.solid_triangles([[], []], 2**32 - 1)
    with pytest.raises((TypeError, ValueError)):
        native.solid_triangles([[(a, b)]], 0)


@pytest.mark.parametrize("calibrated", [False, True])
def test_validating_the_shell_shares_its_cuts_with_the_boolean(calibrated):
    import numpy as np
    from core._native import qt_hypot
    from core.orient import _face_shape, _project_faces

    mesh = Mesh()
    mesh.add_face([V(1000, 0, 7), V(1010, 0, 7), V(1010, 2, 7), V(1000, 2, 7)],
                  [[V(1001, .25, 7), V(1002, .25, 7), V(1001, 1., 7)]])
    mesh.add_face([V(1000, 0, 7), V(1001, .25, 7), V(1002, .25, 9)])
    mesh.add_face([V(1000, 0, 1), V(1001, 2, 1), V(1002, 0, 1), V(1001, .2, 1)])
    mesh.add_face([V(1000, 0, 7), V(1000, 0, 7)])
    shapes = [_face_shape(f) for f in mesh.faces]
    formula = qt_hypot() if calibrated else None
    projection = None if formula else _project_faces(mesh.faces)
    volume, actual = native.solid_shell(shapes, 9, formula, projection)
    assert volume == native.shell_totals(shapes, True, formula, projection)[2]
    expected = native.solid_triangles(
        [[tuple(p.toTuple() for p in tri) for tri in f.triangulate()] for f in mesh.faces], 9)
    for a, b in zip(actual, expected):
        assert a.shape == b.shape and a.dtype == b.dtype
        assert a.tobytes() == b.tobytes()
    with pytest.raises(ValueError, match="projection"):
        native.solid_shell(shapes, 9, None, np.zeros((1, 2)))


def test_custom_provider_keeps_distinct_double_vertices():
    a, b, c = (1., 0., 0.), (1. + 2. ** -35, 0., 0.), (1., 1., 0.)
    points, tris, _ = native.solid_triangles([[(a, b, c)]], 0)
    assert points[1, 0] == b[0] and tris.tolist() == [[0, 1, 2]]


def test_winding_batches_keep_separate_world_origin_reductions():
    import numpy as np

    rng = np.random.default_rng(743107)
    inputs = []
    expected = []
    for n in (1, 0, 15, 16, 11, 134, 54, 187, 8200, 9, 8000, 192, 4):
        v = rng.normal(size=(50, 3)).astype("f4").astype("f8") + 10000.
        t = rng.integers(0, len(v), size=(n, 3), dtype="u4")
        for triangles in (t, t[:, ::-1].copy(), np.concatenate([t, t[:, ::-1]])):
            a, b, c = (v[triangles[:, j]] for j in range(3))
            expected.append(np.einsum("ij,ij->i", a, np.cross(b, c)).sum() < 0)
            inputs.append((None, None, (v, triangles, None)))
    assert list(solids._inward(inputs)) == expected


@pytest.mark.parametrize("calibrated", [False, True])
def test_a_straight_corner_is_locked_by_a_turn_on_another_ring(calibrated, monkeypatch):
    from core import _native

    if not calibrated:
        monkeypatch.setattr(_native, "qt_hypot", lambda **kwargs: None)
    else:
        _native.qt_hypot()
    p = V(1., 0., 0.)
    base = [V(0., 0., 0.), p, V(2., 0., 0.), V(0., 1., 0.)]
    other = [V(1., .00000001, 0.), V(1., 1., 0.), V(2., 0., 0.)]
    solids._drop_collinear([(base, [other], {}, [])])
    assert len(base) == 4 and base[1] is p
    solids._drop_collinear([(base, None, {}, [])])
    assert len(base) == 3 and p not in base
    with pytest.raises(ValueError, match="measurements"):
        native.solid_ring_edits([[p.toTuple()]], 1e-9, None, [])


def test_internal_source_number_does_not_escape_the_boolean():
    source = solids._Sources()
    source.soft_pairs.add((8, 11))
    a, b, c, d = V(), V(1., 0., 0.), V(1., 1., 0.), V(1., 1., 1.)
    first = {"material": "one"}
    loops = [([a, b, c], first, 8), ([c, b, d], {"material": "two"}, 11)]
    g = solids._group_from_loops(loops, source, "two triangles", None)
    seam, = [e for e in g.mesh.edges if len(e.faces) == 2]
    assert seam.soft
    assert [face.attrs for face in g.mesh.faces] == [first, {"material": "two"}]
    assert all("_solid_src" not in f.attrs for f in g.mesh.faces)
    assert first == {"material": "one"}
