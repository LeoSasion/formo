# SPDX-License-Identifier: GPL-3.0-or-later
"""Pre-translated packed rows must match text streams for both newline conventions."""
import numpy as np
import pytest

from core._native import native
from formats.dxf_out import dxf_bytes, save_dxf_layers


@pytest.mark.parametrize("width", [4, 8])
@pytest.mark.parametrize("name", ["A", "A\nB\r", "A\r\nB", "零\nB"])
def test_layout_translates_even_the_newlines_inside_a_name(width, name):
    rows = np.arange(width*67, dtype=np.float64).reshape(-1, width) / 9.
    plain = native.dxf_entities(name, rows)
    assert native.dxf_entities(name, rows, crlf=True) == plain.replace("\n", "\r\n")


def test_mixed_blocks_and_text_rows_match_the_public_file_writer(tmp_path):
    rows = np.arange(100, dtype=float).reshape(-1, 4)
    groups = [("a\nb", rows), ("c\r\nd", rows[:, ::-1]), ("门\n层", rows)]
    path = tmp_path/"file.dxf"
    save_dxf_layers(path, groups)
    assert dxf_bytes(groups) == path.read_bytes()
