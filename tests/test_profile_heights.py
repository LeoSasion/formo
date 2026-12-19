# SPDX-License-Identifier: GPL-3.0-or-later
"""Production plan index, error ordering, ray batches and profile heights."""
import math

import numpy as np
import pytest
from PySide6.QtGui import QVector3D

from core._native import require
from georef.photomesh import PhotoMesh, PhotoMeshSampler
from georef.profile import sample_survey_profile


@pytest.mark.parametrize("dtype", [np.float32, np.float64])
@pytest.mark.parametrize("base", [-0., 1.e-4, 300.])
def test_survey_batch_matches_the_scalar_query(dtype, base):
    pts = np.array([(0., 0., base), (4., 0., 2.), (0., 4., -2.), (4., 4., 12.),
                    (0., 0., 7.), (1., 0., 8.), (0., 1., 7.)], dtype=dtype)
    tri = np.array([(0, 1, 2), (3, 2, 1), (4, 6, 5), (0, 0, 2)], dtype=np.uint32)
    mesh = PhotoMesh(pts, None, tri, [])
    xy = [(v, u) for u in (0., -0., .125, .5, 1., 4., 4.125)
          for v in (-.5, 0., .125, .5, 1., 2., 3., 4., 12.)]
    for _ in range(2):
        expected = [mesh.height_at(x, y) for x, y in xy]
        batch = mesh._profile_heights(xy)

        def exact(seq):
            return [z.hex() if z is not None else None for z in seq]

        assert exact(batch) == exact(expected)
        pts[:, :2] += .25
        mesh.invalidate_index()


def test_candidate_ranges_preserve_duplicates_and_progress_on_dense_cells():
    native = require()
    ids, starts = np.array([8, 8, 2, 4], dtype=np.int64), np.array([0, 3, 3, 4], dtype=np.int64)
    rays = [-1, 0, 2, -1, 1, 0]
    end, which, found = native.profile_cells(ids, starts, rays, 0, 2)
    assert (end, which.tolist(), found.tolist()) == (2, [1, 1, 1], [8, 8, 2])
    end, which, found = native.profile_cells(ids, starts, rays, end, 2)
    assert (end, which.tolist(), found.tolist()) == (5, [2], [4])
    end, which, found = native.profile_cells(ids, starts, rays, end, 2)
    assert (end, which.tolist(), found.tolist()) == (6, [5, 5, 5], [8, 8, 2])
    with pytest.raises(ValueError, match="batch"):
        native.profile_cells(ids, starts, rays, 1, 0)
    with pytest.raises(ValueError, match="cell"):
        native.profile_cells(ids, starts, [0, 3], 0, 2)
    with pytest.raises(ValueError, match="index"):
        native.profile_cells(ids, starts + 1, rays, 0, 4)


def test_dense_profile_does_not_drop_a_ray_or_merge_repeated_hits():
    class Origin:
        alt = 413.2

        def local_to_geodetic(self, p):
            return 0., 0., p.z()

    pts = np.asarray([(0., 0., 4.), (20., 0., 8.), (0., 20., 7.)])
    tri = np.tile(np.asarray([[0, 1, 2]], dtype=np.uint32), (512, 1))
    mesh = PhotoMesh(pts, None, tri, [])
    sampler = PhotoMeshSampler(mesh, Origin())
    path = [QVector3D(-3., 1., 0.), QVector3D(20., 1., 0.)]
    p = sample_survey_profile(path, sampler, spacing=.05)
    assert not p.complete and len(p.samples) == 461
    for row in p.samples:
        z = sampler.elevation_at_local(QVector3D(row.x, row.y, 0.))
        assert z == row.elevation
    assert math.isclose(p.elevations()[0], 4. + 3. / 20. + Origin.alt)
