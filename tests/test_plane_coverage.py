# SPDX-License-Identifier: GPL-3.0-or-later
"""Old-face ownership during whole-mesh and single-plane rebuilds."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native
from core.history import (
    RebuildPlanarFacesCommand, RebuildPlaneFacesCommand, _covering_faces,
    _point_in_tri,
)
from core.scene import Scene


def test_owner_order_empty_sliver_overlap_and_shared_boundary():
    a, b, c, d = V(), V(1, 0, 0), V(0, 1, 0), V(1, 1, 0)
    left = ([(a, a, c), (a, b, c)], {"name": "left"})
    right = ([(d, c, b)], {"name": "right"})
    old = [([], {}), left, right, ([(a, c, b)], {})]
    hits = _covering_faces(old, [V(.5, .5, 0), V(.75, .75, 0),
                                 V(.1, .1, 0), V(-1, 0, 0)])
    assert hits == [left, right, left, None]
    assert _covering_faces([], [a]) == [None]
    assert _covering_faces(old, []) == []


def test_sliver_and_distance_thresholds():
    a, b, c = V(), V(1, 0, 0), V(0, 1, 0)
    assert not _point_in_tri(a, a, V(1e-6, 0, 0), V(0, 1e-6, 0))
    assert _point_in_tri(a, a, V(1e-6, 0, 0), V(0, 1.000001e-6, 0))
    assert not _point_in_tri(a, a, b, V(.5, 1e-9, 0))
    assert _point_in_tri(a, a, b, V(.5, 1.0000001e-9, 0))
    assert _point_in_tri(V(.5, -9.9e-8, 0), a, b, c)
    assert not _point_in_tri(V(.5, -1.01e-7, 0), a, b, c)
    assert _point_in_tri(V(.2, .2, 2), a, c, b)


@pytest.mark.parametrize("hypot", ["msvc", "libstdc++", "libc++", None])
def test_large_batch_indices_and_query_order(hypot):
    hits = _native.native.covering_triangles
    tri = [0., 0., 0., 1., 0., 0., 0., 1., 0.]
    coords = tri * 1024
    assert hits(coords, [.5, .5, 0., 2., 0., 0.] * 512, hypot) == [0, -1] * 512
    with pytest.raises(ValueError):
        hits(tri[:-1], [], hypot)
    with pytest.raises(ValueError):
        hits(tri, [1., 2.], hypot)


@pytest.mark.parametrize("whole", [False, True])
def test_split_inherits_attrs_and_orientation_then_undo(whole):
    scene = Scene()
    m = scene.mesh
    a, b, c, d = V(), V(1, 0, 0), V(1, 1, 0), V(0, 1, 0)
    f = m.add_face([a, d, c, b])
    f.attrs["label"] = "floor"
    m.add_edge(a, c)
    cmd = (RebuildPlanarFacesCommand() if whole else
           RebuildPlaneFacesCommand(a, V(0, 0, 1)))
    for _ in range(2):
        cmd.do(scene)
        assert len(m.faces) == 2
        for part in m.faces:
            assert part.attrs["label"] == "floor"
            assert part.normal().z() < 0
        cmd.undo(scene)
        assert m.faces == [f]
        assert f.attrs["label"] == "floor"
