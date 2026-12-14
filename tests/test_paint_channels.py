# SPDX-License-Identifier: GPL-3.0-or-later
"""Shared swatch bytes and precision-preserving paint for the matte bake."""
from decimal import Decimal
from fractions import Fraction
import math

import numpy as np
import pytest

from core.materials import Material
from scripts.formo_workbench import face_paint
from scripts.workbench_materials import _rgba


def compare(rgb, alpha):
    channels = [max(0, min(1, c)) for c in (*rgb[:3], alpha)]
    codes = [round(255 * c) for c in channels]
    expected = {"color": codes}
    if any(x != b / 255 for x, b in zip(channels, codes)):
        expected["material_rgba"] = channels
    got = face_paint({"color": rgb, "opacity": alpha})
    assert got == expected
    assert _rgba(Material("g", rgb, opacity=alpha)) == codes
    for key in expected:
        assert [type(v) for v in got[key]] == [type(v) for v in expected[key]]


def test_exact_levels_do_not_need_float_color_but_adjacent_values_do():
    for i in range(256):
        c = i / 255
        assert face_paint({"color": (c, c, c), "opacity": c}) == {"color": [i]*4}
        t = (i + .5) / 255
        compare((math.nextafter(t, -math.inf), t, math.nextafter(t, math.inf)), c)
        compare((math.nextafter(c, -math.inf), c, math.nextafter(c, math.inf)), 0.)


def test_clamped_material_uses_integer_endpoints_and_handles_non_finite_inputs():
    compare((math.nan, -math.inf, math.inf), .1234)
    compare((10**500, -0., 1.), .1234)
    compare((True, False, 1.), .3)
    compare((-0., .5, 2.), 1.)
    raw = face_paint({"color": (-0., .5, 2.)})["material_rgba"]
    assert repr(raw) == "[0, 0.5, 1, 1]"
    compare((1.,), 0.)
    assert _rgba(Material("tint", (1., 0., 0.), {"tint": (.1, .6, 1.)})) == [26, 153, 255, 255]


@pytest.mark.parametrize("kind", [Decimal, Fraction, np.float32, np.float64])
def test_non_builtin_channels_keep_their_arithmetic_and_types(kind):
    compare((kind(.14), kind(.73), kind(.96)), kind(.62))


def test_order_of_failure_for_unsupported_channels():
    with pytest.raises(TypeError):
        face_paint({"color": (1., "bad", None)})
    with pytest.raises(TypeError):
        _rgba(Material("bad", (None, 1., 0.)))

def test_texture_identity_is_session_local_and_keeps_the_first_registration(monkeypatch):
    from scripts import workbench_materials as palette
    old = palette._opaque_id
    calls = []

    def digest(scope, path):
        calls.append(path)
        return old(scope, path)

    monkeypatch.setattr(palette, "_opaque_id", digest)
    a, b = palette.MaterialAssets(), palette.MaterialAssets()
    one = {"path": "图.jpg", "sw": 1}
    two = dict(one, sw=2)
    key = a.register(one)
    assert a.register(two) == key
    assert a.texture(key) == one
    assert calls == ["图.jpg"]
    assert b.register(two) == key
    assert b.texture(key) == two
    one["path"] = "新图.jpg"
    assert a.register(one) != key
    assert a.register(two) == key
    assert a.texture(key) == one
    assert calls == ["图.jpg", "图.jpg", "新图.jpg"]
    assert a.register({"path": ["图.jpg"]}) == old("texture", ["图.jpg"])
