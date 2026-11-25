# SPDX-License-Identifier: GPL-3.0-or-later

import numpy as np
import pytest
from PySide6.QtGui import QVector3D

from core.orient import _pack_lists, _ParityQuery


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
    query = _ParityQuery(QVector3D(0.25, 0.25, 0), packed,
                         None if mask is None else np.asarray(mask))
    rays = [QVector3D(0, 0, 1), QVector3D(0, 0, -1), QVector3D(1, 0, 0),
            QVector3D(1, 0, 1), QVector3D(-0.25, -0.25, 1)]
    assert query.crossings_many(rays) == [query.crossings(ray) for ray in rays] == expected
    assert query.crossings_many([]) == []
    assert _ParityQuery(QVector3D(), _pack_lists([])).crossings_many(rays) == [0] * len(rays)
