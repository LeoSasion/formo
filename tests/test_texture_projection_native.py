# SPDX-License-Identifier: GPL-3.0-or-later
"""Public texture projections also serve SKP interchange."""
import math

import pytest
from PySide6.QtGui import QVector3D

from core.texture import projection_axes, projection_basis


def test_normal_uses_three_indexed_values_and_the_tiny_vector_cutoff():
    assert projection_basis(("1", "0", "0", "ignored")) == projection_basis((1, 0, 0))
    with pytest.raises(IndexError):
        projection_basis((1, 0))
    with pytest.raises(ValueError):
        projection_basis(("x", 0, 1))
    assert projection_basis((1e-30, 0., 0.))[0] == (-1., 0., 0.)
    assert projection_basis((math.nextafter(1e-30, 1.), 0., 0.))[0] == (-0., 1., 0.)


def test_axes_skip_zero_rotation_and_preserve_math_domain_errors():
    n = QVector3D(1, 0, 0)
    for angle in (0., -0.):
        u, v = projection_axes(n, angle)
        assert math.copysign(1., u.x()) == -1.
        assert v.z() == 1.
    for angle in (math.inf, -math.inf):
        with pytest.raises(ValueError):
            projection_axes(n, angle)
    u, v = projection_axes(n, 90.)
    assert u.z() == 1. and v.y() == -1.
