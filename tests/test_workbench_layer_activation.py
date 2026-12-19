# SPDX-License-Identifier: GPL-3.0-or-later
"""Activating a drawing layer never reassigns existing objects."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import layers
from core.group import Group
from core.mesh import Mesh
from core.scene import Scene
from formats import igz
from scripts import formo_workbench as wb


def document():
    doc = wb.Document()
    scene = doc.scene
    scene.layers.extend([layers.Layer("East"), layers.Layer("West")])
    scene.mesh.add_face([V(), V(3, 0, 0), V(3, 4, 0)])
    scene.mesh.add_edge(V(0, 7, 0), V(5, 7, 0))
    scene.mesh.edges[-1].layer = "West"
    part = Mesh()
    part.add_edge(V(), V(0, 0, 3))
    scene.groups.append(Group(part, name="Existing"))
    return doc


def labels(scene):
    return tuple(layers.layer_of(e) for collection in
                 (scene.mesh.faces, scene.mesh.edges, scene.groups) for e in collection)


@pytest.mark.parametrize("visible,locked", [(True, False), (False, False), (True, True)])
def test_activate_only_changes_the_layer_controls(visible, locked):
    doc = document()
    try:
        scene = doc.scene
        target = scene.layer("East")
        target.visible, target.locked = visible, locked
        before = labels(scene)
        entities = scene.mesh.faces + scene.mesh.edges + scene.groups
        state = doc.history.state
        doc.command({"op": "layer_active", "layer": "East"})
        assert layers.active_layer(scene) == "East" and target.visible and not target.locked
        assert labels(scene) == before
        for _ in range(3):
            doc.command({"op": "undo"})
            assert doc.history.state == state and layers.active_layer(scene) == layers.DEFAULT_LAYER
            assert (target.visible, target.locked) == (visible, locked)
            assert labels(scene) == before
            doc.command({"op": "redo"})
            assert labels(scene) == before and layers.active_layer(scene) == "East"
            assert scene.mesh.faces + scene.mesh.edges + scene.groups == entities
        doc.command({"op": "layer_active", "layer": "West"})
        assert labels(scene) == before and layers.active_layer(scene) == "West"
        doc.command({"op": "layer_active", "layer": layers.DEFAULT_LAYER})
        assert labels(scene) == before and layers.active_layer(scene) == layers.DEFAULT_LAYER
    finally:
        doc.close()


def test_only_geometry_drawn_after_activation_inherits_it(tmp_path):
    doc = document()
    try:
        scene = doc.scene
        before = labels(scene)
        doc.command({"op": "layer_active", "layer": "East"})
        doc.command({"op": "rectangle", "start": [10, 10, 0], "end": [13, 12, 0]})
        assert sorted(layers.layer_of(f) for f in scene.mesh.faces) == ["East", layers.DEFAULT_LAYER]
        assert sum(layers.layer_of(e) == "East" for e in scene.mesh.edges) == 4
        assert layers.layer_of(scene.groups[0]) == layers.DEFAULT_LAYER
        created = labels(scene)
        doc.command({"op": "undo"})
        assert labels(scene) == before
        doc.command({"op": "undo"})
        assert labels(scene) == before and layers.active_layer(scene) == layers.DEFAULT_LAYER
        doc.command({"op": "redo"})
        assert labels(scene) == before
        doc.command({"op": "redo"})
        assert labels(scene) == created
        path = tmp_path / "layers.igz"
        igz.save_scene(scene, path)
        restored = Scene()
        igz.load_into(restored, path)
        assert layers.active_layer(restored) == "East"
        for old, new in ((scene.mesh.faces, restored.mesh.faces),
                         (scene.mesh.edges, restored.mesh.edges), (scene.groups, restored.groups)):
            assert sorted(map(layers.layer_of, old)) == sorted(map(layers.layer_of, new))
    finally:
        doc.close()


def test_showing_a_stale_active_layer_does_not_reassign_geometry():
    doc = document()
    try:
        scene = doc.scene
        scene.active_layer = "East"
        scene.layer("East").visible = False
        assert layers.active_layer(scene) == layers.DEFAULT_LAYER
        before = labels(scene)
        doc.command({"op": "layer_visible", "layer": "East", "visible": True})
        assert labels(scene) == before
    finally:
        doc.close()


def test_layer_command_subclasses_that_draw_still_get_layer_assignment():
    class Draw(wb.EditLayerCommand):
        def do(self, scene):
            super().do(scene)
            self.new_edge = scene.mesh.add_edge(V(7, 0, 0), V(7, 5, 0))

    doc = document()
    try:
        layers.set_active(doc.scene, "East")
        old = doc.scene.mesh.edges[0]
        cmd = Draw("layer_add", "South")
        doc._execute(cmd)
        assert layers.layer_of(old) == layers.DEFAULT_LAYER
        assert layers.layer_of(cmd.new_edge) == "East"
    finally:
        doc.close()


@pytest.mark.parametrize("nested", [False, True])
def test_a_script_drawing_across_layer_changes_obeys_each_boundary(nested):
    from core.history import AddEdgeCommand, CompoundCommand

    doc = document()
    try:
        scene = doc.scene
        before = labels(scene)
        edges = [AddEdgeCommand(V(x, 0, 0), V(x, 2, 0)) for x in range(11, 15)]
        mid = [edges[1], wb.EditLayerCommand("layer_active", "West"), edges[2]]
        cmd = CompoundCommand([
            edges[0], wb.EditLayerCommand("layer_active", "East"),
            *([CompoundCommand(mid)] if nested else mid),
            wb.EditLayerCommand("layer_active", layers.DEFAULT_LAYER), edges[3],
        ])
        doc._execute(cmd)
        after = labels(scene)
        for _ in range(3):
            assert [layers.layer_of(e.edge) for e in edges] == [
                layers.DEFAULT_LAYER, "East", "West", layers.DEFAULT_LAYER]
            assert labels(scene) == after
            doc.command({"op": "undo"})
            assert labels(scene) == before
            assert layers.active_layer(scene) == layers.DEFAULT_LAYER
            doc.command({"op": "redo"})
    finally:
        doc.close()


def test_script_can_activate_and_draw_in_one_step():
    from core.history import AddEdgeCommand

    class ActivateAndDraw(wb.EditLayerCommand):
        def do(self, scene):
            super().do(scene)
            self.segment = AddEdgeCommand(V(12, 0, 0), V(12, 5, 0))
            self.segment.do(scene)

        def undo(self, scene):
            self.segment.undo(scene)
            super().undo(scene)

    doc = document()
    try:
        scene = doc.scene
        before = labels(scene)
        cmd = ActivateAndDraw("layer_active", "East")
        doc._execute(cmd)
        for _ in range(2):
            assert layers.layer_of(cmd.segment.edge) == "East"
            assert layers.layer_of(scene.groups[0]) == layers.DEFAULT_LAYER
            assert layers.layer_of(scene.mesh.faces[0]) == layers.DEFAULT_LAYER
            doc.command({"op": "undo"})
            assert labels(scene) == before
            doc.command({"op": "redo"})
    finally:
        doc.close()


def test_showing_an_inactive_hidden_layer_mid_command():
    from core.history import AddEdgeCommand, CompoundCommand, SetLayersVisibleCommand

    doc = document()
    try:
        scene = doc.scene
        scene.active_layer = "East"
        scene.layer("East").visible = False
        before = labels(scene)
        edge = AddEdgeCommand(V(7, 3, 0), V(7, 4, 0))
        doc._execute(CompoundCommand([SetLayersVisibleCommand(["East"], True), edge]))
        assert layers.layer_of(edge.edge) == "East"
        doc.command({"op": "undo"})
        assert labels(scene) == before
    finally:
        doc.close()


def test_failed_layer_batch_does_not_capture_following_drawing():
    from core.history import AddEdgeCommand, Command, CommandRejected, CompoundCommand

    class Reject(Command):
        def do(self, scene):
            raise CommandRejected("Rejected after layer switch")

        def undo(self, scene):
            raise AssertionError("a rejected step has no undo")

    doc = document()
    try:
        scene = doc.scene
        before = labels(scene)
        cmd = CompoundCommand([
            wb.EditLayerCommand("layer_active", "East"),
            AddEdgeCommand(V(7, 3, 0), V(7, 4, 0)),
            wb.EditLayerCommand("layer_active", "West"), Reject(),
        ])
        assert not doc.history.execute(cmd)
        assert labels(scene) == before
        assert layers.active_layer(scene) == layers.DEFAULT_LAYER
        layers.set_active(scene, "East")
        fresh = AddEdgeCommand(V(17, 3, 0), V(17, 4, 0))
        doc._execute(fresh)
        assert layers.layer_of(fresh.edge) == "East"
        doc.command({"op": "undo"})
        assert labels(scene) == before
    finally:
        doc.close()
