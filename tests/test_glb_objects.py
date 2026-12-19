# SPDX-License-Identifier: GPL-3.0-or-later
"""Corner packing must consume a live stream in order and across blocks."""
import struct

import pytest
from PySide6.QtGui import QVector3D as V

from core._native import native
from formats.gltf import _corner_batches


def test_consumes_reused_point_before_advancing_the_iterator():
    n = V(0, 0, 1)

    def moving():
        p = V()
        tri = (n, [(p, None, n)] * 3)
        for x in range(4):
            p.setX(x)
            yield tri

    packed = native.gltf_primitive(_corner_batches(moving(), False), False)
    assert packed[0] == b"".join(struct.pack("<3f", x, 0, -0.) for x in range(4))
    assert struct.unpack("<12I", packed[3]) == tuple(i for i in range(4) for _ in range(3))


def test_one_normal_read_across_packed_blocks():
    class Counted:
        reads = 0

        def toTuple(self):
            self.reads += 1
            return 0., 0., float(self.reads)

    n = Counted()
    a = (V(), None, n)
    tris = [(None, [a] * 3)] * 4097
    batches = list(_corner_batches(tris, False))
    assert list(map(len, batches)) == [3 * 4096, 3]
    assert n.reads == 1
    packed = native.gltf_primitive(iter(batches), False)
    assert packed[1] == struct.pack("<3f", 0., 1., -0.)


def test_corner_threshold_with_individual_rows():
    n = V(0, 0, 1)
    a = (V(), None, n)
    tris = [(None, [a])] * (3 * 4097)
    assert list(map(len, _corner_batches(tris, False))) == [3 * 4096, 3]


def test_first_error_does_not_advance_the_stream():
    def broken():
        yield None, [(V(), None, None)] * 3
        raise AssertionError("did not stop at the first bad normal")

    with pytest.raises(AttributeError, match="toTuple"):
        next(_corner_batches(broken(), False))


def test_accepts_iterable_triangle_and_corner_records():
    n = V(0, 0, 1)
    a = [V(), None, n]
    expected = native.gltf_primitive([[(V().toTuple(), n.toTuple(), None)] * 3], False)
    got = _corner_batches([[None, (iter(a), a, a)]], False)
    assert native.gltf_primitive(got, False) == expected


def test_source_iterator_is_requested_only_once_even_across_blocks():
    n = V(1., 0., 0.)

    class Source:
        requests = 0
        left = 4097

        def __iter__(self):
            self.requests += 1
            return self

        def __next__(self):
            if self.left <= 0:
                raise StopIteration
            self.left -= 1
            return n, [(n, None, n)] * 3

    source = Source()
    assert list(map(len, _corner_batches(source, False))) == [3 * 4096, 3]
    assert source.requests == 1


@pytest.mark.parametrize("bad, message", [
    ([(None,)], "not enough values to unpack"),
    ([(None, [(1, 2)])], "not enough values to unpack"),
    ([(None, [(0, 1, 2, 3)])], "too many values to unpack"),
])
def test_diagnostics_for_invalid_record_lengths(bad, message):
    with pytest.raises(ValueError, match=message):
        next(_corner_batches(bad, False))

def test_dynamic_coordinates_convert_only_when_the_consumer_takes_a_block():
    calls = []

    class Coord:
        def __float__(self):
            calls.append(1)
            return float(len(calls))

    class Direction:
        def toTuple(self):
            return 0., 0., Coord()

    n = Direction()
    row = (V(), None, n)
    blocks = list(_corner_batches([(None, [row] * 3)], False))
    assert not calls
    body = native.gltf_primitive(blocks, False)
    assert len(calls) == 3
    assert body[1] == b"".join(struct.pack("<3f", 0., z, -0.) for z in (1., 2., 3.))


def test_last_update_to_a_reused_uv_is_visible_before_consuming_the_block():
    n = V(0., 0., 1.)

    def source():
        uv = [.125, .75]
        for x in (1., 2., 3.):
            yield n, [(V(x, 0., 0.), uv, n)] * 3
            uv[0] += .125

    body = native.gltf_primitive(_corner_batches(source(), True), True)
    assert body[2] == struct.pack("<2f", .5, .25) * 3


def test_a_late_source_error_still_precedes_conversion_of_bad_corner_numbers():
    class Wrong:
        def toTuple(self):
            return 1., 2., "bad"

    def source():
        yield None, [(Wrong(), None, V())] * 3
        raise LookupError("next triangle")

    with pytest.raises(LookupError, match="next triangle"):
        native.gltf_primitive(_corner_batches(source(), False), False)

@pytest.mark.parametrize("count", [0, 1, 4095, 4096, 4097])
def test_exhaustion_is_observed_exactly_once(count):
    v = V(1., 0., 0.)

    class Once:
        left = count

        def __iter__(self):
            return self

        def __next__(self):
            self.left -= 1
            if self.left == -1:
                raise StopIteration
            if self.left < -1:
                raise AssertionError("iterator consumed after StopIteration")
            return v, [(v, None, v)] * 3

    pending = Once()
    blocks = list(_corner_batches(pending, False))
    assert sum(map(len, blocks)) == 3 * count
    assert pending.left == -1
