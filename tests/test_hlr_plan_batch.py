# SPDX-License-Identifier: GPL-3.0-or-later
"""Seams between array drawings and other geometry sources in one export."""

from itertools import count
from types import SimpleNamespace

import numpy as np
import pytest

from core import _native, hlr, progress
from core.group import Group
from core.layers import Layer
from core.mesh import DeferredMesh
from core.scene import Scene
from formats import igz
from PySide6.QtGui import QVector3D as V


def _rows():
    xyz = np.array([[0., -0., 0.], [1.00000001, 0., 0.], [0., 1., 0.]])
    rings = (np.array([0, 1, 2, 1, 1, 2, 0, 0, 2, 1], np.int64),
             np.array([3, 1, 3, 3], np.int64),
             np.array([2, 1, 1], np.int64))
    edges = np.array([[1, 0], [2, 1]], np.int64)
    visible = np.array([True, False, True]).tobytes()
    ink = (np.array([0], np.uintp), np.array([1], np.uintp),
           np.array([[0, 2]], np.int64), np.array([-1], np.int8))
    return xyz, rings, edges, visible, ink


def test_offsets_preserve_signed_zero_precision_and_soft_indices():
    batch = _native.require().HlrPlanBatch(12, 4, 3)
    rows = _rows()
    batch.append(*rows)
    rows[-1][2][0, 1] = -1
    rows[-1][3][0] = 1
    batch.append(*rows)
    rows[0][:] = 9.  # The native batch owns all geometry.
    points, rings, faces, hard, soft, adjacent, signs = batch.take()
    assert rings == [15, 18, 21, 24] and faces == [5, 6, 7, 8]
    assert points.dtype == np.float32 and points.shape == (12, 3)
    assert np.signbit(points[0, 1]) and points[1, 0] == 1.
    assert hard.dtype == soft.dtype == np.float64
    assert hard[0, 0, 0] == soft[1, 1, 0] == 1.00000001
    assert np.signbit(hard[0, 1, 1])
    assert adjacent.tolist() == [[3, 4], [5, -1]]
    assert signs.tolist() == [-1, 1]
    assert all(len(part) == 0 for part in batch.take())


@pytest.mark.parametrize("bad", [
    "corner", "endpoint", "hard", "soft", "adjacent", "sign", "ring", "visible",
    "shape", "stride", "alignment",
])
def test_invalid_arrays_do_not_advance_a_batch(bad):
    batch = _native.require().HlrPlanBatch(0, 0, 0)
    batch.append(*_rows())
    xyz, rings, edges, visible, ink = _rows()
    if bad == "corner":
        rings[0][2] = -1
    elif bad == "endpoint":
        edges[1, 1] = len(xyz)
    elif bad == "hard":
        ink[0][0] = len(edges)
    elif bad == "soft":
        ink[1][0] = np.iinfo(np.uintp).max
    elif bad == "adjacent":
        ink[2][0, 1] = -2
    elif bad == "sign":
        ink = (*ink[:3], ink[3][:0])
    elif bad == "ring":
        rings[1][2] = np.iinfo(np.int64).max
    elif bad == "visible":
        visible = visible[1:]
    elif bad == "shape":
        edges = edges.reshape(4, 1)
    elif bad == "stride":
        xyz = xyz.T
    elif bad == "alignment":
        xyz = np.ndarray(xyz.shape, xyz.dtype, buffer=bytearray(xyz.nbytes + 1), offset=1)
    with pytest.raises(ValueError):
        batch.append(xyz, rings, edges, visible, ink)
    batch.append(*_rows())
    _, ends, faces, _, _, adjacent, signs = batch.take()
    assert ends == [3, 6, 9, 12] and faces == [1, 2, 3, 4]
    assert adjacent.tolist() == [[0, 1], [2, 3]] and signs.tolist() == [-1, -1]


def test_cancel_and_resume_across_mixed_groups(tmp_path, monkeypatch):
    original = Scene()
    original.layers.extend([Layer("A"), Layer("B")])
    for i in range(6):
        g = Group(name=str(i))
        g.layer = "A" if i % 2 else "B"
        g.mesh.add_face([V(i, 0, 0), V(i, 1, 0), V(i, 1, 1)])
        g.mesh.edges[0].soft = True
        original.groups.append(g)
    path = tmp_path / "groups.igz"
    igz.save_scene(original, path)
    mixed = Scene()
    igz.load_into(mixed, path)
    mixed.groups[2].mesh.faces[0].attrs["layer"] = "B"
    expected = hlr.collect_geometry(original, arrays=True, layers=True)
    calls = []
    monkeypatch.setattr(progress, "time", SimpleNamespace(monotonic=count().__next__))

    def stop(done):
        calls.append(done)
        if len(calls) == 5:
            raise RuntimeError("stopped")

    with progress.reporting(stop), pytest.raises(RuntimeError, match="stopped"):
        hlr.collect_geometry(mixed, arrays=True, layers=True)
    calls.clear()
    with progress.reporting(calls.append):
        resumed = hlr.collect_geometry(mixed, arrays=True, layers=True)
    assert len(calls) == 6
    for a, b in zip(expected, resumed, strict=True):
        np.testing.assert_array_equal(a, b)
    assert [type(g.mesh) is DeferredMesh for g in mixed.groups] == [
        True, True, False, True, True, True]


@pytest.mark.parametrize("flag", [1, 2, 127, 255])
def test_nonzero_mask_bytes_are_true_and_short_holes_are_omitted(flag):
    batch = _native.require().HlrPlanBatch(10, 15, 0)
    positions = np.arange(15, dtype=np.float64).reshape(5, 3)
    topology = tuple(np.array(ids, np.int64) for ids in ([2, 3, 4], [2, 1], [2]))
    edges = np.array([[2, 3]], np.int64)
    rows = (np.array([], np.uintp), np.array([0], np.uintp),
            np.array([[-1, 0]], np.int64), np.array([1], np.int8))
    mask = np.array([flag], dtype=np.uint8).view(bool)
    batch.append(positions, topology, edges, mask.tobytes(), rows)
    picked, ends, faces, _, _, pairs, _ = batch.take()
    np.testing.assert_array_equal(picked, positions[[2, 3]])
    assert (ends, faces, pairs.tolist()) == ([12], [16], [[-1, 0]])


def test_unmarked_edges_use_the_same_order_as_explicit_hard_rows():
    batch = _native.require().HlrPlanBatch(0, 0, 0)
    xyz, rings, edges, visible, _ = _rows()
    invalid = edges.copy()
    invalid[1, 1] = -1
    with pytest.raises(ValueError, match="drawing row index"):
        batch.append(xyz, rings, invalid, visible, None)
    batch.append(xyz, rings, edges, visible, None)
    batch.append(xyz, rings, edges, visible, (
        np.arange(len(edges), dtype=np.uintp), np.empty(0, np.uintp),
        np.empty((0, 2), np.int64), np.empty(0, np.int8)))
    _, ends, faces, hard, soft, adjacent, signs = batch.take()
    assert ends == [3, 6, 9, 12] and faces == [1, 2, 3, 4]
    assert hard.tobytes() == xyz[edges].tobytes() * 2
    assert not (len(soft) or len(adjacent) or len(signs))


def test_free_wires_and_edge_layers_survive_implicit_rows(tmp_path):
    source = Scene()
    source.layers.extend([Layer("Shell"), Layer("Outer")])
    for i in range(4):
        g = Group(name=str(i))
        g.layer = "Shell"
        a = V(i, .25, -1)
        e = g.mesh.add_edge(a, V(i, 1, -1))
        if i % 2:
            e.layer = "Outer"
        source.groups.append(g)
    path = tmp_path / "simple-lines.igz"
    igz.save_scene(source, path)
    loaded = Scene()
    igz.load_into(loaded, path)
    expected = hlr.collect_geometry(source, layers=True, arrays=True)
    for _ in range(2):
        actual = hlr.collect_geometry(loaded, layers=True, arrays=True)
        assert actual[5].tolist() == ["Shell", "Outer"] * 2
        for left, right in zip(expected, actual, strict=True):
            np.testing.assert_array_equal(left, right)
    assert all(type(g.mesh) is DeferredMesh for g in loaded.groups)
