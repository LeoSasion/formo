# SPDX-License-Identifier: GPL-3.0-or-later
"""Validate the actual array bridge, including providers outside the IGZ fast path."""

import math

import numpy as np
import pytest

from core import _native, lazy_mesh
from core.mesh import DeferredMesh, Mesh, _KEY_SCALE


@pytest.mark.parametrize("dtype", [np.float32, np.float64, ">f8", np.int32])
@pytest.mark.parametrize("integers", [np.int32, np.int64, ">i4", np.uint64])
def test_original_shape_and_layout(dtype, integers):
    xyz = np.arange(24, dtype=dtype).reshape(-1, 3) - 20
    shifted = np.frombuffer(bytearray(1 + xyz.nbytes), dtype=dtype, offset=1).reshape(-1, 3)
    shifted[:] = xyz
    rows = np.array([1, 2], dtype=integers)
    sizes = np.array([3, 3, 4], dtype=integers)
    check = _native.require().drawing_extent
    for pos in (xyz, xyz[:0], xyz[::-1], xyz[::2], xyz.T, shifted, xyz.astype(dtype)):
        source = dict(pos=pos, counts=rows, sizes=sizes)
        assert check(source, True) == max(map(abs, pos.flat), default=0.)
        assert check(source, False) == check(source, True)
        rows[1] = 3
        assert check(source, True) is None
        assert check(source, False) == max(map(abs, pos.flat), default=0.)
        rows[1] = 2
        sizes[0] = 0
        assert check(source, True) is None
        sizes[0] = 3


@pytest.mark.parametrize("dtype", [np.float32, np.float64])
def test_recheck_weld_limit_on_every_lookup(dtype):
    limit = np.nextafter(np.float32(2**63 / _KEY_SCALE), np.float32(0))
    pos = np.zeros((1, 3), dtype=dtype)
    mesh = Mesh()
    assert DeferredMesh.defer(mesh, lambda m: None, 0, source={"pos": pos})
    cached = mesh.__dict__["_deferred_plan"] = object()
    for x in (0., np.nextafter(limit, np.float32(0)),
              math.nextafter(float(limit), 0.), limit, 1.e18, math.inf, math.nan):
        for sign in (1, -1):
            pos[0, 1] = float(x) * sign
            upper = max(float(pos.max(initial=0.)), -float(pos.min(initial=0.)))
            allowed = np.isfinite(upper) and upper < limit
            assert lazy_mesh.drawing_plan(mesh) is (cached if allowed else None)
    assert type(mesh) is DeferredMesh


def test_binary_rings_and_short_circuit_order():
    check = _native.require().drawing_extent
    assert check(dict(counts=np.array([3])), True) is None
    assert check(dict(counts=np.array([1]), sizes=np.array([0])), True) is None
    assert check(dict(pos=np.array([[1., 2., 3.]], dtype=np.float32)), False) == 3.
    with pytest.raises(KeyError, match="sizes"):
        check(dict(counts=np.array([2])), True)
    with pytest.raises(AttributeError, match="max"):
        check(dict(pos=["not a source array"]), False)

    class Coordinates(np.ndarray):
        def max(self, *, initial):
            assert initial == 0.
            raise RuntimeError("source changed")

    with pytest.raises(RuntimeError, match="source changed"):
        check(dict(pos=np.ones((3, 3)).view(Coordinates)), False)


def test_boolean_arrays_noncanonical_bytes_and_short_circuit():
    marked = _native.require().drawing_marked
    a = np.array([True], dtype=bool)
    b = np.array([False], dtype=bool)
    assert marked(a, b)
    assert marked(a, None)
    assert not marked(b, b[:0])
    for byte in (0, 1, 2, 128, 255):
        human = np.array([0, 0, byte], dtype="u1").view(bool)
        assert marked(b, human) is bool(byte)
        assert marked(human[::-1], b) is bool(byte)
        assert not marked(human[:2], b)
    with pytest.raises(AttributeError, match="any"):
        marked(b, None)


def test_first_edit_reuses_builder_until_source_changes():
    from formats import igz
    from scripts import formo_workbench as wb

    mesh = Mesh()
    igz._load_mesh(mesh, {"edges": [{"a": [1., 0., 0.], "b": [3., 2., 0.]}]})
    plan = wb._prepare_placement_mesh(mesh)
    assert plan is not None
    data = mesh.__dict__
    original = data["_deferred_build_from_plan"]
    assert wb._prepare_placement_mesh(mesh) is plan
    assert data["_deferred_build_from_plan"] is original
    data["_deferred_source"] = data["_deferred_source"].copy()
    assert wb._prepare_placement_mesh(mesh) is plan
    assert data["_deferred_build_from_plan"] is not original
    assert mesh.edges[0].b.toTuple() == (3., 2., 0.)
    assert type(mesh) is Mesh
    assert "_deferred_build_from_plan" not in data
