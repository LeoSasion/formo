# SPDX-License-Identifier: GPL-3.0-or-later
"""Packed view records and the complete text share the same corner order."""
import math
import struct

import numpy as np
import pytest

from core._native import native
from core.hatches import fill_quads


@pytest.mark.parametrize("k", [1., 3., -7., 1e150, 3e-130, .7])
def test_model_quads_keep_xy_bits_hole_order_and_signed_zero(k):
    rings = [[(-0., -0.), (9., 0.), (8., 5.), (0., 5.)],
             [(1., 2.), (5., 2.), (6., 3.), (1., 3.)]]
    expected = [tuple((x/k, -y/k) for x, y in (q[2], q[3], q[0], q[1]))
                for q in fill_quads(rings)]
    assert len(expected) == 4
    packed = fill_quads(rings, model_scale=k, packed=True)
    assert packed.shape == (len(expected), 4, 2)
    assert packed.dtype == np.float64 and packed.flags.c_contiguous
    assert packed.tobytes() == np.asarray(expected).tobytes()
    assert np.asarray(fill_quads(rings, model_scale=k)).tobytes() == packed.tobytes()


def test_empty_zero_scale_not_divided():
    assert fill_quads([], model_scale=0.) == []
    assert fill_quads([], packed=True, model_scale=-0.).shape == (0, 4, 2)
    with pytest.raises(ZeroDivisionError, match="float division by zero"):
        fill_quads([[(0., 0.), (1., 0.), (1., 1.)]], model_scale=-0.)


@pytest.mark.parametrize("width", [4, 8])
def test_line_and_solid_digits_are_identical_to_the_format_protocol(width):
    random = np.random.default_rng(2819820)
    bits = random.bit_generator.random_raw(65536)
    data = bits.view(np.float64).reshape((-1, width))
    pattern = native.dxf_format(width == 8)
    text = native.dxf_entities("L", data)
    expected = "".join(pattern.format("L", *map(float, row)) for row in data)
    assert text == expected
    assert not native.dxf_entities("L", data[:0])


@pytest.mark.parametrize("width", [4, 8])
def test_rounding_boundaries_and_adjacent_values(width):
    values = []
    for e in (-324, -309, -100, -99, -5, -4, 0, 8, 9, 99, 100, 308):
        for prefix in ("1", "1.234567885", "1.234567895", "9.999999995"):
            center = float(f"{prefix}e{e}")
            for x in (center, math.nextafter(center, 0.), math.nextafter(center, math.inf)):
                values.extend((x, -x))
    values += [0., -0., math.inf, -math.inf, math.nan, -math.nan,
               struct.unpack("<d", bytes.fromhex("010000000000f07f"))[0], 5e-324]
    data = np.array(values, dtype=np.float64).reshape((-1, width))
    lines = native.dxf_entities("层", data).splitlines()
    assert [lines[i+1] for i in range(0, len(lines), 2)
            if lines[i] in ("10", "11", "12", "13", "20", "21", "22", "23")] == [
                f"{x:.9g}" for x in values]


@pytest.mark.parametrize("bad", ["width", "unaligned", "strides"])
def test_inconsistent_or_unaligned_rows_are_rejected(bad):
    if bad == "width":
        rows = np.empty((3, 5))
    elif bad == "unaligned":
        rows = np.zeros(65, np.uint8)[1:].view(np.float64).reshape(2, 4)
    else:
        rows = np.empty((4, 4))[::2]
    with pytest.raises(ValueError, match="packed DXF rows"):
        native.dxf_entities("A", rows)
