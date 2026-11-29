# SPDX-License-Identifier: GPL-3.0-or-later

import numpy as np
import pytest
from PySide6.QtGui import QVector3D

from core.orient import _pack_lists


@pytest.mark.parametrize("mask, expected", [
    (None, [2, 1, 0, 1, 1]),
    ([False, True, False], [1, 0, 0, 1, 1]),
    ([False, False, False], [0, 0, 0, 0, 0]),
])
def test_batched_crossings_match_each_ray(mask, expected):
    # Catch misses, a ray along the plane, and a hit on a triangle vertex.
    packed = _pack_lists([
        [(QVector3D(0, 0, z), QVector3D(2, 0, z), QVector3D(0, 2, z))]
        for z in (-1, 1, 2)
    ])
    query = packed.rust_index()
    mask = None if mask is None else np.asarray(mask)
    rays = np.array([(0, 0, 1), (0, 0, -1), (1, 0, 0), (1, 0, 1), (-0.25, -0.25, 1)])
    origin = (0.25, 0.25, 0)
    assert query.crossings(origin, rays, mask) == expected
    assert query.crossings(origin, rays[:0], mask) == []
    assert _pack_lists([]).rust_index().crossings((0, 0, 0), rays) == [0] * len(rays)
