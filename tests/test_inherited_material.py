# SPDX-License-Identifier: GPL-3.0-or-later
"""Resolve material keys after the last normal query for that face."""
import pytest
from PySide6.QtGui import QVector3D as V

from formats.meshexport import _add_side, material_key


@pytest.mark.parametrize("attrs", [{}, {"color": (.1, .2, .3)}])
@pytest.mark.parametrize("change", [False, True])
def test_normal_provider_can_change_a_side_before_the_material_lookup(attrs, change):
    attrs = dict(attrs)
    materials, prims = {}, {}

    class Provider:
        @staticmethod
        def flat(face):
            return V(0, 0, 1)

        @staticmethod
        def corners(face):
            if change:
                attrs.update(mat="Glass", opacity=.54321, color=(.1, .2, .4))
            return {}

    tri = (V(), V(1, 0, 0), V(0, 1, 0))
    _add_side(None, attrs, materials, prims, Provider(), [tri])
    key = material_key(attrs)
    assert list(materials) == list(prims) == [key]
    assert materials[key]["opacity"] == (.543 if change else None)
    assert materials[key].get("mat") == ("Glass" if change else None)


def test_a_custom_empty_map_still_runs_the_material_provider():
    class Lazy(dict):
        def get(self, name, *args):
            if name == "color":
                return (.2, .3, .4)
            return super().get(name, *args)

    class Normal:
        def flat(self, face):
            return V(0, 0, 1)

        def corners(self, face):
            return {}

    attrs = Lazy()
    out = {}
    _add_side(None, attrs, out, {}, Normal(), [])
    assert list(out) == [material_key(attrs)]
    assert out[material_key(attrs)]["color"] == (.2, .3, .4)
