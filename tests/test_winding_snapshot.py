# SPDX-License-Identifier: GPL-3.0-or-later
"""Keep old plane ownership even when the live loops no longer exist."""
import struct

import pytest
from PySide6.QtGui import QVector3D as V

from core import _native, topology
from core.history import EraseSelectionCommand, History
from core.scene import Scene


def _tiles(reverse=False):
    if _native.qt_hypot() is None:
        pytest.skip("Qt retains the live winding visitor")
    s = Scene()
    m = s.mesh
    for i in range(144):
        x, y = i % 12, i // 12
        ring = [V(x, y, -0.), V(x+1, y, 0.), V(x+1, y+1, -0.), V(x, y+1, 0.)]
        m.add_face(ring[::-1] if reverse and i % 9 == 4 else ring)
    return s


def _bytes(records):
    return [(f, struct.pack("<3f", *n.toTuple()),
             [struct.pack("<3f", *v.toTuple()) for v in points],
             holes, struct.pack("<6d", *box))
            for f, n, points, holes, box in records]


def test_old_normals_and_positions_survive_winding_changes():
    m = _tiles(True).mesh
    saved = topology.winding_footprint(m, defer=True)
    original = topology.winding_footprint(m)
    assert type(saved) is topology._WindingRows
    m.vertices[0].position.setZ(1234.)
    m.faces[1].loop.clear()
    m.faces[2].loop.reverse()
    m.faces.clear()
    assert _bytes(saved.expand()) == _bytes(original)
    first = saved.expand()
    first[0][1].setX(42.)
    first[0][2][0].setZ(-500.)
    assert _bytes(saved.expand()) == _bytes(original)


@pytest.mark.parametrize("reverse", [True, False])
def test_only_mixed_orientations_need_to_expand(monkeypatch, reverse):
    s = _tiles(reverse)
    m, h = s.mesh, History(s)
    real = topology._WindingRows.expand
    calls = []

    def record(rows):
        calls.append(len(rows.faces))
        return real(rows)

    monkeypatch.setattr(topology._WindingRows, "expand", record)
    before = m.capture_state()
    command = EraseSelectionCommand([], [m.faces[0]])
    assert h.execute(command)
    after = m.capture_state()
    assert calls == ([144] if reverse else [])
    assert h.undo()
    assert m.capture_state() == before
    assert h.redo()
    assert m.capture_state() == after
    assert calls == ([144, 144] if reverse else [])


def test_holes_are_copied_before_deletion():
    m = _tiles().mesh
    m.faces[6].hole_loops.append(m.faces[-1].loop[:])
    records = topology.winding_footprint(m, defer=True)
    assert type(records) is list
    assert len(records[6][3]) == 1
    x = records[6][3][0][0].x()
    m.faces[-1].loop[0].position.setX(-1.)
    assert records[6][3][0][0].x() == x
