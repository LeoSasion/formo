# SPDX-License-Identifier: GPL-3.0-or-later
"""Only snapshots that are still exact editable IGZ meshes can be exported."""
import numpy as np
import pytest

from core import _native
from formats.meshexport import _MIN_TRI_AREA


def _plan():
    return dict(pos=np.array([[-0., 0., 0.], [2., 0., 0.], [0., 1., 0.]]),
                edges=np.array([[0, 1]], np.int64), corners=np.arange(3, dtype=np.int64),
                ring_sizes=np.array([3], np.int64), ring_counts=np.array([1], np.int64),
                soft=np.zeros(1, bool), hidden=np.zeros(1, bool), curve=[None], layer=[None],
                ef_start=np.array([0, 1], np.int64), ef_face=np.array([0], np.int64))


def _snapshot(plan):
    return _native.require().placement_snapshot(
        plan["pos"], plan["edges"], plan["corners"], plan["ring_sizes"], plan["ring_counts"],
        "msvc", _MIN_TRI_AREA)


@pytest.mark.parametrize("value", [1. + 2.**-40, 2.**-172, 2.**140, np.inf, -np.inf, np.nan])
def test_qvector_rounding_precedes_export(value):
    p = _plan()
    a = _snapshot(p)
    args = p, np.array([-1], np.int32), "msvc", _MIN_TRI_AREA, 2.**47
    assert a.fits_mesh(*args)
    p["pos"][1, 0] = value
    assert not a.fits_mesh(*args)
    if np.isfinite(value) and abs(value) < 10.:
        wide = _snapshot(p)
        assert not wide.fits_mesh(*args)
    p["pos"][1, 0] = 2.
    assert a.fits_mesh(*args)
    p["pos"][0, 0] = 0.
    assert not a.fits_mesh(*args)


def test_boundaries_and_custom_providers_are_not_reduced():
    p = _plan()
    a = _snapshot(p)
    attr = np.array([-1], np.int64)
    args = "msvc", _MIN_TRI_AREA, 2.**47
    assert a.fits_mesh(p, attr, *args)
    assert not a.fits_mesh(p, attr[:0], *args)
    assert not a.fits_mesh(p, attr, "msvc", 0., 2.**47)
    assert not a.fits_mesh(p, attr, "msvc", _MIN_TRI_AREA, 2.)
    assert not a.fits_mesh(p, attr + 1, *args)
    for name in p:
        part = p.copy()
        del part[name]
        assert not a.fits_mesh(part, attr, *args), name

    class Array(np.ndarray):
        def tolist(self):
            raise AssertionError("custom provider called during preflight")

    for name in p:
        if isinstance(p[name], np.ndarray):
            assert not a.fits_mesh({**p, name: p[name].view(Array)}, attr, *args), name
    assert not a.fits_mesh(p, attr.view(Array), *args)
    assert not a.fits_mesh({**p, "pos": p["pos"].astype(">f8")}, attr, *args)
    assert not a.fits_mesh({**p, "pos": p["pos"].T}, attr, *args)
