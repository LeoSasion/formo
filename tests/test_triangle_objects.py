# SPDX-License-Identifier: GPL-3.0-or-later
"""The corner adapter preserves aliases, duplicates and empty faces."""
import numpy as np
import pytest
from core._native import native


def test_triangle_objects():
    a, b = object(), object()
    corners = [a, b, a]
    indices = np.array([[0, 2, 1], [1, 2, 2]], np.uint32)
    offsets = np.array([0, 1, 1, 2], np.uintp)
    assert native.triangle_objects(corners, indices, offsets) == [
        [(a, a, b)], [], [(b, a, a)]]
    assert native.triangle_objects([], indices[:0], offsets[:1]) == []


@pytest.mark.parametrize("bad", ["shape", "offsets", "index", "missing", "order", "strides", "alignment"])
def test_invalid_indices_rejected(bad):
    rows = np.zeros((2, 3), np.uint32)
    offsets = np.array([0, 2], np.uintp)
    if bad == "shape":
        rows = np.zeros((2, 2), np.uint32)
    elif bad == "offsets":
        offsets = np.array([0, 3], np.uintp)
    elif bad == "index":
        rows[1, 2] = 1
    elif bad == "missing":
        offsets = offsets[:0]
    elif bad == "order":
        offsets = np.array([0, 2, 1, 2], np.uintp)
    elif bad == "strides":
        rows = rows[::-1]
    else:
        rows = np.zeros(25, np.uint8)[1:].view(np.uint32).reshape(2, 3)
    exc = IndexError if bad == "index" else ValueError
    reason = "list index out of range" if bad == "index" else "triangle"
    with pytest.raises(exc, match=reason):
        native.triangle_objects([None], rows, offsets)


def test_workbench_and_export_share_signed_and_unsigned_offsets():
    from formats.meshexport import triangles_by_face

    corners = [object(), object(), object()]
    indices = np.array([[0, 1, 2]], np.uint32)
    ends = np.array([0, 0, 1], np.uintp)
    from types import SimpleNamespace
    from core.mesh import Face

    faces = [Face([]), Face([SimpleNamespace(position=p) for p in corners])]
    want = {faces[0]: [], faces[1]: [tuple(corners)]}
    for offsets in (ends, ends.view(np.intp)):
        assert triangles_by_face(faces, indices, offsets) == want
