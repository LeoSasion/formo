# SPDX-License-Identifier: GPL-3.0-or-later
"""Numeric limits of section clipping and parallel projection."""
import numpy as np

from core import _native


def project(points, eye=(0., 0., 1.), section=None):
    return _native.require().faces_view(
        np.array(points, dtype=np.float64), np.array([0, len(points)], dtype=np.int64),
        np.array([0, 1], dtype=np.int64), np.array([-1], dtype=np.int64),
        np.empty((0, 16)), False, [*eye, 1., 0., 0., 0., 1., 0., 0., 0., -1.], section)


def test_small_projected_face_does_not_disappear_far_from_camera_axis():
    square = [(0, 0, 0), (.05, 0, 0), (.05, .05, 0), (0, .05, 0)]
    near = project(square)
    far = project(square, eye=(-5e6, -5e6, 1.))
    assert near[0].tolist() == far[0].tolist() == [2]
    np.testing.assert_allclose(far[8] - 5e6, near[8], atol=1e-9)


def test_section_tolerance_never_extrapolates_a_nearly_parallel_edge():
    points = [(0, 0, .99e-9), (1, 0, 1.01e-9), (1, 1, -1.), (0, 1, -1.)]
    result = project(points, section=[0., 0., 1., 0.])
    assert result[0].tolist() == [2]
    assert np.all((result[5][:, :2] >= 0.) & (result[5][:, :2] <= 1.))
