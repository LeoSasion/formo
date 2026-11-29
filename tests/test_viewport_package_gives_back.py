# SPDX-License-Identifier: GPL-3.0-or-later
"""A module a test fakes on views.viewport and gives back reaches every part
again: a faked ``sys`` left in one part made later tests crash."""
import sys
from types import SimpleNamespace

from views import viewport as viewport_module


def _parts_holding_sys():
    return [m for n, m in sorted(sys.modules.items())
            if (n == "views.viewport" or n.startswith("views.viewport."))
            and "sys" in vars(m)]


def test_a_faked_sys_given_back_is_the_real_one_in_every_part(monkeypatch):
    parts = _parts_holding_sys()
    assert parts
    with monkeypatch.context() as patch:
        patch.setattr(viewport_module, "sys", SimpleNamespace(platform="darwin"))
        assert all(vars(part)["sys"].platform == "darwin" for part in parts)
    assert all(vars(part)["sys"] is sys for part in parts)


def test_importing_a_part_does_not_spread_it_over_the_others():
    import views.viewport.render as render
    assert viewport_module.render is render
    for m in _parts_holding_sys():
        assert vars(m).get("render", render) is render or m is render
