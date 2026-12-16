# SPDX-License-Identifier: GPL-3.0-or-later
"""Renaming groups must not change the drawing or bypass transaction checks."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import layers
from core.group import Group
from core.history import CompoundCommand, RenameGroupCommand
from core.mesh import Mesh
from scripts.formo_workbench import Document


@pytest.fixture
def doc():
    document = Document()
    scene = document.scene
    scene.groups = [Group(name="A"), Group(name="B"), Group(name="C")]
    scene.mesh.add_face([V(), V(3, 0, 0), V(0, 1, 0)])
    scene.layers.append(layers.Layer("Active"))
    scene.active_layer = "Active"
    try:
        yield document
    finally:
        document.close()


@pytest.mark.parametrize("batch", [True, False])
def test_ordinary_rename_does_not_rebuild_the_grid(doc, batch):
    scene = doc.scene
    before = scene.mesh.capture_state()
    a, b, c = scene.groups
    a.layer = "Active"
    args = (dict(op="object_batch_rename", names={b.uid: " 门 ", a.uid: "窗"})
            if batch else dict(op="object_rename", id=b.uid, name=" 门 "))
    state = doc.history.state
    expected = ["窗" if batch else "A", "门", "C"]
    calls = []
    import sys
    tracked = {Mesh._capture_state.__code__, layers.object_ids.__code__}

    def record(frame, event, arg):
        if event == "call" and frame.f_code in tracked:
            calls.append(frame.f_code.co_name)

    previous = sys.getprofile()
    try:
        sys.setprofile(record)
        doc.command(args)
        assert [g.name for g in scene.groups] == expected
        changed = doc.history.state
        assert changed != state
        doc.command(dict(op="undo"))
        assert doc.history.state == state
        assert [g.name for g in scene.groups] == ["A", "B", "C"]
        doc.command(dict(op="redo"))
        assert doc.history.state == changed
        assert [g.name for g in scene.groups] == expected
    finally:
        sys.setprofile(previous)
    assert not calls
    assert [a.layer, b.layer, c.layer] == ["Active", None, None]
    assert scene.mesh.capture_state() == before



@pytest.mark.parametrize("change", ["part", "compound", "follower", "replaced", "class"])
def test_legacy_compound_recheck_on_redo_tags_only_fresh_geometry(doc, monkeypatch, change):
    s = doc.scene
    a, b, _ = s.groups
    # These probes mutate Python command internals. Build that specific
    # command, independently of how the menu now dispatches ordinary names.
    doc._execute(CompoundCommand([RenameGroupCommand(a, "门"), RenameGroupCommand(b, "窗")]))
    cmd = doc.history.undo_stack[-1]
    doc.command(dict(op="undo"))
    drawn = []

    def draw(scene):
        drawn.append(scene.mesh.add_edge(V(0, 0, 5), V(1, 0, 5)))

    if change == "class":
        original = RenameGroupCommand.do

        def changed(self, scene):
            original(self, scene)
            if self.group is b:
                draw(scene)

        monkeypatch.setattr(RenameGroupCommand, "do", changed)
    elif change in ("follower", "replaced"):
        extra = RenameGroupCommand(b, "门")
        extra.do = draw
        if change == "follower":
            cmd._followers = [extra]
        else:
            cmd.commands[-1] = extra
    else:
        part = cmd if change == "compound" else cmd.commands[-1]
        call = part.do

        def update(scene):
            call(scene)
            draw(scene)

        part.do = update
    old = s.mesh.edges.copy()
    doc.command(dict(op="redo"))
    assert len(drawn) == 1 and drawn[0].layer == "Active"
    assert all(e.layer is None for e in old)
    assert all(g.layer is None for g in s.groups)


@pytest.mark.parametrize("mode", ["custom", "instance", "class", "compound"])
def test_override_gets_full_rollback(doc, monkeypatch, mode):
    s = doc.scene
    a, b, _ = s.groups

    def draw_then_fail(scene):
        scene.mesh.add_edge(V(0, 0, 5), V(1, 0, 5))
        raise ValueError("plugin")

    class Custom(RenameGroupCommand):
        def do(self, scene):
            draw_then_fail(scene)

    second = (Custom if mode == "custom" else RenameGroupCommand)(b, "Z")
    cmd = CompoundCommand([RenameGroupCommand(a, "X"), second])
    if mode == "instance":
        second.do = draw_then_fail
    elif mode == "class":
        monkeypatch.setattr(RenameGroupCommand, "do", lambda self, scene: draw_then_fail(scene))
    elif mode == "compound":
        cmd.do = draw_then_fail
    before = s.mesh.capture_state()
    monkeypatch.setattr(doc.history, "_log_failure", lambda *args: None)
    assert not doc.history.execute(cmd)
    assert doc.history.last_error == "CompoundCommand: plugin"
    assert not doc.history.undo_stack and not doc.history.redo_stack
    assert s.mesh.capture_state() == before
    assert a.name == "A" and b.name == "B"


def test_legacy_compound_geometry_reader_callbacks_use_the_normal_layer_check(doc):
    scene = doc.scene
    a, b, _ = scene.groups
    v = scene.mesh.vertices[0].position
    original = v.toTuple
    calls = []

    def read():
        calls.append(a.name)
        return original()

    v.toTuple = read
    try:
        doc._execute(CompoundCommand([RenameGroupCommand(a, "门"), RenameGroupCommand(b, "窗")]))
        assert "A" in calls
        calls.clear()
        doc.command(dict(op="undo"))
        doc.command(dict(op="redo"))
        assert "A" in calls
    finally:
        del v.toTuple
