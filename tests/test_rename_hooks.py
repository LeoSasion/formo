# SPDX-License-Identifier: GPL-3.0-or-later
"""Large batches cannot treat Python descriptors as plain layer or group fields."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import layers
from core.group import Group
from core.history import RenameGroupCommand
from scripts.formo_workbench import Document


@pytest.fixture
def doc():
    d = Document()
    s = d.scene
    s.groups = [Group(name=str(i)) for i in range(64)]
    s.mesh.add_face([V(), V(0, 2, 0), V(2, 0, 0)])
    s.layers.extend(layers.Layer(str(i)) for i in range(16))
    s.active_layer = "7"
    try:
        yield d
    finally:
        d.close()


@pytest.mark.parametrize("variant", ["name", "setattr"])
def test_failing_group_write_keeps_the_history_guard(doc, monkeypatch, variant):
    s = doc.scene
    original = Group.name
    before = s.mesh.capture_state()
    a = s.groups[0]

    def fail():
        s.mesh.add_edge(V(1, 2, 3), V(4, 5, 6))
        raise RuntimeError("write failure")

    def put(obj, name, value):
        if obj is a and name == "name" and value == "NEW":
            fail()
        object.__setattr__(obj, name, value)

    if variant == "name":
        monkeypatch.setattr(Group, "name", property(
            lambda g: original.__get__(g, Group), lambda g, value: fail()))
    else:
        monkeypatch.setattr(Group, "__setattr__", put)
    assert not doc.history.execute(RenameGroupCommand(a, "NEW"))
    assert doc.history.last_error == "RenameGroupCommand: write failure"
    assert s.mesh.capture_state() == before
    assert not doc.history.undo_stack


@pytest.mark.parametrize("hook", ["locked", "lookup", "attrs", "blocked-first"])
def test_batch_queries_live_permissions_in_request_order(doc, monkeypatch, hook):
    scene = doc.scene
    a, b = scene.groups[:2]
    names = {g.uid: "new" for g in scene.groups}
    if hook in ("locked", "blocked-first"):
        slot = Group.locked
        if hook == "blocked-first":
            a.locked = True

        def locked(g):
            if hook == "blocked-first" and g is b:
                raise RuntimeError("read too far")
            if hook == "locked" and g is b:
                return True
            return slot.__get__(g, Group)

        monkeypatch.setattr(Group, "locked", property(locked))
        if hook == "locked":
            names[a.uid] = "  "
    elif hook == "lookup":
        original = layers.layer_of
        scene.layer("4").locked = True
        monkeypatch.setattr(layers, "layer_of", lambda g: "4" if g is b else original(g))
    else:
        scene.layer("5").locked = True
        monkeypatch.setattr(Group, "attrs", property(lambda g: {"layer": "5"} if g is b else {}), raising=False)
    with pytest.raises(ValueError) as info:
        doc.command(dict(op="object_batch_rename", names=names))
    if hook == "locked":
        assert "name" in str(info.value).lower()
    else:
        assert str(info.value) == "Choose groups in the current edit context."
    assert a.name == "0" and b.name == "1" and not doc.history.undo_stack
