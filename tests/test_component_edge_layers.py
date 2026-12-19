# SPDX-License-Identifier: GPL-3.0-or-later
"""Layer assignments follow the edge through both component transforms."""
import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core import layers
from core.group import Group, transformed_mesh
from core.mesh import Edge, Mesh
from scripts.formo_workbench import Document


def _mesh(wires):
    mesh = Mesh()
    mesh.add_face([V(), V(2, 0, 0), V(0, 2, 0)])
    mesh.edges[0].layer = "West"
    mesh.edges[2].layer = "东"
    for y in range(wires):
        mesh.add_edge(V(4, y, 0), V(5, y, 0))
    if wires:
        mesh.edges[-1].layer = "West"
    return mesh


def _labels(mesh, matrix=None):
    def point(p):
        return (matrix.map(p) if matrix is not None else p).toTuple()

    return {tuple(sorted((point(e.a), point(e.b)))): e.layer for e in mesh.edges}


@pytest.mark.parametrize("wires", [1, 507])
def test_mirrored_copy_keeps_face_edges_and_wires_on_their_layers(wires):
    mesh = _mesh(wires)
    transform = QMatrix4x4()
    transform.translate(3, 4, 5)
    transform.scale(-2, 1, 1)
    result = transformed_mesh(mesh, transform)
    assert _labels(result) == _labels(mesh, transform)
    assert not set(result.edges).intersection(mesh.edges)


@pytest.mark.parametrize("wires", [1, 507])
def test_welded_duplicate_keeps_the_last_explicit_layer(wires):
    mesh = _mesh(wires)
    a, b = mesh.edges[0].v0, mesh.edges[0].v1
    painted = Edge(b, a)
    painted.layer = "东"
    mesh.edges.extend([painted, Edge(a, b)])
    result = transformed_mesh(mesh, QMatrix4x4())
    assert _labels(result)[tuple(sorted((a.position.toTuple(), b.position.toTuple())))] == "东"


@pytest.mark.parametrize("parts", [False, True])
@pytest.mark.parametrize("wires", [0, 506, 507, 513])  # below, across and above the bulk threshold
def test_component_edge_layers_through_edit_history_and_reopen(tmp_path, parts, wires):
    doc = Document()
    path = tmp_path / "component.igz"
    try:
        scene = doc.scene
        scene.layers.extend([layers.Layer("West"), layers.Layer("东")])
        proto = _mesh(wires)
        first, second = Group(proto, "First"), Group(proto, "Second")
        scene.groups.extend([first, second])
        for group, offset in ((first, 6), (second, 10)):
            group.xform = QMatrix4x4()
            group.xform.translate(offset, 0, 0)
            if parts:
                child = Group(name="Part")
                child.mesh.add_edge(V(), V(0, 0, 1))
                child.xform = QMatrix4x4()
                group.children.append(child)

        def edit(op, **kwargs):
            doc.command(dict(op=op, **kwargs))
            doc.snapshot("s")
            assert layers.active_layer(scene) == layers.DEFAULT_LAYER

        doc.snapshot("s")
        before, world = _labels(proto), _labels(proto, first.xform)
        edit("enter_group", id=first.uid)
        assert _labels(first.mesh) == world and _labels(second.mesh) == before
        edit("rectangle", start=[40, 10, 0], end=[43, 12, 0])
        assert _labels(first.mesh).items() >= world.items()
        edit("leave_all_groups")
        after = _labels(first.mesh)
        assert first.mesh is second.mesh
        assert len(after) == len(before) + 4 and after.items() >= before.items()
        assert all(after[edge] is None for edge in after.keys() - before.keys())
        for _ in range(2):
            edit("undo")
            assert first.mesh is second.mesh and _labels(first.mesh) == before
            edit("redo")
            assert first.mesh is second.mesh and _labels(first.mesh) == after
        path.write_bytes(doc.recovery_download())
    finally:
        doc.close()
    saved = Document(path)
    try:
        a, b = saved.scene.groups
        assert a.mesh is b.mesh and _labels(a.mesh) == after
    finally:
        saved.close()
