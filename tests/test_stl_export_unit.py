# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""The STL export writes the unit the user picks, millimetres first (#513).

An STL records no unit and slicers read it as millimetres. The exporter
wrote the model's own metres, so a 15 x 25 mm part came into Simplify3D
1000x too small. ``save_stl`` takes the unit now (metres by default, for
callers that want the raw model), and Export ▸ STL asks, like the import.
"""
from __future__ import annotations

import os
import struct

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

import pytest  # noqa: E402
from PySide6.QtCore import QSettings  # noqa: E402
from PySide6.QtGui import QVector3D as V  # noqa: E402

from core.scene import Scene  # noqa: E402
from formats import stl as stl_format  # noqa: E402


def _part():
    """The report's part: a 15 x 25 mm plate."""
    sc = Scene()
    sc.mesh.add_face([V(0, 0, 0), V(0.015, 0, 0),
                      V(0.015, 0.025, 0), V(0, 0.025, 0)])
    return sc


def _extent(path):
    data = path.read_bytes()
    (n,) = struct.unpack_from("<I", data, 80)
    xs, ys = [], []
    for i in range(n):
        vals = struct.unpack_from("<12f", data, 84 + 50 * i)
        for k in (3, 6, 9):
            xs.append(vals[k]); ys.append(vals[k + 1])
    return max(xs) - min(xs), max(ys) - min(ys)


@pytest.mark.parametrize("unit, size", [
    ("mm", (15.0, 25.0)), ("cm", (1.5, 2.5)), ("m", (0.015, 0.025)),
])
def test_the_file_is_written_in_the_chosen_unit(tmp_path, unit, size):
    out = tmp_path / f"part-{unit}.stl"
    stl_format.save_stl(_part(), out, unit)
    w, h = _extent(out)
    assert w == pytest.approx(size[0], rel=1e-5)
    assert h == pytest.approx(size[1], rel=1e-5)


def test_without_a_unit_it_stays_in_metres(tmp_path):
    out = tmp_path / "part.stl"
    stl_format.save_stl(_part(), out)
    assert _extent(out) == pytest.approx((0.015, 0.025), rel=1e-5)


def test_exported_in_mm_and_imported_as_mm_keeps_the_size(tmp_path):
    out = tmp_path / "part.stl"
    stl_format.save_stl(_part(), out, "mm")
    mesh = stl_format.parse_stl(out, scale=stl_format.STL_UNITS["mm"])
    pts = [p for f in mesh.faces for p in f.vertices]
    w = max(p.x() for p in pts) - min(p.x() for p in pts)
    assert w == pytest.approx(0.015, rel=1e-5)


def _supply_records(monkeypatch, triangles):
    """Inject after the area filter so the binary writer also sees slivers."""
    import numpy as np
    from formats import meshexport

    points = np.asarray([[p.toTuple() for p in tri] for tri in triangles], dtype=np.float32)
    monkeypatch.setattr(meshexport, "export_triangle_batches", lambda faces: iter([points]))


@pytest.mark.parametrize("use_qt_normals", [False, True])
def test_stl_batches_keep_the_exact_qt_records(tmp_path, monkeypatch, use_qt_normals):
    from core import _native

    triangles = [
        (V(-0.0, 0.3, 0.2), V(0.21, -0.4, 0.15), V(0.27, 0.66, 0.09)),
        (V(-1, -3, 0), V(2, 0, -1), V(3, -1, 5)),
        (V(0, 0, 0), V(1e-7, 0, 0), V(0, 1e-7, 0)),
    ]
    _supply_records(monkeypatch, triangles)
    monkeypatch.setattr(stl_format, "_BATCH_SIZE", 2)
    if use_qt_normals:
        monkeypatch.setattr(_native, "qt_hypot", lambda: None)

    path = tmp_path / "batched.stl"
    stl_format.save_stl(_part(), path, "ft")
    scale = 1.0 / stl_format.STL_UNITS["ft"]
    expected = b"".join(
        struct.pack("<12fH", *stl_format._normal(*tri).toTuple(),
                    *(c * scale for p in tri for c in p.toTuple()), 0)
        for tri in triangles
    )
    assert path.read_bytes()[80:] == struct.pack("<I", len(triangles)) + expected


def test_stl_batch_rejects_scaling_past_float32(tmp_path, monkeypatch):
    triangles = [(V(3.4e38, 0, 0), V(0, 1, 0), V(0, 0, 1))]
    _supply_records(monkeypatch, triangles)

    with pytest.raises(ValueError, match="outside the supported range"):
        stl_format.save_stl(_part(), tmp_path / "overflow.stl", "mm")


def test_the_menu_asks_and_defaults_to_millimetres(tmp_path, monkeypatch):
    from PySide6.QtWidgets import QDialog
    import views.main_window as mw
    from views.main_window import MainWindow

    out = tmp_path / "part.stl"
    monkeypatch.setattr(mw.file_dialogs, "getSaveFileName",
                        lambda *a, **k: (str(out), ""))
    monkeypatch.setattr(QDialog, "exec", lambda self: QDialog.Accepted)
    QSettings().remove("export/stl_unit")
    win = MainWindow()
    try:
        win.viewport.scene.mesh.add_face(
            [V(0, 0, 0), V(0.015, 0, 0), V(0.015, 0.025, 0), V(0, 0.025, 0)])
        win.viewport.scene.version += 1
        win._on_export_stl()
        assert _extent(out) == pytest.approx((15.0, 25.0), rel=1e-5)
        assert QSettings().value("export/stl_unit") == "mm"
    finally:
        win._saved_version = win.viewport.scene.version
        win.close()


@pytest.mark.parametrize("calibrated", [True, False])
def test_batch_geometry_matches_individual_stl_records(tmp_path, monkeypatch, calibrated):
    from core import _native
    from core.group import Group
    from PySide6.QtGui import QMatrix4x4

    sc = _part()
    group = Group(name="perforated plate")
    group.mesh.add_face([V(0, 0, 0), V(5, 0, 0), V(5, 6, 0), V(0, 6, 0)],
                        [[V(1, 1, 0), V(1, 3, 0), V(2, 3, 0), V(2, 1, 0)]])
    group.mesh.add_face([V(7, 0, 0), V(7, 0, 2), V(9, 1, 2), V(10, 1, 1), V(9, 1, 0)])
    group.xform = QMatrix4x4()
    group.xform.rotate(23, 1, 2, 3)
    group.xform.scale(-0.5, 1.25, 3.5)
    sc.groups.append(group)
    if not calibrated:
        monkeypatch.setattr(_native, "qt_hypot", lambda **kw: None)
    triangles = list(stl_format.iter_triangles(sc))
    assert len(triangles) >= 12
    expected = b"".join(
        struct.pack("<12fH", *stl_format._normal(*tri).toTuple(),
                    *(c * 1000 for p in tri for c in p.toTuple()), 0)
        for tri in triangles)
    monkeypatch.setattr(stl_format, "_BATCH_SIZE", 3)
    path = tmp_path / "plate.stl"
    stl_format.save_stl(sc, path, "mm")
    assert path.read_bytes()[80:] == struct.pack("<I", len(triangles)) + expected


def test_triangulation_error_preserves_existing_file(tmp_path):
    from types import SimpleNamespace

    class Unreadable:
        def triangulate(self):
            raise ValueError("broken fixture")

    path = tmp_path / "original.stl"
    path.write_bytes(b"keep me")
    with pytest.raises(ValueError, match="broken fixture"):
        stl_format.save_stl(SimpleNamespace(faces=[*_part().mesh.faces, Unreadable()]), path)
    assert path.read_bytes() == b"keep me"


def test_render_order_and_dynamic_visibility_during_iteration():
    from core.group import Group

    scene = _part()
    mesh = scene.mesh
    first = mesh.faces[0]
    second = mesh.add_face([V(1, 0, 0), V(2, 0, 0), V(1, 1, 0)])
    group = Group(name="nested")
    child = Group(name="child")
    a = group.mesh.add_face([V(2, 0, 0), V(3, 0, 0), V(2, 1, 0)])
    b = child.mesh.add_face([V(4, 0, 0), V(5, 0, 0), V(4, 1, 0)])
    group.children = [child]
    scene.groups.append(group)
    assert list(stl_format._faces(scene)) == [first, second, a, b]
    faces = scene.render_faces()
    assert next(faces) is first
    second.attrs["hidden"] = True
    assert list(faces) == [a, b]
