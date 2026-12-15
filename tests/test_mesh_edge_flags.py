# SPDX-License-Identifier: GPL-3.0-or-later
"""Active mesh display and ordinary edge ids in the workbench snapshot."""
import itertools

import pytest
from PySide6.QtGui import QVector3D

from core import _native, layers
from core.group import Group
from core.mesh import Edge, Vertex
from core.scene import Scene
from scripts import formo_workbench as wb


@pytest.mark.parametrize("name", ["", layers.DEFAULT_LAYER, "层", "\ud800", "\0", "e\u0301", "é"])
def test_inherited_labels_omitted_geometry_seams_and_duplicates(name):
    check = _native.require().mesh_display_flags
    default = layers.DEFAULT_LAYER
    for visible, locked in itertools.product((False, True), repeat=2):
        states = [(name, visible, locked), (name, not visible, not locked), ("é", True, True)]
        choices = [(n, hide, seam) for n in (name, "", default, "missing", "é")
                   for hide, seam in itertools.product((False, True), repeat=2)]
        scene = Scene()
        scene.layers[:] = [layers.Layer(*state) for state in states]
        owner = Group()
        owner.layer = name
        scene._edit_stack = [{"group": owner}]
        scene.mesh.edges = [Edge(None, None) for _ in choices]
        expected = []
        for edge, (label, omit, seam) in zip(scene.mesh.edges, choices):
            edge.layer = label
            edge.soft = seam
            expected.append(0 if omit or not scene.entity_visible(edge)
                            else 3 if wb.editable_edge(scene, edge) else 1)
        assert list(check(states, choices, default, name)) == expected
    assert not check([], [], default, "")


def _edges():
    a, b = (Vertex(QVector3D(x, 0., 0.)) for x in (4., 5.))
    return [Edge(a, b) for _ in range(289)]


def test_visibility_and_pickability_are_independent_across_edit_stack():
    scene = Scene()
    scene.layers = [layers.Layer("A", False), layers.Layer("B", True, True),
                    layers.Layer(layers.DEFAULT_LAYER, True)]
    a, b = Group(), Group()
    a.layer = "B"
    scene._edit_stack = [{"group": a}, {"group": b}]
    edges = scene.mesh.edges = _edges()
    for i, edge in enumerate(edges):
        edge.soft = i % 13 == 6
        edge.hidden = i % 11 == 5
        edge.layer = (None, "", "A", "B", layers.DEFAULT_LAYER, "C")[i % 6]
    for b.layer in (None, "A", layers.DEFAULT_LAYER, "C"):
        flags = wb._active_edge_flags(scene, edges, {})
        assert flags is not None
        assert [bool(code & 2) for code in flags] == [wb.editable_edge(scene, e) for e in edges]
        assert [bool(code & 1) for code in flags] == [scene.entity_visible(e) for e in edges]


def test_id_creation_with_dynamic_edge_state(monkeypatch):
    doc = wb.Document()
    try:
        scene = doc.scene
        edges = scene.mesh.edges = _edges()
        changed = edges[-1]
        original = scene.entity_display_state
        calls = []

        def read(edge):
            calls.append(edge)
            if edge is edges[1]:
                changed.soft = True
            return original(edge)

        monkeypatch.setattr(scene, "entity_display_state", read)
        assert wb._active_edge_flags(scene, edges, {}) is None
        doc.snapshot("s")
        assert calls[:2] == edges[:2]
        assert changed not in doc.edge_ids
        assert len(doc.edge_ids) == len(edges) - 1
    finally:
        doc.close()


def test_late_id_can_see_state_changed_by_an_earlier_generator(monkeypatch):
    doc = wb.Document()
    try:
        edges = doc.scene.mesh.edges = _edges()
        new_id = wb.uuid4

        def generate():
            edges[-1].hidden = True
            return new_id()

        monkeypatch.setattr(wb, "uuid4", generate)
        doc.snapshot("s")
        assert list(doc.edge_ids) == edges[:-1]
    finally:
        doc.close()


def test_edge_layer_objects_are_not_coerced_or_traversed_early():
    class Label:
        def __bool__(self):
            raise AssertionError("read a custom layer too early")

    scene = Scene()
    edges = scene.mesh.edges = _edges()
    edges[17].layer = Label()
    assert wb._active_edge_flags(scene, edges, {}) is None
