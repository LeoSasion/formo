# SPDX-License-Identifier: GPL-3.0-or-later
"""A projected texture must follow its face without losing the source UV map."""
import math

import numpy as np
import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core.group import _remap_uvws, _remapped_uvw, transformed_attrs
from core.mesh import Mesh


def fixture():
    mesh = Mesh()
    a = mesh.add_face([V(), V(1, 0, 0), V(0, 1, 0)])
    b = mesh.add_face([V(), V(0, 1, 0), V(-1, 0, 0)])
    shared = {"path": "test.png", "uvw": [1., 0., 0., 0., 0., 1., 0., 0.]}
    a.attrs["texture"] = b.attrs["texture"] = shared
    t = QMatrix4x4()
    t.translate(1., 2., 3.)
    return mesh, a, b, shared, t


def test_repeated_face_is_remapped_twice_without_touching_shared_texture():
    mesh, a, b, shared, t = fixture()
    assert _remap_uvws(mesh, t, iter([a, a, b]))
    assert a.attrs["texture"]["uvw"] == [1., 0., 0., -2., 0., 1., 0., -4.]
    assert b.attrs["texture"]["uvw"] == [1., 0., 0., -1., 0., 1., 0., -2.]
    assert shared["uvw"][3::4] == [0., 0.]
    assert a.attrs["texture"] is not b.attrs["texture"]


def test_late_bad_value_keeps_evaluation_order_in_the_low_level_operation():
    mesh, a, b, shared, t = fixture()
    bad = {"uvw": [None] + [0.] * 7}
    b.attrs["texture"] = bad
    with pytest.raises(TypeError):
        _remap_uvws(mesh, t)
    assert a.attrs["texture"]["uvw"][3] == -1.
    assert b.attrs["texture"] is bad


@pytest.mark.parametrize("bad", [math.inf, -math.inf])
def test_numpy_range_errors_still_reach_the_command(bad):
    mesh, a, b, shared, t = fixture()
    shared["uvw"][0] = bad
    with np.errstate(invalid="raise"), pytest.raises(FloatingPointError):
        _remap_uvws(mesh, t)
    assert a.attrs["texture"] is b.attrs["texture"] is shared


def test_cancellation_keeps_order_and_separate_rounding():
    lin = np.eye(3)
    row = [2.**53, 1., -(2.**53), 1., -1., 1. + 2.**-27, 0., 0.]
    assert _remapped_uvw(row, None, None, (lin, np.ones(3)))[3] == 1.
    t = np.array([1., 1. - 2.**-27, 0.])
    assert _remapped_uvw(row, None, None, (lin, t))[7] == 0.


def test_singular_mapping_skips_and_single_face_preserves_implicit_mapping():
    mesh, a, b, shared, t = fixture()
    del shared["uvw"]
    assert transformed_attrs(a.attrs, t)["texture"] is shared
    t.scale(1., 0., 1.)
    assert not _remap_uvws(mesh, t)
    assert a.attrs["texture"] is b.attrs["texture"] is shared


@pytest.mark.parametrize("dtype", [np.float32, np.float64, object])
def test_supplied_affine_reads_only_the_upper_linear_block(dtype):
    block = np.eye(4, dtype=dtype)
    block[3, :] = 5000.
    block[:, 3] = 7000.
    row = [1., 2., 3., 4., 4., 3., 2., 1.]
    assert _remapped_uvw(row, None, None, (block, (1., 2., 3.))) == [
        1., 2., 3., -10., 4., 3., 2., -15.]


def test_supplied_affine_does_not_coerce_custom_numbers_before_multiplication():
    class Multiplier:
        def __mul__(self, value):
            return 3. * value

        def __float__(self):
            raise AssertionError("expected multiplication, not coercion")

    lin = np.eye(3, dtype=object)
    lin[0, 0] = Multiplier()
    row = [1., 2., 3., 4., 4., 3., 2., 1.]
    assert _remapped_uvw(row, None, None, (lin, (1., 2., 3.))) == [
        3., 2., 3., -12., 12., 3., 2., -23.]


@pytest.mark.parametrize("bad", [([1., 0., 0.],) * 3, np.eye(2)])
def test_invalid_affine_preserves_matrix_indexing_errors(bad):
    with pytest.raises(IndexError if isinstance(bad, np.ndarray) else TypeError):
        _remapped_uvw([0.] * 8, None, None, (bad, (0., 0., 0.)))


def test_affine_reads_columns_in_order_and_stops_at_the_first_exception():
    calls = []

    class Lookup:
        def __getitem__(self, index):
            calls.append(index)
            if index == (1, 1):
                raise LookupError("broken axis")
            return 1.

    with pytest.raises(LookupError, match="broken axis"):
        _remapped_uvw([1.] * 8, None, None, (Lookup(), (0., 0., 0.)))
    assert calls == [(0, 0), (1, 0), (2, 0), (0, 1), (1, 1)]


def test_bad_uv_row_does_not_access_the_supplied_matrix():
    class Unreadable:
        def __getitem__(self, index):
            raise AssertionError("row unpacking should have failed first")

    with pytest.raises(ValueError, match="not enough values"):
        _remapped_uvw([1.], None, None, (Unreadable(), (0., 0., 0.)))
