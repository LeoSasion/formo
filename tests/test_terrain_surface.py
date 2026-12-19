# SPDX-License-Identifier: GPL-3.0-or-later
"""Local terrain edits keep the identities and flags of the old boundaries."""
import pytest
from PySide6.QtGui import QVector3D as V

from core.mesh import Mesh
from core.terrain_mesh import _Ground


def test_retriangulation_softens_only_edges_added_to_the_mesh():
    m = Mesh()
    a, b, c = V(0, 0, 1), V(3, 0, 1), V(0, 3, 1)
    center = V(1, 1, 1)
    old = m.add_face([a, b, c])
    old.attrs = {"color": [0.4, 0.3, 0.1]}
    # The first spoke already exists as a separate hard edge.
    spoke = m.add_edge(a, center)
    spoke.hidden = True
    spoke.layer = "Survey"
    spoke.curve = m.next_curve_id()
    flags = [(e, e.hidden, e.layer, e.curve, e.soft) for e in m.edges]
    surface = _Ground(m, (-1, -1, 4, 4), 0.)
    made = surface._replace(old, [[a, b, center], [b, c, center], [c, a, center]])
    assert m.faces == made and surface.faces == set(made)
    assert [(e, e.hidden, e.layer, e.curve, e.soft) for e in m.edges[:len(flags)]] == flags
    assert len(m.edges) == len(flags) + 2
    assert all(e.soft and len(e.faces) == 2 for e in m.edges[len(flags):])
    assert all(f.attrs == old.attrs and f.attrs is not old.attrs for f in made)
    assert len(spoke.faces) == 2 and not spoke.soft

@pytest.mark.parametrize("calibrated", [False, True])
def test_ground_face_filter_uses_outer_ring_and_original_normal(calibrated):
    from core import _native
    from core.mesh import Face, Vertex
    from core.terrain_mesh import UPWARD

    o, a, b = V(), V(1, 0, 0), V(0, 1, 0)
    loops = [[o, a, b], [o, b, a], [o, o, o], [a], [o, a],
             [o, V(1, 0, 19.97), b], [o, V(1, 0, 19.98), b],
             [V(9, 8, 3), V(10, 8, 3), V(9, 9, 3)]]
    faces = [Face([Vertex(p) for p in ring]) for ring in loops]
    coords = [[p.toTuple() for p in ring] for ring in loops]
    h = _native.qt_hypot() if calibrated else None
    for left in (0., 1., 1.000001):
        want = []
        for j, face in enumerate(faces):
            box = _Ground._fbox(face)
            if face.normal().z() > UPWARD and box[2] >= left and box[0] <= 2.:
                want.append((j, box))
        assert _native.require().terrain_faces(coords, (left, -1., 2., 2.),
                                               UPWARD, h, qt_vector=V) == want


def test_ground_empty_face_raises_the_same_error_as_the_original_extrema():
    from core.mesh import Face

    m = Mesh()
    m.faces.append(Face([]))
    with pytest.raises(ValueError) as expected:
        min([])
    with pytest.raises(ValueError) as found:
        _Ground(m, (0., 0., 1., 1.), .1)
    assert found.value.args == expected.value.args

def test_plan_contacts_keep_endpoints_and_original_edge_order():
    from core._native import native

    p = (0., 0., 0.)
    a, b = (0., 1., 9.), (1., 0., 3.)
    rows = native.terrain_intersections((0., 0., 1., 1.), [(a, b), (b, a), (p, a), (p, p)])
    assert rows == [(0, .5, .5), (1, .5, .5), (2, 0., 0.)]


def test_plan_projection_uses_the_nearest_point_but_keeps_the_unclipped_parameter():
    from core._native import native

    p, b = (0., 0., 0.), (1., 0., 2.)
    points = [(-1., -2.), (2., 4.), (.25, -.75)]
    assert native.terrain_projections([(p, b)], points) == [
        (-1., -1., -2.), (2., 1., 4.), (.25, 0., -.75)]
    assert native.terrain_projections([(p, p), (p, b)], points[:2]) == [
        (0., -1., -2.), (2., 1., 4.)]
    with pytest.raises(ValueError):
        native.terrain_projections([], points)

def test_group_brush_failure_restores_the_edited_group_before_propagating(monkeypatch):
    from core.scene import Scene
    from core.terrain_mesh import DeformTerrainCommand, grid_terrain, terrain_group

    scene = Scene()
    group = terrain_group(*grid_terrain(V(), V(3., 3., 0.), 1.))
    scene.groups.append(group)
    m = group.mesh
    before = m.capture_state()
    cmd = DeformTerrainCommand(m, V(1., 1., 1.), 2., .5)

    def fail():
        m.place_vertex(m.vertices[0], V(8., 5., 3.))
        raise RuntimeError("brush interrupted")

    monkeypatch.setattr(cmd, "apply", fail)
    with pytest.raises(RuntimeError, match="brush interrupted"):
        cmd.do(scene)
    assert m.capture_state() == before


def test_brush_reuses_connectivity_until_a_quad_folds():
    from core.scene import Scene
    from core.terrain_mesh import DeformTerrainCommand, grid_terrain, terrain_group

    for fold in (True, False):
        scene = Scene()
        group = terrain_group(*grid_terrain(V(), V(3., 3., 0.), 1.))
        scene.groups.append(group)
        m = group.mesh
        if fold:
            m.add_face([V(0., 0., 0.), V(-1., 0., 0.),
                        V(-1., -1., 0.), V(0., -1., 0.)])
        before = m.capture_state()
        cmd = DeformTerrainCommand(m, V(), .5, 1.)
        cmd.do(scene)
        after = m.capture_state()
        assert (len(m.faces) > len(before["faces"])) == fold
        assert (cmd._before["face_state"] is cmd._after["face_state"]) == (not fold)
        cmd.undo(scene)
        assert m.capture_state() == before
        cmd.do(scene)
        assert m.capture_state() == after

def test_native_brush_includes_threshold_and_preserves_local_order():
    from core._native import native
    from core.terrain_mesh import falloff

    assert native.terrain_lifts([(0, 0, 15), (0, 2, 0), (0, 0, -5)],
                                (0, 0, 0), 2., 4., 1e-9) == [
        (0, V(0, 0, 1e-9).z()), (2, V(0, 0, 1e-9).z())]
    assert native.terrain_lifts([(0, 0, 0)], (0, 0, 0), 2., 4., .99e-9) == []
    with pytest.raises(ValueError):
        falloff(1e308, 1.1e308)


def test_brush_api_checks_integer_radius_before_converting_to_double():
    import math
    from core.terrain_mesh import deform_offsets, falloff

    with pytest.raises(ValueError):
        falloff(float(2**1023), 2**1023 + 1)
    assert falloff(None, 0.) == 0.
    m = Mesh()
    v = m.vertex(V(2.**54, 0., 0.))
    lifts = deform_offsets(m, V(), 2**54 + 1, math.inf)
    assert math.isnan(lifts[v].z())
    assert deform_offsets(m, V(), 0., None) == {}
