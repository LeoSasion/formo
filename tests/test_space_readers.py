# SPDX-License-Identifier: GPL-3.0-or-later
"""Closure and quantity reads may be supplied by extensions."""
from types import SimpleNamespace

from PySide6.QtGui import QVector3D

from core import bim, delivery_workflow as report
from core.mesh import Face, Vertex


def _space(x):
    face = Face([Vertex(QVector3D(p, q, r)) for p, q, r in
                 ((x, 0., 0.), (x+1., 0., 1.), (x+1., 1., 1.))])
    face.attrs["ifc"] = {"class":"IfcSpace"}
    return dict(name="space", faces=[face], **{"class": "IfcSpace"})


def test_quantity_hook_observes_the_result_of_custom_closure_first(monkeypatch):
    calls = []

    class Result:
        def __bool__(self):
            calls.append("bool")
            return True

    def volume(faces):
        calls.append("volume")
        return Result()

    def quantities(kind, faces):
        calls.append(kind)
        return None, [("area", "NetFloorArea", 123.)], None

    monkeypatch.setattr(bim, "face_set_volume", volume)
    monkeypatch.setattr(bim, "class_quantities", quantities)
    result = report.geometry_checks(SimpleNamespace(ifc_project={}), [_space(0.)])
    assert calls == ["volume", "bool", "IfcSpace"]
    assert not any(result.values())


def test_hole_corners_do_not_extend_the_room_overlap_box():
    a, b = _space(0.), _space(4.)
    a["faces"][0].hole_loops = [b["faces"][0].loop]
    assert not list(report._room_pairs([a, b]))


def test_solid_hook_can_change_a_later_room_after_the_first_pair(monkeypatch):
    a, b, c = [_space(0.) for _ in range(3)]
    original = Face.triangulate

    def visit(face, normal=None):
        for vertex in c["faces"][0].loop:
            vertex.position.setX(8.)
        return original(face, normal)

    monkeypatch.setattr(Face, "triangulate", visit)
    it = report._room_pairs([a, b, c])
    assert next(it) == (a, b)
    a["faces"][0].triangulate()
    assert not list(it)
