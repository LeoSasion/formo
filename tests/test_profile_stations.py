# SPDX-License-Identifier: GPL-3.0-or-later
"""Single station queries, profile batches and samplers must agree on endpoints."""
import math
import random

import pytest
from PySide6.QtGui import QVector3D as V

from core._native import require
from georef.profile import point_at_station, sample_profile, sample_survey_profile


def test_backward_queries_duplicate_nodes_and_the_left_side_of_ties():
    native = require()
    rng = random.Random(12845)
    pts = [V(-0., 0., 1.), V(1.e-13, 0., 1.), V(1.e-13, 0., 1.)]
    pts.extend(V(rng.uniform(-1., 1.), rng.uniform(-1., 1.), -3.) for _ in range(13))
    xy = [(p.x(), p.y()) for p in pts]
    lens = [math.hypot(x - u, y - v) for (x, y), (u, v) in zip(xy, xy[1:])]
    stations = []
    total = 0.
    for d in lens:
        total += d
        stations.extend([math.nextafter(total, -math.inf), total, math.nextafter(total, math.inf)])
    stations += [math.inf, math.nan, -math.inf, -0., 0., lens[0]]
    rng.shuffle(stations)
    results = native.profile_stations(xy, lens, stations)
    assert len(results) == len(stations)
    for s, actual in zip(stations, results):
        expected = point_at_station(pts, s)
        assert tuple(t.hex() for t in actual) == tuple(t.hex() for t in expected)
    assert native.profile_stations([], [], [0., 7.]) == [(0., 0.), (0., 0.)]
    with pytest.raises(ValueError, match="per segment"):
        native.profile_stations(xy, [], [0.])
    with pytest.raises(ValueError, match="negative"):
        native.profile_stations(xy[:2], [-1.], [0.])


def test_point_query_compares_large_integer_station_before_float_conversion():
    pts = [V(2.**53, 0., 0.), V(-1., 0., 0.)]
    assert point_at_station(pts, 2**53) == (0., 0.)
    assert point_at_station(pts, 2**53 + 1) == (-1., 0.)
    assert point_at_station(pts, 2**1100) == (-1., 0.)


def test_mutable_sampler_observes_calls_in_order():
    pts = [V(), V(1., 0., 0.), V(4., 0., 0.)]

    class Source:
        def local_to_geodetic(self, p):
            return p.x(), p.y(), p.z()

    class Sampler:
        datum = Source()
        events = []

        def ensure_area(self, *bounds):
            self.events.append(bounds)

        def elevation_at_local(self, p):
            self.events.append(p.toTuple())
            if len(self.events) == 2:
                pts[1].setY(1.)
            return None

    sampler = Sampler()
    result = sample_profile(pts, sampler, spacing=1.)
    assert result.length == 4. and not result.complete
    assert len(sampler.events) == 6
    assert sampler.events[0] == (0., 0., 4., 0.)
    assert sampler.events[1] == (0., 0., 0.)
    assert sampler.events[2][1] == pytest.approx(1. / math.sqrt(2.))


def test_survey_batches_keep_endpoints_across_chunks():
    import numpy as np
    from georef.photomesh import PhotoMesh, PhotoMeshSampler

    class Reference:
        alt = 100.

        def local_to_geodetic(self, p):
            return 0., 0., p.z()

    mesh = PhotoMesh(np.empty((0, 3)), None, np.empty((0, 3), dtype=np.uint32), [])
    sampler = PhotoMeshSampler(mesh, Reference())
    path = [V(), V(1024., 0., 4.), V(1024., 1025., 4.)]
    profile = sample_survey_profile(path, sampler, spacing=1.)
    assert len(profile.samples) == 2050
    assert not profile.complete
    for s in profile.samples:
        assert (s.x, s.y) == point_at_station(path, s.station)


def test_scripting_retains_scalar_arithmetic_and_custom_callbacks():
    import numpy as np
    from georef.photomesh import PhotoMesh, PhotoMeshSampler

    pts = [V(.5, .125, 1.), V(22.25, 8.3, 9.)]
    s = np.float32(.87)
    t = (s - 0.) / math.hypot(21.75, pts[1].y() - .125)
    x, y = point_at_station(pts, s)
    assert (x, y) == (.5 + 21.75 * t, .125 + (pts[1].y() - .125) * t)
    assert type(x) is type(t) and type(y) is type(t)

    class Reference:
        def local_to_geodetic(self, p):
            return 0., 0., p.z()

    mesh = PhotoMesh(np.empty((0, 3)), None, np.empty((0, 3), dtype=np.uint32), [])
    sampler = PhotoMeshSampler(mesh, Reference())
    sampler.ensure_area = lambda *area: pts[0].setX(5.)
    sampler.elevation_at_local = lambda p: p.x() + p.y()
    profile = sample_profile(pts, sampler)
    assert profile.samples[0].x == 5.
    assert profile.samples[0].elevation == 5.125
