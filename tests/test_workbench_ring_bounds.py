# SPDX-License-Identifier: GPL-3.0-or-later
"""Outer-ring bounds reuse the exact corners of the private drawing reply."""
import numpy as np
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native
from scripts import formo_workbench as wb


def _feed(xyz, starts, faces, boxes, *, flags=None):
    return _native.require().triangulate_faces(
        xyz, starts, faces, True, None, np.zeros((len(xyz), 2)),
        probes=False, offsets=True, planarity=flags, outer_bounds=boxes)


def test_only_outer_corners_and_first_signed_zero_survive():
    # A far-away hole deliberately exercises the extent independently
    # of polygon validity. Degenerate triangles also keep their bounds.
    xyz = np.array([
        [-0., -4., 1.], [+0., 8., -2.], [0., 0., 7.],
        [9., 11., -20.], [10., 11., -20.], [10., 12., -20.],
        [3., +0., 2.], [3., -0., 2.], [3., 0., 2.],
    ], dtype=np.float32)
    boxes = np.empty((2, 2, 3), dtype=np.float32)
    _feed(xyz, [0, 3, 6, 9], [0, 2, 3], boxes)
    expected = np.array([wb.bounds(xyz[:3]), wb.bounds(xyz[6:])])
    assert boxes.tobytes() == expected.tobytes()


@pytest.mark.parametrize("mode", ["shape", "read-only", "stride", "alias", "unaligned", "empty"])
def test_bad_output_is_rejected_before_writing_any_result(mode):
    xyz = np.arange(18, dtype=np.float32).reshape(6, 3)
    boxes = np.full((2, 2, 3), -8., dtype=np.float32)
    flags = np.full(2, 71, dtype=np.int8)
    rings = [0, 3, 6]
    if mode == "shape":
        boxes = boxes[:1]
    elif mode == "read-only":
        boxes.setflags(write=False)
    elif mode == "stride":
        boxes = boxes[:, ::-1]
    elif mode == "unaligned":
        boxes = np.ndarray((2, 2, 3), buffer=bytearray(49), offset=1, dtype=np.float32)
    elif mode == "alias":
        boxes = xyz[:4].reshape(2, 2, 3)
    else:
        rings = [0, 0, 6]
    before = boxes.tobytes()
    with pytest.raises(ValueError, match="outer bounds"):
        _feed(xyz, rings, [0, 1, 2], boxes, flags=flags)
    assert boxes.tobytes() == before
    assert flags.tolist() == [71, 71]


@pytest.fixture
def doc():
    d = wb.Document()
    try:
        mesh = d.scene.mesh
        for i in range(520):
            x = i * 4.
            face = mesh.add_face([V(x, -0., 1.), V(x+3, 0., 1.), V(x+3, 3., 1.), V(x, 3., 1.)])
            if i == 9:
                mesh.add_hole(face, [V(x+1, 1., 1.), V(x+1, 2., 1.), V(x+2, 1., 1.)])
        mesh.faces[11].attrs["hidden"] = True
        mesh.faces[17].interior = True
        yield d
    finally:
        d.close()


def test_changed_visible_and_interior_faces_keep_the_same_serialized_boxes(doc, monkeypatch):
    seen = []
    empty = np.empty

    def record(*args, **options):
        array = empty(*args, **options)
        if array.shape == (518, 2, 3):
            seen.append(array)
        return array

    monkeypatch.setattr(np, "empty", record)
    for z in (1., -3.5):
        doc.scene.mesh.faces[15].loop[1].position.setZ(z)
        public = doc.snapshot("s")
        private = doc.snapshot("s", _wire=True)
        assert wb._compact_json(public).encode() == wb._snapshot_json(private)
        assert wb._compact_json(private) == wb._compact_json(public)
        expected = [wb.bounds([v.position.toTuple() for v in f.loop]) for f in doc.scene.mesh.faces
                    if not f.interior and not f.attrs.get("hidden")]
        assert seen[-1].tobytes() == np.array(expected, dtype=np.float32).tobytes()
    assert len(seen) == 2


def test_overridden_bounds_readers_are_not_bypassed(doc, monkeypatch):
    calls = []
    original = wb.bounds

    def visit(points):
        calls.append(points)
        if len(calls) == 23:
            raise RuntimeError("custom bounds")
        return original(points)

    monkeypatch.setattr(wb, "bounds", visit)
    with pytest.raises(RuntimeError, match="custom bounds"):
        doc.snapshot("s", _wire=True)
    assert len(calls) == 23

def test_table_callback_can_publish_double_precision_after_flag_check():
    reads = []
    watch = None

    class Observed(wb.Document):
        def __getattribute__(self, name):
            if name == "face_ids" and watch is not None:
                reads.append(name)
                if len(reads) == 521:
                    watch.toTuple = lambda: (16777217., 0., 0.)
            return super().__getattribute__(name)

    doc = Observed()
    try:
        mesh = doc.scene.mesh
        for i in range(520):
            x = i * 2.
            mesh.add_face([V(x, 0., 0.), V(x+1, 0., 0.), V(x, 1., 0.)])
        watch = mesh.faces[-1].loop[1].position
        reply = doc.snapshot("s", _wire=True)
        assert len(reads) > 521
        assert reply["objects"][-1]["bounds"][1][0] == 16777217.
    finally:
        doc.close()


def test_preexisting_placement_hooks_keep_their_signatures(doc, monkeypatch):
    original = wb._placement_indices
    calls = []

    def legacy(shapes, *, calibrate, planarity=None, projection_cache=None):
        calls.append(len(shapes))
        return original(shapes, calibrate=calibrate, planarity=planarity,
                        projection_cache=projection_cache)

    monkeypatch.setattr(wb, "_placement_indices", legacy)
    doc.snapshot("s", _wire=True)
    assert 518 in calls


@pytest.mark.parametrize("target", ["triangulate_face_indices", "triangles_by_face"])
def test_readers_installed_before_workbench_import_still_get_original_arguments(doc, monkeypatch, target):
    import importlib.util
    import sys

    from core import orient
    from formats import meshexport

    _native.qt_hypot()
    owner = orient if target == "triangulate_face_indices" else meshexport
    old = getattr(owner, target)
    calls = []

    def legacy(*args, **options):
        assert "outer_bounds" not in options
        assert "corners" not in options
        calls.append(len(args[0]))
        return old(*args, **options)

    monkeypatch.setattr(owner, target, legacy)
    # Keep other importers' module and its existing documents intact.
    name = "scripts._test_preinstalled_reader"
    spec = importlib.util.spec_from_file_location(name, wb.__file__)
    current = importlib.util.module_from_spec(spec)
    monkeypatch.setitem(sys.modules, name, current)
    spec.loader.exec_module(current)
    session = current.Document()
    try:
        session.scene = doc.scene
        expected = session.snapshot("s")
        calls.clear()
        reply = session.snapshot("s", _wire=True)
        assert 518 in calls
        assert current._snapshot_json(reply) == current._compact_json(expected).encode()
    finally:
        session.close()


@pytest.mark.parametrize("target", ["_placement_indices", "triangulate_face_indices", "triangles_by_face"])
def test_legacy_reader_installed_while_allocating_rows(doc, monkeypatch, target):
    _native.qt_hypot()
    old = getattr(wb, target)
    original = np.empty
    calls = []

    def legacy(*args, **options):
        assert not {"outer_bounds", "corners", "corner_rows"}.intersection(options)
        calls.append(len(args[0]))
        return old(*args, **options)

    def install(*args, **options):
        res = original(*args, **options)
        if res.shape == (518, 2, 3):
            monkeypatch.setattr(wb, target, legacy)
        return res

    public = doc.snapshot("s")
    monkeypatch.setattr(np, "empty", install)
    result = doc.snapshot("s", _wire=True)
    assert 518 in calls
    assert wb._snapshot_json(result) == wb._compact_json(public).encode()


def test_no_faces_and_filtered_triangles():
    boxes = np.empty((0, 2, 3), dtype=np.float32)
    _feed(np.empty((0, 3), dtype=np.float32), [0], [0], boxes)
    xyz = np.array([[-0., 0., 0.], [1., 0., 0.], [0., 1., 0.]], dtype=np.float32)
    boxes = np.empty((1, 2, 3), dtype=np.float32)
    triangles, _, _ = _native.require().triangulate_faces(
        xyz, [0, 3], [0, 1], True, None, xyz[:, :2].astype(np.float64),
        min_area=10., probes=False, outer_bounds=boxes)
    assert len(triangles) == 0
    assert boxes.tobytes() == np.array([wb.bounds(xyz)]).tobytes()
