# SPDX-License-Identifier: GPL-3.0-or-later
"""Compact GLB rows keep the same write-time object and normal reads as ordinary corners."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native
from core.mesh import Mesh
from formats.gltf import _corner_batches
from formats.meshexport import SmoothNormals, _add_faces


def _packed(rows, compact):
    return _native.require().gltf_primitive(_corner_batches(rows, False, compact=compact), False)


def _expanded(normal, *points):
    return normal, [(p, None, normal) for p in points]


@pytest.mark.parametrize("back", [False, True])
def test_compact_face_stream_turns_the_back_like_the_original(back):
    mesh = Mesh()
    face = mesh.add_face([V(), V(1, 0, 0), V(1, 1, 0), V(0, 1, 0)])
    if back:
        face.attrs.update(color=(1, 0, 0), back={"color": (0, 0, 1)})

    def collect(compact):
        materials, prims = {}, {}
        _add_faces([(face, face.attrs)], materials, prims, SmoothNormals(), compact=compact)
        assert len(prims) == (2 if back else 1)
        for triangles in prims.values():
            assert [len(t) for t in triangles] == [4 if compact else 2] * 2
        return materials, [(key, _packed(rows, compact)) for key, rows in prims.items()]

    assert collect(True) == collect(False)


@pytest.mark.parametrize("n", [1, 4095, 4096, 4097])
def test_compact_and_expanded_rows_share_normal_across_blocks(n):
    a, b, c = V(), V(1, 0, 0), V(0, 1, 0)

    class Normal:
        calls = 0

        def toTuple(self):
            self.calls += 1
            return 0., 0., 1.

    normal = Normal()
    expanded = _expanded(normal, a, b, c)
    other = _expanded(normal, a, c, b)
    want = _packed([expanded] * n + [other, expanded], False)
    assert normal.calls == 1
    normal.calls = 0
    flat = (normal, a, b, c)
    assert _packed([flat] * n + [other, flat], True) == want
    assert normal.calls == 1


def test_point_reads_wait_until_the_row_is_consumed():
    a, b, c, up = V(), V(1, 0, 0), V(0, 1, 0), V(0, 0, 1)

    def source():
        a.setX(-2.)
        yield up, a, b, c
        a.setX(-4.)
        yield _expanded(up, a, b, c)
        a.setX(-8.)

    want = [_expanded(up, V(-x, 0, 0), b, c) for x in [2., 4.]]
    assert _packed(source(), True) == _packed(want, False)


def test_general_iterator_does_not_accept_broken_records_as_flat_triangles():
    with pytest.raises(ValueError, match="too many values to unpack"):
        _packed([(V(0, 0, 1), V(), V(1, 0, 0), V(0, 1, 0))], False)


def test_compact_error_order_is_normal_before_three_points():
    calls = []

    class Point:
        def __init__(self, name):
            self.name = name

        def toTuple(self):
            calls.append(self.name)
            if self.name == "b":
                raise ValueError("second point")
            return 0., 0., 1.

    with pytest.raises(ValueError, match="second point"):
        _packed([tuple(Point(x) for x in ["n", "a", "b", "c"])], True)
    assert calls == ["n", "a", "b"]
