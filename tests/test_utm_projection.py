# SPDX-License-Identifier: GPL-3.0-or-later
"""The document projects to its own meridian before converting to local floats."""
import math
import sys
from fractions import Fraction

import numpy as np
import pytest

from core._native import native
from georef.datum import SceneDatum, utm_forward, zone_for_lon


@pytest.mark.parametrize("zone", [1, 18, 31, 60, 61, 0, -1, True, 7.25, Fraction(4, 3), np.int32(55)])
def test_projected_central_meridian_and_sign(zone):
    center = (zone - 1) * 6 - 180 + 3
    assert utm_forward(0., center, zone) == (500000., 0.)
    assert utm_forward(-0., center, zone) == (500000., 0.)
    east, north = utm_forward(30., center, zone)
    assert east == 500000. and north > 0.
    assert utm_forward(-30., center, zone) == (east, 10000000. - north)
    assert native.utm_project(math.radians(-30.), math.radians(center),
                              math.radians(center)) == (east, -north)


def test_zone_is_frozen_across_dateline_and_meridian_boundary():
    assert zone_for_lon(180.) == 61
    d = SceneDatum(30., -0.00001)
    assert d.zone == 30
    assert zone_for_lon(0.00001) == 31
    point = d.geodetic_to_local(30., 0.00001)
    assert 1.8 < point.x() < 2.1
    d = SceneDatum(0., 180.)
    assert d.zone == 61
    assert -2. < d.geodetic_to_local(0., 179.99999).x() < -1.


@pytest.mark.parametrize("lat", [math.inf, -math.inf])
def test_radians_fail_before_central_meridian(lat):
    with pytest.raises(ValueError) as expected:
        math.sin(lat)
    with pytest.raises(ValueError) as actual:
        utm_forward(lat, 0., None)
    assert expected.value.args == actual.value.args
    with pytest.raises(TypeError):
        utm_forward(lat, None, None)
    with pytest.raises(ValueError) as direct:
        native.utm_project(math.copysign(sys.float_info.max, lat), 0., 0.)
    assert expected.value.args == direct.value.args


def test_projection_overflow_order_and_nonfinite_difference():
    east, north = native.utm_project(0., 2.**170, 0.)
    assert math.isfinite(east) and math.isnan(north)
    huge = 2.**171
    with pytest.raises(OverflowError) as expected:
        huge**6
    with pytest.raises(OverflowError) as actual:
        native.utm_project(0., huge, 0.)
    assert expected.value.args == actual.value.args
    with pytest.raises(OverflowError):
        utm_forward(0., 1e105, 30)
    for lng in (sys.float_info.max, math.inf):
        east, north = native.utm_project(0., lng, -lng)
        assert east == math.inf and math.isnan(north)
    assert all(map(math.isnan, native.utm_project(0., math.inf, math.inf)))
    assert all(map(math.isnan, utm_forward(math.nan, 5., 1)))


def test_angles_are_converted_before_subtraction():
    # When a degree value is an int outside exact float range, the public
    # interface still subtracts two angles after math.radians conversion.
    zone = 2**53 + 12
    center = (zone - 1) * 6 - 180 + 3
    assert math.radians(center + 1) == math.radians(center)
    assert utm_forward(0., center + 1, zone) == (500000., 0.)
    with pytest.raises(OverflowError):
        utm_forward(0., 5., 10**500)


def test_special_zone_types_are_not_coerced_or_cached():
    class Zone(int):
        __hash__ = None

        def __sub__(self, n):
            return 31 - n

    assert utm_forward(30., 3., Zone(55)) == utm_forward(30., 3., 31)
    with pytest.raises(TypeError):
        utm_forward(30., 3., [])


@pytest.mark.parametrize("zone", [1, 18, 31, 51, 60, 61])
def test_inverse_central_meridian(zone):
    from georef.datum import utm_inverse
    center = (zone - 1) * 6 - 180 + 3
    for north, northern in [(0., True), (10000000., False)]:
        assert utm_inverse(500000., north, zone, northern) == (0., math.degrees(math.radians(center)))


def test_inverse_keeps_the_precision_of_the_raster_coordinates():
    from georef.datum import utm_inverse
    e, n = 439826.53125, 6000000.
    # Rounding of the easting correction to f32 is observable in longitude.
    lat, lon = utm_inverse(np.float32(e), np.float32(n), 18, False)
    assert -36.2 < lat < -36.1 and -75.8 < lon < -75.6
    if np.lib.NumpyVersion(np.__version__) >= "2.0.0":
        assert (lat, lon) != utm_inverse(float(e), float(n), 18, False)
        assert lat == math.degrees(float(np.float32(math.radians(lat))))


def test_inverse_domain_errors_and_large_offsets():
    from georef.datum import utm_inverse
    with pytest.raises(OverflowError):
        utm_inverse(1e128, 0., 31, True)
    for infinity in (math.inf, -math.inf):
        with pytest.raises(ValueError) as expected:
            math.cos(infinity)
        with pytest.raises(ValueError) as actual:
            native.utm_factors(infinity)
        assert actual.value.args == expected.value.args
        with pytest.raises(ValueError):
            utm_inverse(0., infinity, None, False)
    assert all(map(math.isnan, utm_inverse(math.nan, 0., 31, False)))
