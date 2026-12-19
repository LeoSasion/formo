# SPDX-License-Identifier: GPL-3.0-or-later
"""Calibrated drawing plane checks agree with the live geometry visitor."""
import itertools
import math

import numpy as np
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native, mesh, topology


def _packed():
    key = _native.qt_hypot()
    if key is None:
        pytest.skip("Qt supplies plane vectors on this platform")
    return key


def _faces(loops):
    return [mesh.Face([mesh.Vertex(V(*xyz)) for xyz in ring]) for ring in loops]


def _native_plane(loops):
    rows = np.asarray([p for ring in loops for p in ring], np.float32).reshape(-1, 3)
    starts = np.cumsum([0, *map(len, loops)]).tolist()
    return _native.require().flat_face_normals(rows, starts, _packed(),
                                            topology._PLANAR_TOLERANCE) is not None


def _live(loops):
    m = mesh.Mesh()
    m.faces = _faces(loops)
    assert len(m.faces) < 128
    return topology._mesh_is_flat(m)


def test_dot_rounding_oblique_anchors_and_overflow():
    t = [(0., 0., 0.), (1., 0., -1.), (0., 1., -1.)]
    q = (0., 1., -.99)
    assert _native_plane([t, t[:2] + [q]])
    assert not _native_plane([t, [q] + t[:2]])
    huge = [(0., 0., 0.), (1e20, 0., 0.), (0., 1e20, 0.)]
    assert _native_plane([huge])
    assert not _native_plane([huge, huge])
    far = [(1e8, 1., -1e8), (100000016., 1., -100000016.), (1e8, 17., -100000016.)]

    def narrow(x):
        return [(x, 0., 0.), (x-5/16384, 1., 0.), (x-3/16384, 0., 1.)]

    for case in [[t, far], [narrow(0.), narrow(.0010000000474974513)]]:
        for order in itertools.permutations(range(3)):
            loops = [[tuple(p[i] for i in order) for p in ring] for ring in case]
            assert _native_plane(loops) == _live(loops)


def test_angular_and_distance_cutoffs_match_qt_on_each_side():
    def around(x):
        n = np.asarray([x], np.float32).view(np.int32)[0]
        return (np.arange(n-5, n+6, dtype=np.int32).view(np.float32)).tolist()

    base = [(0., 0., 0.), (1., 0., 0.), (0., 1., 0.)]
    for a in around(math.sqrt(1/.999**2 - 1.)):
        for d in around(.001):
            for sign in (1., -1.):
                z = d * sign
                loop = [(0., 0., z), (1., 0., z), (0., 1., a + z)]
                for other in [loop, loop[::-1]]:
                    assert _native_plane([base, other]) == _live([base, other])


def test_boundaries_and_degenerate_loops():
    assert _native_plane([])
    for n in (1, 2, 3, 7):
        loop = [(0., 0., -0.)] * n
        assert _native_plane([loop, loop])
        assert not _native_plane([loop, [(0., 0., .25)]])


@pytest.mark.parametrize("starts", [[], [2, 3], [0, 0, 3], [0, 4], [0, 3, 2, 3]])
def test_corrupt_loop_tables_are_rejected(starts):
    with pytest.raises(ValueError, match="face plane loops"):
        _native.require().flat_face_normals(np.zeros((3, 3), np.float32),
                                         starts, "libstdc++", 1.e-3)


def test_plane_positions_must_be_packed():
    unaligned = np.empty(37, np.uint8)[1:].view(np.float32).reshape(3, 3)
    for points in [unaligned, np.empty((3, 4), np.float32),
                   np.empty((3, 3), np.float32)[::-1]]:
        with pytest.raises(ValueError, match="face plane loops"):
            _native.require().flat_face_normals(points, [0, 3], "libstdc++", 1.e-3)


def test_live_early_exit_calibration_and_custom_faces(monkeypatch):
    _packed()
    m = mesh.Mesh()
    ring = [(0., 0., 0.), (1., 0., 0.), (0., 1., 0.)]
    m.faces = _faces([ring] * 180)
    native = _native.require()
    original = native.flat_face_normals
    calls = []

    def check(*args):
        calls.append(len(args[0]))
        return original(*args)

    monkeypatch.setattr(native, "flat_face_normals", check)
    assert topology._mesh_is_flat(m)
    m.faces[-1].loop[0].position.setZ(2.)
    assert not topology._mesh_is_flat(m)
    assert calls == [540, 540]
    m.faces[1].loop[0].position.setZ(1.)
    assert not topology._mesh_is_flat(m)
    assert calls == [540, 540]
    m.faces[1].loop[0].position.setZ(0.)

    class ScriptFace(mesh.Face):
        def normal(self):
            return V(1., 0., 0.)

    m.faces[-1] = ScriptFace(m.faces[0].loop)
    assert not topology._mesh_is_flat(m)
    m.faces[-1] = mesh.Face(m.faces[0].loop)
    monkeypatch.setattr(_native, "qt_hypot", lambda **kw: None)
    assert topology._mesh_is_flat(m)
    assert calls == [540, 540]
