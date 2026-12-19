# SPDX-License-Identifier: GPL-3.0-or-later
"""A guide edit and its automatic layer are one operation without mesh changes."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import layers
from core.guide import Guide, GuideCircle
from core.history import AddGuideCommand, CommandRejected, History
from core.scene import Scene


def fail(*args, **kwargs):
    pytest.fail("guide operation touched unrelated geometry")


@pytest.mark.parametrize("active", (True, False))
@pytest.mark.parametrize("circle", (True, False))
def test_guide_only_does_not_capture_edit_mesh(monkeypatch, active, circle):
    scene = Scene()
    history = History(scene)
    scene.mesh.add_face([V(), V(1, 0, 0), V(0, 1, 0)])
    if active:
        scene.layers.append(layers.Layer("Test"))
        layers.set_active(scene, "Test")
    guide = GuideCircle(V(), V(0, 0, 1), 3.0) if circle else Guide(V(2, 3, 4))
    monkeypatch.setattr(scene.mesh, "capture_state", fail)
    monkeypatch.setattr(layers, "object_ids", fail)
    monkeypatch.setattr(layers, "auto_ids", fail)
    monkeypatch.setattr(layers, "_tag_loose", fail)
    monkeypatch.setattr("core.history._dirty_group_chunks", fail)
    assert history.execute(AddGuideCommand(guide))
    assert scene.guides[-1] is guide
    name = guide.layer
    assert name and (not active or name == "Test")
    assert history.undo() and not scene.guides
    assert history.redo() and scene.guides[-1] is guide and guide.layer == name


@pytest.mark.parametrize("error", (CommandRejected, RuntimeError))
def test_failed_layer_tag_undoes_both_appends(monkeypatch, error):
    scene = Scene()
    history = History(scene)
    old = Guide(V(1, 2, 3))
    scene.guides.append(old)
    new = Guide(V(2, 1, 3))
    previous = list(scene.layers)
    assign = layers.assign_layer

    def broken(obj, name):
        assign(obj, name)
        assert obj is new and new.layer
        raise error("layer assignment interrupted")

    monkeypatch.setattr(layers, "assign_layer", broken)
    monkeypatch.setattr(history, "_log_failure", lambda *args: None)
    assert not history.execute(AddGuideCommand(new))
    assert "interrupted" in (history.last_rejected or history.last_error)
    assert scene.guides == [old] and new.layer is None
    assert scene.layers == previous
    assert not history.undo_stack and not history.redo_stack


def test_mutating_guide_subclass_still_rolls_back_geometry():
    class Mixed(AddGuideCommand):
        def do(self, scene):
            scene.mesh.add_edge(V(), V(1, 0, 0))
            raise CommandRejected("mixed")

    scene = Scene()
    history = History(scene)
    before = scene.mesh.capture_state()
    assert not history.execute(Mixed(Guide(V())))
    assert scene.mesh.capture_state() == before
