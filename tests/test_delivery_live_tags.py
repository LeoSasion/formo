# SPDX-License-Identifier: GPL-3.0-or-later
"""Snapshot reuse stops where a project, tag, or writer supplies code."""
from types import SimpleNamespace

import pytest

from formats import igz
from scripts import workbench_delivery as service
from tests.test_turkiye_delivery import example


def _case(grouped):
    scene = example(grouped=grouped)
    scene.ifc_project.update(name="House", project_type="Model", delivery_version=2)
    tag = scene.groups[0].ifc if grouped else scene.mesh.faces[0].attrs["ifc"]
    return SimpleNamespace(scene=scene, revision=1), tag


@pytest.mark.parametrize("grouped", [False, True])
def test_delivery_reader_can_rename_an_object_in_place(grouped):
    doc, tag = _case(grouped)

    class LiveData(dict):
        def get(self, key, default=None):
            tag["name"] = "changed by field reader"
            return super().get(key, default)

    tag["delivery"] = LiveData()
    reply = service.snapshot(doc)
    assert tag["name"] == "changed by field reader"
    assert reply["objects"][0]["name"] == tag["name"]


@pytest.mark.parametrize("grouped", [False, True])
def test_save_hook_is_observed_before_the_final_object_list(monkeypatch, grouped):
    doc, tag = _case(grouped)
    original = igz.save_scene

    def save(*args, **kwargs):
        result = original(*args, **kwargs)
        tag["name"] = "changed by save hook"
        return result

    monkeypatch.setattr(igz, "save_scene", save)
    reply = service.snapshot(doc)
    assert tag["name"] == "changed by save hook"
    assert reply["objects"][0]["name"] == tag["name"]


@pytest.mark.parametrize("grouped", [False, True])
def test_nested_project_data_can_edit_the_model(grouped):
    doc, tag = _case(grouped)

    class LiveProject(dict):
        def get(self, key, default=None):
            tag["name"] = "changed by spatial lookup"
            return super().get(key, default)

    doc.scene.ifc_project["spatial"] = LiveProject()
    reply = service.snapshot(doc)
    assert tag["name"] == "changed by spatial lookup"
    assert reply["objects"][0]["name"] == tag["name"]
