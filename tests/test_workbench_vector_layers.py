# SPDX-License-Identifier: GPL-3.0-or-later
"""Model-layer order, fills and cancellation in the workbench vector export."""

from itertools import count
from types import SimpleNamespace

import numpy as np
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native, hlr, progress
from core.hatches import WOOD
from core.layers import Layer
from core.section import SectionPlane
from formats.dxf_view import dxf_groups_by_layer
from scripts import formo_workbench as wb, workbench_vector as vector


def test_dxf_layer_and_class_keep_the_first_occurrence_together():
    unknown = "门\udfff"
    tags = [None, unknown, "", "VIEW", "VIEW", unknown, None, [], unknown, "VIEW", unknown]
    kinds = [2, 1, 0, 2, 0, 1, 1, 3, 2, 1, -1]
    points = np.arange(len(tags) * 4, dtype=float).reshape((-1, 4))
    ink = (.8, .7, .1)
    drawing = SimpleNamespace(kinds=np.array(kinds, dtype=np.int8), layers=tags, segs=points,
                              styles={unknown: (ink, "dashed", .4)})
    groups = dxf_groups_by_layer(drawing, "VIEW", True)
    expected = [
        ("VIEW-CORTE", [0]), ("VIEW-OCULTAS", [7]), (unknown + "-PERFIL", [1, 5]),
        ("VIEW", [2, 4]), ("VIEW-CORTE", [3]), ("VIEW-PERFIL", [6, 9]),
        (unknown + "-CORTE", [8]), (unknown, [10]),
    ]
    for (name, segs, *_), (want, rows) in zip(groups, expected, strict=True):
        assert name == want
        np.testing.assert_array_equal(segs, points[rows])
    assert groups[1][2] == "DASHED"
    assert groups[-2][2:] == ("CONTINUOUS", ink, None, None)
    assert groups[-1][2:] == ("DASHED", ink, None, .4)
    assert [g[0] for g in dxf_groups_by_layer(drawing, "VIEW", False)] == [
        name for name, _ in expected if name != "VIEW-OCULTAS"
    ]


def test_empty_layer_drawing_keeps_empty_cut_and_hidden_arrays():
    drawing = SimpleNamespace(kinds=np.empty(0, np.int8), layers=None, segs=np.empty((0, 4)))
    groups = dxf_groups_by_layer(drawing, "V", True)
    assert [(name, segs.shape) for name, segs, *_ in groups] == [
        ("V-CORTE", (0, 4)), ("V-OCULTAS", (0, 4))
    ]


def test_native_layer_rows_require_valid_parallel_columns():
    native = _native.require()
    kinds = np.array([0, 1, 3, 2], np.int64)
    tags = np.array(["X", None, None, "Y"], dtype=object)
    with pytest.raises(ValueError):
        native.dxf_layer_rows(kinds, tags[1:], "VIEW")
    odd = np.ndarray(kinds.shape, dtype=np.int64, buffer=bytearray(kinds.nbytes + 1), offset=1)
    with pytest.raises(ValueError):
        native.dxf_layer_rows(odd, tags, "VIEW")
    groups = native.dxf_layer_rows(kinds, tags[::-1], "VIEW")
    assert [ids.tolist() for ids in groups] == [[], [2], [0], [1], [3]]


def _cube(scene, layer):
    rings = [[V(0, 0, z), V(1, 0, z), V(1, 1, z), V(0, 1, z)] for z in (0, 1)]
    bottom, top = rings
    for j in range(4):
        rings.append([bottom[j-1], bottom[j], top[j], top[j-1]])
    for ring in rings:
        scene.mesh.add_face(ring).attrs["layer"] = layer.name


@pytest.mark.parametrize("tagged,plane,pattern", [
    (True, True, "solid"),
    (True, True, sorted(WOOD)[0]),
    (True, False, "solid"),
    (False, True, "solid"),
    (False, False, "solid"),
])
def test_hatched_dxf_respects_row_order_and_progress(monkeypatch, tagged, plane, pattern):
    doc = wb.Document()
    try:
        scene = doc.scene
        if tagged:
            scene.layers.append(Layer("Boards"))
        layer = scene.layers[-1]
        layer.hatch = pattern
        layer.hatch_cross = True
        _cube(scene, layer)
        if plane:
            scene.section_planes.append(SectionPlane(V(0, 0, .5), V(0, 0, 1), active=True))
        camera = dict(target=[.5, .5, .5], distance=3., yaw=-.4, pitch=.97,
                      fov_deg=47., perspective=False)
        args = dict(camera=camera, format="dxf")
        visits = []
        collect = hlr.collect_geometry

        def observe(*args, **kwargs):
            visits.append(kwargs.get("layers", False))
            return collect(*args, **kwargs)

        monkeypatch.setattr(hlr, "collect_geometry", observe)
        monkeypatch.setattr(progress, "time", SimpleNamespace(monotonic=count().__next__))
        data = vector.export(doc, args, wb.camera_home)
        # With a single model layer, untagged lines and tagged rings
        # reuse only the input arrays. No listener observes a second walk.
        assert visits == [tagged or plane]
        assert (b"-TRAMA" in data) == plane
        visits.clear()
        called = []
        with progress.reporting(called.append):
            assert vector.export(doc, args, wb.camera_home) == data
        assert visits == [tagged, True] and called

        def cancel_on_second_walk(done):
            if len(visits) == 2:
                raise InterruptedError

        visits.clear()
        with progress.reporting(cancel_on_second_walk), pytest.raises(InterruptedError):
            vector.export(doc, args, wb.camera_home)
        assert vector.export(doc, args, wb.camera_home) == data
        visits.clear()
        visible = scene.entity_visible
        scene.entity_visible = lambda entity: visible(entity)
        assert vector.export(doc, args, wb.camera_home) == data
        assert visits == [tagged, True]
        assert not doc.history.undo_stack
    finally:
        doc.close()
