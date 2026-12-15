# SPDX-License-Identifier: GPL-3.0-or-later
"""Retained placement indices must not expose any writable snapshot storage."""
import numpy as np
import pytest

from core import _native
from formats.meshexport import _MIN_TRI_AREA


def test_triangle_arrays_keep_first_signed_zeros_and_snapshot_order():
    native = _native.require()
    points = np.array([[-0., 0., 0.], [2., 0., -0.], [0., 2., 0.]])
    edges = np.array([[0, 1], [1, 2], [2, 0]], np.int64)
    args = edges, np.array([0, 1, 2], np.int64), np.array([3], np.int64), np.array([1], np.int64)
    a = native.placement_snapshot(points, *args, "msvc", _MIN_TRI_AREA, None)
    b = native.placement_snapshot(points * 2., *args, "msvc", _MIN_TRI_AREA, a)
    rows = native.PlacementSnapshot.triangle_positions
    assert rows([]).shape == (0, 3, 3)
    both = rows([a, b, a])
    want = np.array([points, points * 2., points], dtype=np.float32)
    assert both.shape == want.shape
    assert both.tobytes() == want.tobytes()
    both[:] = 9.
    points[:] = 8.
    assert rows([a, b, a]).tobytes() == want.tobytes()
    with pytest.raises(TypeError):
        rows([a, object()])
