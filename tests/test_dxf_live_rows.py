# SPDX-License-Identifier: GPL-3.0-or-later
"""The DXF writer still sees each row, live reader and formatting callback in file order."""
from decimal import Decimal

import numpy as np
import pytest

from formats.dxf_out import save_dxf_layers, save_dxf_lines


@pytest.mark.parametrize("dtype", [np.float64, np.float32, np.int64])
@pytest.mark.parametrize("solid", [False, True])
def test_typed_rows_keep_layer_table_grouping_and_line_endings(tmp_path, dtype, solid):
    name = "a"+chr(0xdc80)+"b"
    other = "a中b"
    rows = np.arange(8200*8, dtype=dtype).reshape((-1, 4, 2) if solid else (-1, 4))

    def save(file, values):
        if solid:
            n = save_dxf_layers(file, [], [(name, values, None), (other, [], None)])
        else:
            n = save_dxf_layers(file, [(name, values), (other, [])])
        assert n == (0 if solid else len(rows))
        return file.read_bytes()

    data = save(tmp_path/"a.dxf", rows)
    expected = save(tmp_path/"b.dxf", iter(rows))
    assert data == expected
    assert data.count(b"A?B") == len(rows)+2
    assert b"0\nEOF\n" in data.replace(b"\r\n", b"\n")


@pytest.mark.parametrize("solid", [False, True])
def test_float_rows_match_one_at_a_time_across_formats_and_scales(tmp_path, solid):
    a = np.array([-0., float("nan"), -float("inf"), 1e-4, 1e-5, 1234567885.,
                  1234567895., 10000000.25, 10000000.75, .0001220703125,
                  .0003662109375, 5e-324, -1.7e308, 999999999.5, 0., 12.01])
    a = a.reshape((-1, 4, 2) if solid else (-1, 4))

    def save(path, rows):
        if solid:
            save_dxf_layers(path, [], [("L", rows, None)])
        else:
            save_dxf_lines(path, rows)
        return path.read_bytes()

    for values in (a, a[::-1], a[:0], a.astype(">f8"), np.asfortranarray(a)):
        assert save(tmp_path/"fast.dxf", values) == save(tmp_path/"one.dxf", iter(values))


@pytest.mark.parametrize("solid", [False, True])
def test_partial_write_and_formatting_of_non_float_coordinates(tmp_path, solid):
    trail = []
    path = tmp_path/"piece.dxf"

    class Once:
        def __format__(self, spec):
            trail.append(spec)
            return "5.500"

    def source():
        point = (Decimal("1.2300"), Once())
        yield (point, point, point, point) if solid else (*point, 2, 3)
        trail.append("second")
        yield (1, 2, 3)
        yield (4, 5, 6, 7, 8)

    with pytest.raises(ValueError, match=r"not enough values to unpack \(expected 4, got 3\)"):
        if solid:
            save_dxf_layers(path, [], [("A", source(), None)])
        else:
            save_dxf_lines(path, source())
    assert trail == [".9g"]*(4 if solid else 1)+["second"]
    content = path.read_text(encoding="ascii")
    assert content.count("\n1.2300\n20\n5.500\n") == 1
    assert content.count("\nSOLID\n" if solid else "\nLINE\n") == 1
    assert not content.endswith("EOF\n")


def test_format_failure_does_not_consume_the_rest_of_the_stream(tmp_path):
    seen = []

    class Stop:
        def __format__(self, spec):
            raise ArithmeticError("in a row")

    def rows():
        for j in range(4):
            seen.append(j)
            yield (float(j), j, j, Stop() if j == 2 else 3)

    path = tmp_path/"failure.dxf"
    with pytest.raises(ArithmeticError, match="in a row"):
        save_dxf_lines(path, rows())
    assert seen == [0, 1, 2]
    assert path.read_text().count("\nLINE\n") == 2


@pytest.mark.parametrize("shape", [(2, 3), (2, 5), (2, 1), (2, 8)])
def test_bad_rows_are_not_flattened_into_new_lines(tmp_path, shape):
    with pytest.raises(ValueError, match="values to unpack"):
        save_dxf_lines(tmp_path/"x.dxf", np.zeros(shape, np.float64))
