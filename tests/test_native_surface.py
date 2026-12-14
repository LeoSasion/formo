# SPDX-License-Identifier: GPL-3.0-or-later
"""Translated solids export the same face-first weld as a drawing, without edge buffers."""

import numpy as np
import pytest

from core._native import require
from core.mesh import _KEY_SCALE, _KEY_DECIMALS


def _part(wire=False):
    xyz = [[0., 0., 0.], [.125, 0., 0.], [1., 1., 0.], [0., 1., 0.], [2., 2., 0.]]
    return require().HlrPart.from_rows(xyz, [0, 1, 2, 3], [4],
                                       [[0, 1], [3, 4 if wire else 0]])


def _append(batch, part, x, *, edges=False, scale=_KEY_SCALE):
    pose = np.eye(4).ravel()
    pose[12] = x
    return part.append(batch, pose.tolist(), scale,
                       (10. ** -_KEY_DECIMALS) ** 2, include_edges=edges)


def test_ordinary_rows_match_and_keep_offsets_after_a_declined_part():
    a = require().HlrPlanBatch(4, 2, 1)
    b = require().HlrPlanBatch(4, 2, 1)
    part = _part()
    assert _append(a, _part(wire=True), 0.) is None
    assert _append(a, part, 2.**62) is None
    assert _append(a, part, float("inf")) is None
    with pytest.raises(ValueError, match="weld tolerance"):
        _append(a, part, 0., scale=0.)
    for x in (-.25, 0., 2.5):
        assert _append(a, part, x) == 0
        assert _append(b, part, x, edges=True) == 4
    left, right = a.take(), b.take()
    assert left[0].tobytes() == right[0].tobytes()
    assert left[1:3] == right[1:3] == ([8, 12, 16], [3, 4, 5])
    assert all(len(x) == 0 for x in left[3:])
    assert len(right[3]) == 12


def test_rounded_placement_keeps_the_repeated_face_corner():
    batch = require().HlrPlanBatch(0, 0, 0)
    assert _append(batch, _part(), 2.**25) == 0
    xyz, rings, faces, *_ = batch.take()
    assert (rings, faces) == ([4], [1])
    assert np.array_equal(xyz[0], xyz[1])
    assert np.array_equal(xyz[2], xyz[3])
