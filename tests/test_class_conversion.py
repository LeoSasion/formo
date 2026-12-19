# SPDX-License-Identifier: GPL-3.0-or-later
"""An extension may replace the Qt method on the class, before a batch reads any corner."""
from PySide6.QtGui import QVector3D as V

from core import _native, hlr, progress
from core.history import EraseSelectionCommand, History
from core.scene import Scene
from formats.meshexport import painted_triangles


def _grid():
    _native.qt_hypot()
    scene = Scene()
    for i in range(144):
        x, y = i % 12, i // 12
        scene.mesh.add_face([V(x, y, 0.), V(x+1, y, 0.), V(x+1, y+1, 0.), V(x, y+1, 0.)])
    return scene


def test_hiding_an_upcoming_face_when_a_class_method_reads_a_corner(monkeypatch):
    scene = _grid()
    mesh = scene.mesh
    point = mesh.faces[0].loop[0].position
    original = V.toTuple

    def read(self):
        if self is point:
            mesh.faces[-1].attrs["hidden"] = True
        return original(self)

    def collect():
        mesh.faces[-1].attrs.clear()
        return [x.tobytes() for x in hlr.collect_geometry(scene, layers=False, arrays=True)]

    monkeypatch.setattr(V, "toTuple", read)
    with progress.reporting(lambda _: None):
        expected = collect()
    assert mesh.faces[-1].attrs["hidden"]
    assert collect() == expected


def test_painted_rows_keep_one_read_per_appearance(monkeypatch):
    mesh = _grid().mesh
    point = mesh.faces[30].loop[2].position
    calls = []
    original = V.toTuple

    def read(self):
        if self is point:
            calls.append(True)
        return original(self)

    monkeypatch.setattr(V, "toTuple", read)
    items = list(painted_triangles((f, {}) for f in mesh.faces))
    assert len(items) == 144
    assert len(calls) == 4


def test_private_erase_snapshot_preserves_the_stored_vector(monkeypatch):
    scene = _grid()
    mesh = scene.mesh
    v = mesh.vertex(V(888., -3., 8.))
    point = v.position
    original = V.toTuple

    def read(self):
        if self is point:
            return 333., 0., 0.
        return original(self)

    monkeypatch.setattr(V, "toTuple", read)
    cmd = EraseSelectionCommand([], [mesh.faces[18]])
    h = History(scene)
    assert h.execute(cmd)
    assert cmd.snapshot["vpos"][v] == V(888., -3., 8.)
    assert h.undo() and v.position == V(888., -3., 8.)
