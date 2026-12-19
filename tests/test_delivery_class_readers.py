# SPDX-License-Identifier: GPL-3.0-or-later
"""Eligibility checks must not invoke a reader on the class itself."""
from types import SimpleNamespace

import pytest

from core.group import Group
from core.mesh import Face, Vertex
from core.scene import Scene
from scripts import workbench_delivery as service
from tests.test_turkiye_delivery import example


@pytest.mark.parametrize(("kind", "field"), [
    (Scene, "loose_mesh"), (Group, "ifc"), (Group, "children"),
    (Group, "xform"), (Group, "mesh"), (Face, "attrs"), (Face, "loop"),
    (Face, "hole_loops"), (Face, "normal"), (Face, "triangulate"),
    (Face, "vertices"), (Face, "_newell"), (Face, "holes"), (Vertex, "position"),
])
def test_report_accepts_instance_only_descriptors(monkeypatch, kind, field):
    scene = example(grouped=kind is Group)
    scene.ifc_project.update(name="Stage", project_type="Model", delivery_version=2)
    doc = SimpleNamespace(scene=scene, revision=2)
    expected = service.snapshot(doc)
    slot = vars(kind)[field]

    class Delegate:
        def __get__(self, obj, owner):
            if obj is None:
                raise AssertionError("no class-level access")
            return slot.__get__(obj, owner)

        def __set__(self, obj, value):
            return slot.__set__(obj, value)

    with monkeypatch.context() as patch:
        patch.setattr(kind, field, Delegate())
        actual = service.snapshot(doc)
    for key in ("objects", "report", "project", "revision"):
        assert actual[key] == expected[key]
