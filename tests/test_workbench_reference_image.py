# SPDX-License-Identifier: GPL-3.0-or-later
"""The image tool places non-topological reference entities through the existing uploader."""
import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D

from core.group import Group
from core.history import MoveGroupCommand
from scripts.formo_workbench import Document
from tests.test_workbench_materials import raster


def _place(doc, **overrides):
    uploaded = doc.material_assets.upload(raster(), "plan.png")
    command = {"op": "place_image", "texture": uploaded["texture"], "name": "Plan",
               "origin": [1, 2, 3], "u": [4, 0, 0], "v": [0, 0, 2]}
    doc.command({**command, **overrides})


def test_reference_image_can_be_hidden_undone_and_reopened_without_mesh_changes(tmp_path):
    doc = Document()
    _place(doc)
    assert doc.scene.image_planes[0].aspect == 0.5
    wire = doc.snapshot("test")["mesh"]
    assert not wire["edges"] and not wire["triangles"]
    [image] = wire["reference_images"]
    assert image["corners"] == [(1, 2, 3), (5, 2, 3), (5, 2, 5), (1, 2, 5)]
    assert image["texture"] in wire["textures"]
    doc.scene.layer("Images").visible = False
    assert "reference_images" not in doc.snapshot("test")["mesh"]
    doc.scene.layer("Images").visible = True
    doc.command({"op": "undo"})
    assert not doc.scene.image_planes and doc.scene.layer("Images") is None
    doc.command({"op": "redo"})
    path = tmp_path / "plan.igz"
    path.write_bytes(doc.recovery_download())
    reopened = Document(path, embedded_only=True)
    assert reopened.snapshot("test")["mesh"]["reference_images"] == [image]
    assert not reopened.scene.mesh.faces


def test_reference_image_respects_nested_placement_without_topology():
    doc = Document()
    _place(doc)
    group = Group(name="Reference")
    group.images = [doc.scene.image_planes.pop()]
    group.xform = QMatrix4x4()
    group.xform.translate(2, 3, 5)
    doc.scene.groups.append(group)
    snapshot = doc.snapshot("test")
    [image] = snapshot["mesh"]["reference_images"]
    assert image["corners"][0] == (3, 5, 8)
    assert snapshot["objects"][0]["bounds"] == [[3, 5, 8], [7, 5, 10]]
    command = MoveGroupCommand(group, QVector3D(4, 2, 1))
    doc._execute(command)
    assert doc.transformed_groups(command, placements_only=True) is None
    assert doc.transformed_groups(command) is None
    snapshot = doc.snapshot("test")
    [image] = snapshot["mesh"]["reference_images"]
    assert image["corners"][0] == (7, 7, 9)
    assert snapshot["objects"][0]["bounds"] == [[7, 7, 9], [11, 7, 11]]


def test_reference_image_rejects_unuploaded_material_paths():
    doc = Document()
    texture = doc.material_assets.register({"path": "other.png"})
    with pytest.raises(ValueError, match="uploaded"):
        _place(doc, texture=texture)
    assert not doc.scene.image_planes


@pytest.mark.parametrize("invalid", [{"texture": "plan.png"}, {"u": [0, 0, 0]}, {"v": [1, 0, 2]}])
def test_reference_image_requires_a_session_asset_and_valid_frame(invalid):
    doc = Document()
    with pytest.raises(ValueError):
        _place(doc, **invalid)
    assert not doc.scene.image_planes and not doc.history.undo_stack
