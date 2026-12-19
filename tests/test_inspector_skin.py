# SPDX-License-Identifier: GPL-3.0-or-later
"""Orientation checks must distinguish doubled walks from non-manifold edges."""
import pytest

from core._native import native


@pytest.mark.parametrize(("rings", "expected"), [
    ([], 0), ([[]], 0), ([[1], [1]], 1), ([[1, 2]], 0),
    ([[1, 2, 3], [3, 2, 1]], 0), ([[1, 2, 3], [3, 1, 2]], 3),
    ([[1, 2, 3], [1, 2, 4]], 1), ([[1, 2, 3], [1, 2, 4], [1, 2, 5]], 0),
])
def test_winding_conflicts(rings, expected):
    assert native.winding_conflicts(rings) == expected


def test_winding_sums_are_separate_from_reference_relative_volume():
    import numpy as np
    from PySide6.QtGui import QVector3D as V
    from core._native import qt_hypot

    tri = np.array([[[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                    [[2., 0., 0.], [0., 0., 1.], [0., 1., 0.]],
                    [[0., 1., 0.], [0., 0., 1.], [1., 0., 0.]]], dtype=np.float32)
    for mode in (qt_hypot(), None):
        inward, volume = native.skin_moments(tri, [1, 0, 1, 1], [0, 2, 1, 0], mode, qt_vector=V)
        assert inward == [False, True, True]
        assert volume == native.shell_volume(tri.astype(np.float64))
        with pytest.raises(ValueError, match="component"):
            native.skin_moments(tri, [1, 2], [0, 2], mode, qt_vector=V)
        with pytest.raises(ValueError, match="component"):
            native.skin_moments(tri, [2], [0], mode, qt_vector=V)


def test_inspector_shares_the_same_triangle_batch(monkeypatch):
    from PySide6.QtGui import QVector3D as V
    from core import bim, orient
    from core.mesh import Mesh
    from plugins.solid_inspector import inspect_mesh

    mesh = Mesh()
    parts = [[V(x + dx, y, z) for z in (0, 1)
              for x, y in ((0, 0), (1, 0), (1, 1), (0, 1))]
             for dx in (0., 2., 100.)]
    for ring in [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4),
                 (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)]:
        for points in parts:
            mesh.add_face([points[i] for i in ring])
    volume = bim.face_set_volume(mesh.faces)
    before = mesh.capture_state()
    calls = []
    original = orient.triangulate_face_indices

    def record(shapes, **kwargs):
        calls.append(list(shapes))
        return original(shapes, **kwargs)

    monkeypatch.setattr(orient, "triangulate_face_indices", record)
    monkeypatch.setattr(bim, "face_set_volume", lambda *_: pytest.fail("measured the skin twice"))
    result = inspect_mesh(mesh)
    assert calls == [mesh.faces]
    assert result["volume"] == volume
    assert not result["reversed"] and result["watertight"]
    assert mesh.capture_state() == before
