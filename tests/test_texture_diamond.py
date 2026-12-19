# SPDX-License-Identifier: GPL-3.0-or-later
"""Four texture pins must survive clipping, shrinking and projection in order."""
import math

import numpy as np
import pytest
from PySide6.QtGui import QVector3D as V

from core._native import native
from core.vista_caras import _uv_pins


RING = np.array([[2., 0., 0.], [0., 2., 0.], [-2., 0., 0.], [0., -2., 0.]])


def project(proj, u=1.):
    return _uv_pins(RING, [0., 0., 1.], proj, V(u, 0., 0.), 0., V(0., 1., 0.), 0.)


@pytest.mark.parametrize("fails", [0, 1, 11, 12, 25])
def test_retry_stops_at_first_hidden_pin_and_at_twelve_attempts(fails):
    seen = []

    class Clip:
        def point(self, p):
            seen.append(tuple(p))
            if len(seen) <= 2 * fails and len(seen) % 2 == 0:
                return None
            return p[:2]

    result = project(Clip())
    for i in range(min(fails, 12)):
        r = 2.**(1-i)
        assert seen[2*i:2*i+2] == [(r, 0., 0.), (0., r, 0.)]
    if fails >= 12:
        assert result is None and len(seen) == 24
    else:
        r = 2.**(1-fails)
        want = [(r, 0.), (0., r), (-r, 0.), (0., -r)]
        assert len(seen) == 2 * fails + 4 and result == tuple(zip(want, want))


@pytest.mark.parametrize("width", [math.nextafter(1e-14, 0.), 1e-14, math.nextafter(1e-14, 1.)])
def test_area_cutoff_is_strict_and_does_not_retry(width):
    points = iter(((0., 0.), (width, 0.), (width, 1.), (0., 1.)))

    class Fixed:
        def point(self, p):
            return next(points)

    assert (project(Fixed()) is not None) == (width > 1e-14)


def test_native_prefix_preserves_strides_and_dimension_errors():
    u, v = [1., 0., 0., 1.], [0., 1., 0., -1.]
    assert native.pin_texture(RING[::-2], u, v) == [(1., -3.), (1., 1.)]
    assert native.pin_texture(RING[:0], u, v) == []
    with pytest.raises(ValueError):
        native.pin_texture(np.zeros((4, 2)), u, v)
    with pytest.raises(ValueError):
        native.pin_texture(np.zeros((5, 3)), u, v)


def test_invalid_scalar_product_reports_numpy_error_in_order():
    calls = []

    class Plane:
        def point(self, p):
            calls.append(tuple(p))
            return p[:2]

    with np.errstate(invalid="raise"), pytest.raises(FloatingPointError):
        project(Plane(), math.inf)
    assert calls == [(2., 0., 0.), (0., 2., 0.)]
