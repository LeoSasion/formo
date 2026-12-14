# SPDX-License-Identifier: GPL-3.0-or-later
"""Closing a shared component coalesces edits, including the active layer."""
from contextlib import contextmanager

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core import layers
from core.group import Group
from core.history import CompoundCommand
from scripts import formo_workbench as wb


@contextmanager
def session(kind):
    doc = wb.Document()
    try:
        scene = doc.scene
        scene.layers.extend([layers.Layer("East"), layers.Layer("West")])
        scene.layer("East").visible = False
        scene.layer("East").locked = True
        scene.mesh.add_face([V(), V(3, 0, 0), V(0, 3, 0)])
        scene.mesh.edges[0].layer = "West"
        first = Group(name="First")
        first.mesh.add_face([V(), V(3, 0, 0), V(0, 3, 0)])
        other = Group(first.mesh, name="Other")
        other.layer = "West"
        for group, x in ((first, 15.), (other, 25.)):
            group.xform = QMatrix4x4()
            group.xform.translate(x, 0., 0.)
        scene.groups.extend([first, other])
        if kind != "plain":
            child = Group(name="Part")
            child.mesh.add_face([V(), V(3, 0, 0), V(0, 3, 0)])
            copy = Group(child.mesh, name="Part")
            for parent, part in ((first, child), (other, copy)):
                part.xform = QMatrix4x4()
                parent.children.append(part)

        def command(op, **args):
            doc.command(dict(op=op, **args))
            return doc.snapshot("s")

        doc.snapshot("s")
        command("enter_group", id=first.uid)
        if kind == "nested":
            command("enter_group", id=first.children[0].uid)
        yield doc, command
    finally:
        doc.close()


def labels(s):
    return tuple(layers.layer_of(obj) for coll in
                 (s.loose_mesh.faces, s.loose_mesh.edges, s.groups) for obj in coll)


def draw(command):
    command("rectangle", start=[40, 10, 0], end=[43, 12, 0])


@pytest.mark.parametrize("kind", ["plain", "parts", "nested"])
@pytest.mark.parametrize("early", [True, False])
def test_component_edit_keeps_existing_objects_on_their_layers(kind, early):
    with session(kind) as (doc, command):
        scene = doc.scene
        original = labels(scene)
        before = layers.layer_state(scene)
        if not early:
            draw(command)
        command("layer_active", layer="East")
        if early:
            draw(command)
        command("leave_all_groups")
        after = layers.layer_state(scene)
        assert labels(scene) == original
        assert layers.active_layer(scene) == "East"
        assert len(doc.history.undo_stack) == 1
        for _ in range(2):
            command("undo")
            assert labels(scene) == original
            assert layers.layer_state(scene) == before
            command("redo")
            assert labels(scene) == original
            assert layers.layer_state(scene) == after
        draw(command)
        assert layers.layer_of(scene.mesh.faces[-1]) == "East"
        assert sum(layers.layer_of(e) == "East" for e in scene.mesh.edges) == 4
        command("undo")
        assert labels(scene) == original
        command("undo")
        draw(command)
        assert layers.layer_of(scene.mesh.faces[-1]) == layers.DEFAULT_LAYER
        assert all(layers.layer_of(e) != "East" for e in scene.mesh.edges)


@pytest.mark.parametrize("kind", ["plain", "parts"])
def test_coalesced_layer_changes_keep_the_first_and_last_state(kind):
    with session(kind) as (doc, command):
        scene = doc.scene
        original = labels(scene)
        before = layers.layer_state(scene)
        edit = wb.EditLayerCommand
        doc._execute(CompoundCommand([
            CompoundCommand([edit("layer_active", "West")]),
            edit("layer_active", "East"),
        ]))
        draw(command)
        command("leave_all_groups")
        command("undo")
        assert layers.layer_state(scene) == before
        command("redo")
        assert labels(scene) == original
        assert layers.active_layer(scene) == "East"
        assert scene.layer("East").visible and not scene.layer("East").locked


def test_layer_change_in_a_closed_group_replays_on_the_loose_mesh():
    from core.history import AddEdgeCommand

    doc = wb.Document()
    try:
        scene = doc.scene
        scene.layers.append(layers.Layer("East"))
        scene.mesh.add_face([V(), V(3, 0, 0), V(0, 3, 0)])
        group = Group(name="Single")
        group.mesh.add_edge(V(), V(5, 0, 0))
        scene.groups.append(group)
        old = labels(scene)

        doc.snapshot("s")
        doc.command(dict(op="enter_group", id=group.uid))
        doc._execute(CompoundCommand([
            wb.EditLayerCommand("layer_active", "East"),
            AddEdgeCommand(V(), V(3, 1, 0)),
        ]))
        doc.command(dict(op="leave_all_groups"))
        assert labels(scene) == old
        doc.command(dict(op="undo"))
        assert labels(scene) == old
        doc.command(dict(op="redo"))
        assert len(group.mesh.edges) == 2
        assert layers.active_layer(scene) == "East"
        assert labels(scene) == old
    finally:
        doc.close()
