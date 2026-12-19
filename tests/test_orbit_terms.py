# SPDX-License-Identifier: GPL-3.0-or-later
"""Endpoints retain their identity. Integer differences precede floating interpolation."""
from decimal import Decimal
import math

import pytest

from core.scene_animation import Pose, Run, between, ease, glide, turn, video_poses


def test_no_field_is_read_on_a_jump_or_endpoint():
    a, b = object(), object()
    assert between(a, b, -.0) is a
    assert between(a, b, 1.) is b
    assert glide(a, b, 0., -1.) is b
    assert glide(a, b, .0625, .0625) is b


def test_camera_arithmetic_keeps_integer_differences_and_short_targets():
    huge = 10**400
    assert ease(huge) == 1.
    assert ease(-huge) == 0.
    assert ease(math.nan) == 1.
    assert turn(2**53, 2**53 + 1) == 1.
    assert turn(huge, huge + 2) == 2.
    assert math.copysign(1., turn(0., -math.tau)) == -1.
    assert turn(0., -math.pi) == math.pi
    with pytest.raises(ValueError, match="math domain error"):
        turn(-1.6e308, 1.6e308)
    a = Pose([1, 0., 2., 3.], huge, 0., 0., 60., False, True)
    b = Pose((2**53+1, 1.), 1., 0., 1., 50., True, False)
    mid = between(a, b, .5)
    assert mid.target == (4503599627370497., .5)
    assert type(mid.target) is tuple
    assert mid.distance == math.exp(math.log(huge) * .5)
    assert (mid.yaw, mid.pitch, mid.fov_deg, mid.perspective, mid.two_point) == (0., .5, 55., True, False)
    assert between(a, b, 1.) is b
    assert between(a, b, 0.) is a


def test_camera_values_follow_python_arithmetic_on_non_finite_inputs():
    a = Pose((math.nan, 0., 0.), -math.inf, .1, 0., 45.)
    b = Pose((-math.nan, 1., 1.), 0., .3, math.nan, 45.)
    p = between(a, b, .5)
    assert math.isnan(p.target[0]) and math.isnan(p.pitch)
    assert p.distance == math.exp(math.log(1.e-9))
    assert p.target[1:] == (.5, .5)


def test_floor_division_selects_the_reached_scene_before_easing():
    start = Pose((0., 0., 0.), 1., 0., 0.)
    stops = [Pose((i, i, i), 1., .1*i, 0.) for i in range(11)]
    run = Run(start, stops, .1, 0., loop=False)
    # Floored division selects leg 9 at this exact timestamp.
    p, shown = run.at(1.)
    assert shown == 8 and p is stops[9]
    assert run.at(-10**400) == (start, -1)
    assert run.at(math.nan) == (start, -1)
    assert Run(start, [], 0., 0.).at(None) == (start, -1)
    assert Run(start, stops, 0., 0.).at(10**400) == (stops[0], 0)
    with pytest.raises(ValueError, match="cannot convert float NaN to integer"):
        run.at(math.inf)
    with pytest.raises(OverflowError, match="cannot convert float infinity to integer"):
        Run(start, stops, 5.e-324, 0.).at(1.)
    with pytest.raises(TypeError, match="unsupported operand type"):
        run.at(Decimal("1.5"))
    p, last = Run(start, stops[:3], 0., 1e-20).at(1.6)
    assert p is stops[0] and last == 2
    p, last = Run(start, stops[:5], 0., 1.).at(2.**1023)
    assert p is stops[3] and last == 3


def test_frame_iterator_does_not_consume_future_samples():
    a, b = Pose((0, 1, 1), 1., 0., 0.), Pose((2, 1, 1), 1., 0., 0.)
    seen = []

    def times():
        seen.append(0)
        yield 0.
        seen.append(1)
        yield 1.5
        raise RuntimeError("later failure")

    stream = video_poses([a, b], 1., 1., times())
    assert not seen
    p, i = next(stream)
    assert seen == [0] and p is a and i == 0
    p, i = next(stream)
    assert seen == [0, 1] and i == 0
    assert p.target == (2 * ease(.5), 1., 1.)
    with pytest.raises(RuntimeError, match="later failure"):
        next(stream)
