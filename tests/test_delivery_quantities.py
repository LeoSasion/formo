# SPDX-License-Identifier: GPL-3.0-or-later
"""Quantities and room bounds belong to a single complete workbench read."""
from types import SimpleNamespace

from PySide6.QtGui import QMatrix4x4, QVector3D as V
import pytest

from core import bim, delivery_workflow, turkiye_delivery
from core.group import Group
from scripts import workbench_delivery
from tests.test_ifc43_export import _box_scene


def inspect(scene):
    objects = bim.collect_objects(scene)
    fields = turkiye_delivery.field_report(scene.ifc_project, objects)
    expected = delivery_workflow.evaluate_objects(scene, fields, objects)
    result = workbench_delivery.snapshot(SimpleNamespace(scene=scene, revision=5))
    assert result["report"] == expected
    assert len(result["objects"]) == len(objects)
    return expected["model_fingerprint"]


@pytest.mark.parametrize("version", [1, 2])
def test_room_collection_observes_the_current_transform_and_original_overlap_order(version):
    scene = _box_scene("IfcSpace")
    scene.ifc_project["delivery_version"] = version
    group = Group(_box_scene("IfcSpace").mesh)
    bim.tag_group(group, "IfcSpace", "B")
    scene.groups.append(group)
    observed = []
    for offset, overlap, duplicate in [(4., False, False), (2., True, False), (0., True, True),
                                       (8., False, False), (4., False, False)]:
        matrix = QMatrix4x4()
        matrix.translate(offset, 0., 0.)
        group.xform = matrix
        observed.append(inspect(scene))
        checks = delivery_workflow.geometry_checks(scene, bim.collect_objects(scene))
        assert bool(checks["space_overlap"]) is overlap
        assert bool(checks["duplicates"]) is duplicate
    assert observed[0] == observed[-1]
    assert len(set(observed)) == 4


@pytest.mark.parametrize("hole", [False, True])
def test_open_space_does_not_shift_closed_room_indices_or_reuse_a_stale_volume(hole):
    scene = _box_scene("IfcSpace")
    scene.ifc_project["delivery_version"] = 2
    holes = [[V(0.4, 0.4, 0), V(0.4, 0.6, 0), V(0.6, 0.6, 0), V(0.6, 0.4, 0)]] if hole else None
    floor = scene.mesh.add_face([V(0, 0, 0), V(1, 0, 0), V(1, 1, 0), V(0, 1, 0)], holes)
    bim.tag_faces([floor], "IfcSpace", "open", 2)
    group = Group(_box_scene("IfcSpace").mesh)
    bim.tag_group(group, "IfcSpace", "last")
    scene.groups.append(group)
    inspect(scene)
    objects = bim.collect_objects(scene)
    checks = delivery_workflow.geometry_checks(scene, objects)
    assert checks["space_closed"] == ["open"]
    assert checks["space_overlap"] == [objects[0]["name"] + " / last"]
    for obj in objects:
        obj["volume"] = None if obj["volume"] else 99.
        obj["area"] = 0.
    assert delivery_workflow.geometry_checks(scene, objects) == checks
