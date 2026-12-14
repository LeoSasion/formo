# SPDX-License-Identifier: GPL-3.0-or-later
"""The placement/triangulation boundary accepts packed edge-first streams."""
import numpy as np
import pytest

from core import _native
from core.mesh import _KEY_SCALE, _KEY_DECIMALS
from formats.meshexport import _MIN_TRI_AREA


def _triangles(world, start=2, sizes=(4,), counts=(1,), scale=_KEY_SCALE,
               tol2=(10. ** -_KEY_DECIMALS) ** 2):
    return _native.require().placed_triangle_positions(
        world, start, sizes, counts, scale, tol2,
        "libstdc++", _MIN_TRI_AREA)


def _stream():
    return np.array([[.0000005, -0., 0], [1, 1, 0], [0., 0., 0.],
                     [1, 0, 0], [1, 1, 0], [0, 1, 0]], np.float32)


def test_edge_points_take_precedence_and_unused_wires_emit_nothing():
    world = _stream()
    out = _triangles(world)
    assert out.shape == (2, 3, 3)
    assert out.dtype == np.float32
    assert out.tobytes() == world[[0, 3, 4, 0, 4, 5]].tobytes()
    assert _triangles(world, 6, (), ()).shape == (0, 3, 3)
    assert _triangles(world[:0], 0, (), ()).shape == (0, 3, 3)


@pytest.mark.parametrize("bad", [
    {"start": 1}, {"start": 8}, {"sizes": (-1,)}, {"sizes": (2 ** 63 - 1,)},
    {"counts": (0,)}, {"counts": (2,)}, {"sizes": (3,)},
    {"scale": 0}, {"scale": np.nan}, {"tol2": -1.0},
])
def test_bad_boundary_rings_or_tolerance_rejected(bad):
    with pytest.raises(ValueError):
        _triangles(_stream(), **bad)


def test_strided_unaligned_or_wrong_width_buffers():
    data = np.empty(1 + 6 * 3 * 4, np.uint8)
    odd = data[1:].view(np.float32).reshape(6, 3)
    assert not odd.flags.aligned
    for world in (_stream()[::-1], np.zeros((6, 4), np.float32), odd):
        with pytest.raises(ValueError):
            _triangles(world)


@pytest.mark.parametrize("x", [np.inf, -np.inf, np.nan, 2. ** 63, -(2. ** 63)])
def test_unrepresentable_cells_require_the_world_mesh(x):
    world = _stream()
    world[0, 0] = x
    assert _triangles(world) is None
