# SPDX-License-Identifier: GPL-3.0-or-later
"""Packed IGZ rows share one algorithm with the existing i64 input adapter."""
import numpy as np
import pytest

from core import lazy_mesh as lazy
from core._native import native


def _sample():
    # An outer rim, a hole, two explicit edges welded onto each other,
    # a collapsed edge and a boundary edge already present in reverse.
    owner = np.array([0, 1, 2, 3, 4, 5, 6, 7, 1, 0], dtype=np.int64)
    e = np.array([[1, 0], [9, 8], [8, 1], [4, 5]], dtype=np.int32)
    rings = np.array([0, 8, 2, 3, 4, 5, 6, 7], dtype=np.int32)
    sizes = np.array([4, 4], dtype=np.int32)
    counts = np.array([2], dtype=np.int32)
    flags = np.array([1, 2, 3, 2], dtype=np.uint8)
    return [owner, e, rings, sizes, counts, flags]


def _compare(x, y):
    if isinstance(x, np.ndarray):
        assert x.dtype == y.dtype and x.shape == y.shape
        assert x.strides == y.strides and x.tobytes() == y.tobytes()
        for k in ("owndata", "writeable", "c_contiguous"):
            assert getattr(x.flags, k) == getattr(y.flags, k)
    else:
        assert x == y


@pytest.mark.parametrize("flags", [True, False])
@pytest.mark.parametrize("empty", [True, False])
@pytest.mark.parametrize("readonly", [True, False])
def test_welded_edge_order_metadata_and_output_ownership(empty, flags, readonly):
    rows = _sample()
    if empty:
        rows = [x[:0] for x in rows]
    if readonly:
        for x in rows:
            x.setflags(write=False)
    if not flags:
        rows[-1] = None
    owner, e, r, s, c, f = rows
    copies = [None if x is None else x.copy() for x in rows]
    sizes, counts, result = native.planned_i32_topology(*rows)
    a, b = (np.ascontiguousarray(x, dtype=np.int64) for x in (s, c))
    control = native.planned_topology(owner, e.astype("i8"), r.astype("i8"), a, b, f, None, None)
    for x, y in zip((*result, sizes, counts), (*control, a, b), strict=True):
        _compare(x, y)
    assert sizes.flags.writeable and counts.flags.writeable
    if not empty:
        assert result[0][0].tolist() == [1, 0]
        assert result[1][0] == flags and result[2][0] == flags
        assert result[5].tolist() == list(range(8))
        sizes[0] = 0
        counts[0] = 1
    for x, y in zip(rows, copies):
        assert np.array_equal(x, y)


@pytest.mark.parametrize("column", range(6))
def test_unusual_layouts_leave_conversion_to_numpy(column):
    class Sub(np.ndarray):
        pass

    rows = _sample()
    x = rows[column]
    odd = np.ndarray(x.shape, dtype=x.dtype, buffer=bytearray(1 + x.nbytes), offset=1)
    odd[:] = x
    variants = [x.view(Sub), x.astype("f4"), x[..., None]]
    if x.dtype.itemsize > 1:
        variants.extend((x.astype(x.dtype.newbyteorder("S")), odd))
    if len(x) > 1:
        variants.append(x[::-1])
    if column == 1:
        variants.append(np.asfortranarray(x))
    for changed in variants:
        rows[column] = changed
        assert native.planned_i32_topology(*rows) is None


@pytest.mark.parametrize("column,value", [
    (1, -1), (1, 2**31-1), (2, -1), (2, 10), (3, 0), (3, -1),
    (3, 2**31-1), (4, 0), (4, -1), (4, 2**31-1),
])
def test_invalid_refs_sizes_and_counts_fail_like_wide_rows(column, value):
    rows = _sample()
    rows[column].flat[0] = value
    o, e, r, s, c, f = rows
    with pytest.raises(ValueError) as old:
        native.planned_topology(o, *(x.astype("i8") for x in (e, r, s, c)), f, None, None)
    with pytest.raises(ValueError) as candidate:
        native.planned_i32_topology(*rows)
    assert old.value.args == candidate.value.args


def _plan(dtype, metadata=False):
    _, e, r, s, c, f = _sample()
    pos = np.array([[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0],
                    [.2, .2, 0], [.5, .2, 0], [.5, .5, 0], [.2, .5, 0],
                    [1, 0, 0], [0, 0, 0]], dtype=np.float32)
    e, r, s, c = (x.astype(dtype) for x in (e, r, s, c))
    for x in (s, c):
        x.setflags(write=False)
    curves = np.array([4, 7, -1, 8], dtype=dtype) if metadata else None
    layers = np.array([1, 0, -1, 0], dtype=dtype) if metadata else None
    plan = lazy.plan(pos, e, f, curves, layers, ["a", "b"], r, s, c, sequential=True)
    return s, c, plan


@pytest.mark.parametrize("dtype", ["i4", "i8", ">i4", "i2"])
@pytest.mark.parametrize("metadata", [False, True])
def test_plan_keeps_size_aliases_and_label_order(dtype, metadata):
    s, c, plan = _plan(dtype, metadata)
    expected = _plan("i8", metadata)[-1]
    for field in vars(expected):
        if field not in ("ring_counts", "ring_sizes"):
            _compare(getattr(plan, field), getattr(expected, field))
    if metadata:
        assert plan.curve[:2] == [7, 8] and plan.layer[:2] == ["a", "a"]
    assert (plan.ring_sizes is s) == (dtype == "i8")
    assert (plan.ring_counts is c) == (dtype == "i8")
    for output in (plan.ring_sizes, plan.ring_counts):
        assert output.dtype == np.dtype("i8")
        assert output.flags.writeable == (dtype != "i8")


def test_non_integer_columns_keep_the_host_error():
    _, e, r, s, c, f = _sample()
    for edges, rings in [(e.astype(float), r), (e, r.astype(float))]:
        with pytest.raises(ValueError, match="vertex indices must be integers"):
            lazy.plan(np.zeros((10, 3)), edges, f, None, None, [], rings, s, c)


@pytest.mark.parametrize("bad_width", [True, False])
def test_invalid_edge_layouts_match_the_wide_input_error(bad_width):
    o, e, r, s, c, f = _sample()
    if bad_width:
        e = np.zeros((len(e), 3), dtype=np.int32)
    else:
        f = f[:-1]
    with pytest.raises(ValueError) as old:
        native.planned_topology(o, *(x.astype("i8") for x in (e, r, s, c)), f, None, None)
    with pytest.raises(ValueError) as candidate:
        native.planned_i32_topology(o, e, r, s, c, f)
    assert old.value.args == candidate.value.args == ("Invalid deferred mesh edge arrays",)


@pytest.mark.parametrize("column", [1, 2])
def test_unsigned_indices_use_numpy_without_reinterpreting_the_sign(column):
    rows = _sample()
    rows[column] = rows[column].astype("u4")
    rows[column].flat[0] = 2**31 + 1
    assert native.planned_i32_topology(*rows) is None
    _, e, r, s, c, f = rows
    with pytest.raises(ValueError, match="Invalid vertex index"):
        lazy.plan(np.zeros((10, 3)), e, f, None, None, [], r, s, c)
