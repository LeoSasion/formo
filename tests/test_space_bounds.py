# SPDX-License-Identifier: GPL-3.0-or-later
"""IFC candidate boxes use the outer loops in the original room order."""
import math

import numpy as np
import pytest
from PySide6.QtGui import QVector3D

from core._native import native
from core import delivery_workflow as report
from core.mesh import Face, Vertex


def test_ranges_match_per_axis_bounds_with_nonfinite_and_repeated_corners():
    rng = np.random.default_rng(4614)
    parts = []
    for i in range(94):
        rows = rng.uniform(-5, 5, size=(1 + i % 7, 3)).astype(np.float32)
        if i % 4 == 0:
            rows[0 if i % 3 else -1, i % 3] = (math.nan, math.inf, -math.inf)[i % 3]
        parts.append(np.repeat(rows, 2, axis=0))

    def bounds(f):
        return np.array([[f(x) for x in zip(*part.tolist())] for part in parts])

    reference = native.MeetingBoxes(bounds(min), bounds(max))
    packed = native.MeetingBoxes.from_outer_rows(
        np.concatenate(parts), np.cumsum([len(part) for part in parts]).tolist())
    for i in range(len(parts)):
        assert packed.rooms_after(i) == reference.rooms_after(i)


@pytest.mark.parametrize("ends", ([], [0, 3], [2], [1, 1, 3], [2, 1, 3], [4]))
def test_nonempty_ranges_cover_all_corners(ends):
    with pytest.raises(ValueError):
        native.MeetingBoxes.from_outer_rows(np.zeros((3, 3), dtype=np.float32), ends)


def test_check_shape_alignment_and_strides():
    make = native.MeetingBoxes.from_outer_rows
    a = np.empty((3, 4), dtype=np.float32)
    unaligned = np.ndarray((3, 3), dtype=np.float32, buffer=bytearray(37), offset=1)
    for rows in (a, unaligned, a[:, :3], a[::-1, 1:]):
        with pytest.raises(ValueError):
            make(rows, [3])
    assert make(np.empty((0, 3), dtype=np.float32), []) is not None


def _room(x):
    loop = [Vertex(QVector3D(x, 0., 0.)), Vertex(QVector3D(x+1., 1., 1.)),
            Vertex(QVector3D(x+1., 0., 1.))]
    return dict(name="room", faces=[Face(loop)])


def test_empty_room_still_fails_only_when_read():
    a, b, empty = _room(0.), _room(0.), _room(1.)
    empty["faces"].clear()
    pairs = report._room_pairs([a, b, empty])
    assert next(pairs) == (a, b)
    with pytest.raises(ValueError, match="empty"):
        next(pairs)


def test_axis_alias_is_a_live_reader(monkeypatch):
    a, b = _room(0.), _room(2.)
    assert not list(report._room_pairs([a, b]))
    monkeypatch.setattr(QVector3D, "x", QVector3D.y)
    assert list(report._room_pairs([a, b])) == [(a, b)]
