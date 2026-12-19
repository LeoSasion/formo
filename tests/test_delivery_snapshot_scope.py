# SPDX-License-Identifier: GPL-3.0-or-later
"""A workbench report sees its current model, including extension-owned state."""
from types import SimpleNamespace

import pytest
from PySide6.QtGui import QVector3D as V

from core import bim, delivery_workflow as workflow, turkiye_delivery as fields
from scripts import workbench_delivery as service
from tests.test_turkiye_delivery import example


def _document(grouped, version):
    scene = example(grouped=grouped)
    scene.ifc_project.update(name="Sample", project_type="Fixture", delivery_version=version)
    return SimpleNamespace(scene=scene, revision=6)


def _tag(scene):
    return scene.groups[0].ifc if scene.groups else scene.mesh.faces[0].attrs["ifc"]


@pytest.mark.parametrize("version", [1, 2])
@pytest.mark.parametrize("grouped", [False, True])
def test_a_review_can_change_a_tag_before_the_geometry_read(monkeypatch, version, grouped):
    doc = _document(grouped, version)
    before = fields.object_issues
    observed = []
    geometry = workflow.geometry_checks

    def check(obj):
        _tag(doc.scene)["name"] = "after"
        return before(obj)

    def inspect(scene, objects):
        observed.append(objects[0]["name"])
        return geometry(scene, objects)

    monkeypatch.setattr(fields, "object_issues", check)
    monkeypatch.setattr(workflow, "geometry_checks", inspect)
    report = service.snapshot(doc)
    assert observed == ["after"]
    assert report["objects"][0]["name"] == "after"


@pytest.mark.parametrize("version", [1, 2])
@pytest.mark.parametrize("grouped", [False, True])
def test_last_read_happens_after_the_document_digest(monkeypatch, version, grouped):
    doc = _document(grouped, version)
    original = workflow.model_fingerprint

    def fingerprint(scene):
        value = original(scene)
        _tag(scene)["name"] = "after"
        return value

    monkeypatch.setattr(workflow, "model_fingerprint", fingerprint)
    assert service.snapshot(doc)["objects"][0]["name"] == "after"


def test_explicit_selection_does_not_narrow_the_full_model_checks(monkeypatch):
    doc = _document(False, 2)
    observed = []

    def track(scene, objects):
        observed.append(len(objects))
        return {k: [] for k in ("duplicates", "space_closed", "space_overlap",
                                 "storeys", "areas", "materials")}

    monkeypatch.setattr(workflow, "geometry_checks", track)
    fields.check_scene(doc.scene, [])
    assert observed == [1]


def test_a_report_does_not_cache_other_calls_or_world_placements():
    doc = _document(True, 2)
    before = service.snapshot(doc)
    g = doc.scene.groups[0]
    g.xform.translate(5., 4., 1.)
    after = service.snapshot(doc)
    assert before["report"]["model_fingerprint"] != after["report"]["model_fingerprint"]
    assert before["objects"] == after["objects"]
    g.ifc["name"] = "next"
    assert service.snapshot(doc)["objects"][0]["name"] == "next"


def test_modified_mesh_serial_is_observed_after_review(monkeypatch):
    doc = _document(False, 2)
    original = fields.object_issues
    before = bim.collect_objects(doc.scene)[0]["faces"]

    def check(obj):
        f = doc.scene.mesh.add_face([V(12, 0, 0), V(15, 0, 0), V(12, 1, 0)])
        bim.tag_faces([f], "IfcWall", "Second", 2)
        return original(obj)

    monkeypatch.setattr(fields, "object_issues", check)
    report = service.snapshot(doc)
    assert len(before) == 1
    assert len(report["objects"]) == 2
