# SPDX-License-Identifier: GPL-3.0-or-later
"""Interleaved scalar sections and large packed entity blocks keep their order."""
import numpy as np
import pytest

from core._native import native
from formats.dxf_out import dxf_bytes, save_dxf_layers


@pytest.mark.parametrize("width", [4, 8])
@pytest.mark.parametrize("crlf", [False, True])
def test_ascii_bytes_match_text_blocks(width, crlf):
    a = np.arange(103*width, dtype=float).reshape(-1, width)
    a[0] = ([np.nan, -np.inf, np.inf, -0.0]*(width//4))
    for rows in (a, a[:0]):
        text = native.dxf_entities("A\nB", rows, crlf=crlf)
        body = native.dxf_entities("A\nB", rows, crlf=crlf, binary=True)
        assert type(body) is bytes and body == text.encode("ascii")
    with pytest.raises(ValueError, match="ASCII"):
        native.dxf_entities("层", a, binary=True)


def test_written_through_tables_odd_rows_and_text_surround_binary_blocks(tmp_path):
    block = np.arange(4*10501, dtype=float).reshape(-1, 4)
    groups = [("a\n\ud800", block), ("a\r\n", block[:7, ::-1]), ("a\n\ud800", block[-7:])]
    solids = [("包", block[:20].reshape(-1, 4, 2), None), ("包", [block[:2].reshape(4, 2)], None)]
    texts = [("B", 6., -0., 1.0, 120., "尾端\nTEXT")]
    path = tmp_path/"mixed.dxf"
    save_dxf_layers(path, groups, solids, texts)
    assert dxf_bytes(groups, solids, texts) == path.read_bytes()
