# SPDX-License-Identifier: GPL-3.0-or-later
"""Disk and workbench destinations share the same table, entities and stream rules."""
import numpy as np
import pytest

from formats.dxf_out import dxf_bytes, save_dxf_layers


@pytest.mark.parametrize("count", [0, 1, 8155])
def test_reply_matches_the_file_including_escaped_text_and_layer_names(tmp_path, count):
    lines = np.arange(count*4, dtype=np.float64).reshape(count, 4) / 70.
    names = ["a"+chr(0xd800)+"b", "a中b"]
    groups = [(names[0], lines, "DASHED"), (names[1], lines[::-1], "SHAPE", None, (1., -2., 0.))]
    quads = np.arange(count*8, dtype=np.float64).reshape(count, 4, 2)
    solids = [("张三", quads, None)]
    texts = [("Text", 1., 2., .1, 0., "字\nABC\r"+chr(0xdc00))]
    path = tmp_path/"view.dxf"
    assert save_dxf_layers(path, groups, solids, texts) == 2*count
    assert dxf_bytes(groups, solids, texts) == path.read_bytes()


def test_bad_table_keeps_an_existing_file_and_raises_in_memory(tmp_path):
    path = tmp_path/"view.dxf"
    path.write_bytes(b"old")
    groups = [("L", [], "custom", None, (object(),))]
    with pytest.raises(TypeError) as disk:
        save_dxf_layers(path, groups)
    assert path.read_bytes() == b"old"
    with pytest.raises(TypeError) as memory:
        dxf_bytes(groups)
    assert memory.value.args == disk.value.args
