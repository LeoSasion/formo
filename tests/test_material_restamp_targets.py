# SPDX-License-Identifier: GPL-3.0-or-later
"""A registry edit has three distinct scopes for faces, containers and edges."""
import pytest

from core.group import Group
from core.history import EditTexturedMaterialCommand, RestampMaterialCommand
from core.materials import Material
from scripts.formo_workbench import Document
from PySide6.QtGui import QVector3D as V


@pytest.fixture
def model():
    d = Document()
    scene = d.scene
    material = Material("Clay", (.2, .3, .4), {"path": "clay.png", "sw": 2, "sh": 3})
    scene.materials[material.name] = material
    first = Group()
    second = Group(first.mesh)
    kept = Group()
    branch = Group()
    branch.children.extend([first, second])
    scene.groups.append(branch)
    scene.kept_components.append(kept)
    for owner in (first, second, kept):
        owner.material = material.face_attrs()
    for m in (first.mesh, kept.mesh, scene.loose_mesh):
        face = m.add_face([V(), V(1., 0., 0.), V(0., 1., 0.)])
        face.attrs.update(material.face_attrs())
        m.edges[0].material = material.face_attrs()
        m._chunk_dirty = m._attrs_dirty = False
    try:
        yield d, first, second, kept
    finally:
        d.close()


def test_nested_shared_faces_and_kept_edge_have_separate_scopes(model):
    d, first, second, kept = model
    scene = d.scene
    owners = (first, second, kept)
    meshes = (scene.loose_mesh, first.mesh, kept.mesh)
    serials = [m._mut_serial for m in meshes]
    paints = [g.material for g in owners]
    edge_paints = [m.edges[0].material for m in meshes]
    cmd = RestampMaterialCommand("Clay", Material("Sand", (.17, .32, .71)))
    d._execute(cmd)
    assert [g.material["mat"] for g in owners] == ["Sand", "Sand", "Clay"]
    assert [m.faces[0].attrs["mat"] for m in meshes] == ["Sand", "Sand", "Clay"]
    assert all(m.edges[0].material["mat"] == "Sand" for m in meshes)
    assert all(m._attrs_dirty and m._chunk_dirty for m in (first.mesh, scene.groups[0].mesh))
    assert not kept.mesh._attrs_dirty
    for i, m in enumerate(meshes):
        assert m._mut_serial == serials[i] + (i != 2)
    assert d.history.undo()
    assert all(g.material is p for g, p in zip(owners, paints))
    assert all(m.edges[0].material is p for m, p in zip(meshes, edge_paints))
    assert d.history.redo()
    assert first.mesh._mut_serial == serials[1] + 3
    assert kept.mesh._mut_serial == serials[2]


def test_resize_preserves_individual_texture_origins_and_undo_identity(model):
    d, first, second, kept = model
    first.material["texture"]["origin"] = (.1, .2)
    second.material["texture"]["origin"] = (.3, .4)
    face = first.mesh.faces[0]
    face.attrs["texture"]["origin"] = (.5, .6)
    old = face.attrs["texture"]
    d._execute(EditTexturedMaterialCommand("Clay", None, size=(9., 6., 5.)))
    assert first.material["texture"]["origin"] == (.1, .2)
    assert second.material["texture"]["origin"] == (.3, .4)
    assert face.attrs["texture"]["origin"] == (.5, .6)
    assert face.attrs["texture"]["sw"] == 9.
    assert kept.material["texture"]["sw"] == 2
    assert kept.mesh.edges[0].material["texture"]["sw"] == 9.
    assert d.history.undo()
    assert face.attrs["texture"] is old
    assert d.history.redo()
    assert face.attrs["texture"]["sw"] == 9.


def test_no_face_matches_does_not_bump_mesh_serial(model):
    d, first, _, _ = model
    serial = first.mesh._mut_serial
    first.mesh.faces[0].attrs["mat"] = "Other"
    d._execute(RestampMaterialCommand("Clay", Material("Sand")))
    assert first.material == {"mat": "Sand"}
    assert first.mesh._mut_serial == serial
    assert d.history.undo()
    assert first.mesh._mut_serial == serial
