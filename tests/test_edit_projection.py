# SPDX-License-Identifier: GPL-3.0-or-later
"""Repeated geometry edits can share the existing Qt calibration and coordinate rows."""
from PySide6.QtGui import QVector3D as V
import pytest

from core import _native, orient
from core.mesh import Face, Vertex
from scripts import formo_workbench as wb


def _shapes(n, triangle=False):
    points = [Vertex(V(*p)) for p in [(0., 0., 0.), (1., 0., 0.), (1., 1., 0.), (0., 1., 0.)]]
    if triangle:
        points.pop()
    faces = [Face(points[:]) for _ in range(n)]
    return {f: orient._face_shape(f) for f in faces}


def _change(shapes):
    face = next(iter(shapes))
    pos = face.loop[0].position
    pos.setX(-0. if pos.x() else -.025)
    for f in shapes:
        shapes[f] = orient._face_shape(f)


def _query(shapes, cache, calibrate=None):
    return wb._triangles_from_shapes(shapes, calibrate=calibrate, nonplanar=set(),
                                     projection_cache=cache)


def _cold(monkeypatch, match):
    probes = []
    mode = None

    def get(*, calibrate=True):
        nonlocal mode
        if calibrate and mode is None:
            probes.append(True)
            mode = match
        return mode

    monkeypatch.setattr(_native, "qt_hypot", get)
    return probes


def test_repeated_visible_snapshots_dont_charge_again_for_a_cache_hit(monkeypatch):
    mode = _native.qt_hypot()
    if mode is None:
        pytest.skip("This Qt build supplies its own projections")
    probes = _cold(monkeypatch, mode)
    rows = _shapes(2048)
    cache = {}
    first = _query(rows, cache)
    assert first == _query(rows, cache) == _query(rows, cache)
    assert not probes
    _change(rows)
    expected = _query(rows, {}, False)
    assert not probes
    assert _query(rows, cache) == expected
    assert probes == [True] and not cache
    assert _query(rows, cache) == expected and not cache


def test_triangles_and_explicitly_cold_callers_do_not_trigger_the_probe(monkeypatch):
    probes = _cold(monkeypatch, None)
    rows = _shapes(2050, triangle=True)
    cache = {}
    for i in range(3):
        _query(rows, cache)
        _change(rows)
    assert not probes
    rows = _shapes(2050)
    for i in range(3):
        _query(rows, cache, False)
        _change(rows)
    assert not probes


def test_unknown_vector_mode_keeps_qt_projection(monkeypatch):
    probes = _cold(monkeypatch, None)
    rows = _shapes(2050)
    cache = {}
    _query(rows, cache)
    _change(rows)
    expected = _query(rows, {}, False)
    assert _query(rows, cache) == expected
    assert probes == [True] and cache["xy"].shape == (8200, 2)
    assert _query(rows, cache) == expected and probes == [True]


def test_custom_plane_readers_and_unverified_faces_keep_the_cold_policy(monkeypatch):
    assert wb._edit_calibration([None]*64, None) is False
    assert wb._edit_calibration([None]*4096, None) is True
    assert wb._edit_calibration([None]*64, [3]*64) is None
    monkeypatch.setattr(Face, "normal", lambda face: V(0., 0., 1.))
    assert wb._edit_calibration([None]*64, [3]*64) is False
