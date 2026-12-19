# SPDX-License-Identifier: GPL-3.0-or-later
"""Repeated filenames are immutable, custom texture providers need not be."""
from pathlib import Path

import pytest

from formats.meshexport import _texture_path, material_key


def test_texture_names_retain_path_spelling_and_material_identity():
    paths = {}
    names = ["墙/A/../s.tif", "墙/B/s.tif", "墙/A/../S.TIF", "tile"+chr(0xdc80)]
    for name in names:
        attr = dict(texture=dict(path=name), mat="蓝")
        assert material_key(attr, paths=paths) == ("tex", Path(name).name, ("mat", "蓝"))
        assert _texture_path(name, paths) is paths[name]
    assert list(paths) == names
    for i in range(1000):
        assert _texture_path(str(i), paths) == Path(str(i))
    assert 0 < len(paths) <= 256


def test_same_provider_is_read_again_and_may_raise():
    class Source:
        count = 0

        def __fspath__(self):
            self.count += 1
            if self.count == 3:
                raise ValueError("bad source")
            return f"tex-{self.count}.png"

    paths = {}
    source = Source()
    assert material_key({"texture": {"path":source}}, paths=paths) == ("tex", "tex-1.png")
    assert _texture_path(source, paths).name == "tex-2.png"
    with pytest.raises(ValueError, match="bad source"):
        _texture_path(source, paths)
    assert not paths
