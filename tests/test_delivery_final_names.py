# SPDX-License-Identifier: GPL-3.0-or-later
"""The object list is assembled after the revision and the model fingerprint."""
from types import SimpleNamespace

import pytest

from scripts import workbench_delivery as service
from tests.test_turkiye_delivery import example


def _scene(grouped):
    scene = example(grouped=grouped)
    scene.ifc_project.update(name="House", project_type="Model", delivery_version=2)
    tag = scene.groups[0].ifc if grouped else scene.mesh.faces[0].attrs["ifc"]
    return scene, tag


@pytest.mark.parametrize("grouped", [False, True])
def test_revision_reader_can_change_a_name_before_the_list_is_assembled(grouped):
    scene, tag = _scene(grouped)

    class Revision:
        @property
        def revision(self):
            tag["name"] = "revision"
            return 2

    doc = Revision()
    doc.scene = scene
    result = service.snapshot(doc)
    assert result["objects"][0]["name"] == "revision"


@pytest.mark.parametrize("grouped", [False, True])
def test_snapshot_keeps_a_late_name_change_during_an_unrelated_export(grouped):
    scene, tag = _scene(grouped)

    class PluginData(dict):
        def items(self):
            tag["name"] = "new from plugin serializer"
            return super().items()

    scene.plugin_data = PluginData(info=1)
    result = service.snapshot(SimpleNamespace(scene=scene, revision=3))
    assert result["objects"][0]["name"] == "new from plugin serializer"


@pytest.mark.parametrize("grouped", [False, True])
def test_no_stale_label_when_a_revision_removes_the_tag(grouped):
    scene, tag = _scene(grouped)

    class Revision:
        @property
        def revision(self):
            tag.clear()
            return 2

    doc = Revision()
    doc.scene = scene
    result = service.snapshot(doc)
    assert result["objects"] == []
