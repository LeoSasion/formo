# SPDX-License-Identifier: GPL-3.0-or-later
"""Uncalibrated workbench projections are reusable only for identical input."""
from PySide6.QtGui import QVector3D as V

from core import _native, orient
from core.mesh import Face, Vertex
from scripts import formo_workbench as wb


def _count_cold(monkeypatch):
    monkeypatch.setattr(_native, "qt_hypot", lambda **kw: None)
    original = orient._project_faces
    calls = []

    def record(*args, **kwargs):
        calls.append(len(args[0]))
        return original(*args, **kwargs)

    monkeypatch.setattr(orient, "_project_faces", record)
    return calls


def test_visible_projection_is_value_based_and_resolves_current_corners(monkeypatch):
    calls = _count_cold(monkeypatch)
    memo = {}
    xyz = [(0., 0., 0.), (1., 0., 0.), (1., 1., 0.), (0., 1., 0.)]

    def query(faces):
        rows = {f: orient._face_shape(f) for f in faces}
        triangles = wb._triangles_from_shapes(rows, calibrate=False, nonplanar=set(),
                                              projection_cache=memo)
        for f in faces:
            live = {id(p.position) for ring in (f.loop, *f.hole_loops) for p in ring}
            assert all(id(p) in live for tri in triangles[f] for p in tri)
        return triangles

    def make(points):
        return Face([Vertex(V(*p)) for p in points])

    first, other = make(xyz), make(xyz)
    assert len(query([first])[first]) == 2
    assert len(query([other])[other]) == 2
    assert calls == [1]
    other.loop[0].position.setX(-0.)
    query([other])
    other.loop[2].position.setY(2.)
    query([other])
    other.loop.reverse()
    query([other])
    assert calls == [1] * 4
    # The same bytes with a different number of rings or faces must miss.
    outer, inner = make(xyz), make([(x * .5 + .25, y * .5 + .25, z) for x, y, z in xyz])
    query([outer, inner])
    query([Face(outer.loop, [inner.loop])])
    query([Face(outer.loop + inner.loop)])
    assert calls == [1, 1, 1, 1, 2, 1, 1]


def test_guide_snapshot_skips_only_identical_projections(monkeypatch):
    calls = _count_cold(monkeypatch)
    doc = wb.Document()
    try:
        f = doc.scene.mesh.add_face([V(), V(1, 0, 0), V(1, 1, 0), V(0, 1, 0)])
        original = doc.snapshot("unit")
        doc.command(dict(op="guide_point", point=[1., 2., 3.]))
        with_guide = doc.snapshot("unit")
        assert with_guide["mesh"]["triangles"] == original["mesh"]["triangles"]
        assert len(doc.guide_ids) == 1
        doc.command(dict(op="undo"))
        doc.snapshot("unit")
        doc.command(dict(op="redo"))
        doc.snapshot("unit")
        assert calls == [1]
        f.loop[2].position.setZ(1.)
        changed = doc.snapshot("unit")
        assert changed["mesh"]["triangles"] != original["mesh"]["triangles"]
        assert calls == [1, 1]
        second = wb.Document()
        try:
            second.scene.mesh.add_face([V(), V(1, 0, 0), V(1, 1, 1), V(0, 1, 0)])
            second.snapshot("unit")
            assert calls == [1, 1, 1]
        finally:
            second.close()
    finally:
        doc.close()
