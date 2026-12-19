# SPDX-License-Identifier: GPL-3.0-or-later
"""Order, layer visibility and explicit hiding in object_batch_rename."""
import itertools

import pytest

from core import _native, layers
from core.group import Group
from scripts.formo_workbench import Document


@pytest.fixture
def doc():
    result = Document()
    result.scene.groups = [Group(name="一"), Group(name="二"), Group(name="三")]
    try:
        yield result
    finally:
        result.close()


def test_native_first_match_including_lone_surrogates():
    flags = _native.require().rename_permissions
    names = [layers.DEFAULT_LAYER, "墙", layers.DEFAULT_LAYER]
    states = list(zip(names, [False, True, True], [False, True, True]))
    tags = [layers.DEFAULT_LAYER, "墙", layers.DEFAULT_LAYER, "未知"]
    rows = [(tag, False, False, hidden) for tag, hidden in zip(tags, [True, True, False, False])]
    assert flags(states, rows) == [True, False, False, True]
    x = "\ud800"
    assert flags([(x, True, True)], [(x, False, False, False)]) == [False]
    assert flags([], []) == []


@pytest.mark.parametrize("text", [layers.DEFAULT_LAYER, None, "", "墙\0体", "\ud800", "🪟", "å"])
def test_native_permissions_match_real_scene_predicates(doc, text):
    scene = doc.scene
    tag = text or layers.DEFAULT_LAYER
    scene.layers[:] = [layers.Layer(tag), layers.Layer(tag), layers.Layer("a\u030a")]
    names = {g.uid: "换" + g.uid for g in scene.groups}
    by_uid = {g.uid: g for g in scene.groups}
    a, b, c = scene.groups
    a.layer, b.layer, c.layer = text, "new tag", "a\u030a"
    a.owner = Group()
    for show, lock, locked, owner, hidden in itertools.product([False, True], repeat=5):
        scene.layers[0].visible, scene.layers[0].locked = show, lock
        scene.layers[1].visible, scene.layers[1].locked = not show, not lock
        a.locked, a.owner.locked, a.hidden = locked, owner, hidden
        flags = doc._rename_permissions(by_uid, names)
        assert flags == [not scene.entity_locked(g) and not scene._layer_state(g)[1]
                         and (scene.entity_visible(g) or scene.entity_hidden(g)) for g in scene.groups]


def test_name_error_at_earlier_ungrouped_row_precedes_permission_check(doc):
    a, b, c = doc.scene.groups
    c.locked = True
    before = doc.history.state
    for invalid in ("  ", "🌍" * 241, 2, None):
        for keys, message in [((a, b, c), "Enter a name"), ((a, c, b), "Choose groups")]:
            values = {a: "first row", b: invalid, c: "locked"}
            with pytest.raises(ValueError, match=message):
                doc.command(dict(op="object_batch_rename", names={g.uid: values[g] for g in keys}))
            assert before == doc.history.state
            assert (a.name, b.name, c.name) == ("一", "二", "三")


def test_last_duplicate_uid_wins_and_unchanged_name_is_not_normalized(doc):
    a, b, c = doc.scene.groups
    a.uid = c.uid
    a.locked = True
    b.name = "x" * 241
    target = "\ud800" + "🪟" * 239
    message = dict(op="object_batch_rename", names={b.uid: b.name, c.uid: "  " + target + "  "})
    doc.command(message)
    assert (a.name, b.name, c.name) == ("一", "x" * 241, target)
    state = doc.history.state
    doc.command(message)
    assert doc.history.state == state
    doc.command(dict(op="undo"))
    assert c.name == "三"
    doc.command(dict(op="redo"))
    assert c.name == target


def test_layer_invisible_can_rename_explicitly_hidden_group_but_not_locked_owner(doc):
    scene = doc.scene
    a, b, _ = scene.groups
    scene.layers.append(layers.Layer("Hidden", visible=False))
    a.layer = "Hidden"
    msg = dict(op="object_batch_rename", names={b.uid: "first", a.uid: "second"})
    with pytest.raises(ValueError, match="Choose groups"):
        doc.command(msg)
    a.hidden = True
    a.owner = Group()
    a.owner.locked = True
    with pytest.raises(ValueError, match="Choose groups"):
        doc.command(msg)
    assert not doc.history.undo_stack
    a.owner.locked = False
    doc.command(msg)
    assert a.hidden and a.name == "second"
    assert [part.group for part in doc.history.undo_stack[0].commands] == [b, a]


def test_lock_override_can_change_a_later_target(doc):
    scene = doc.scene
    a, b, _ = scene.groups
    seen = []

    def live(g):
        seen.append(g)
        if g is a:
            b.locked = True
        return g.locked

    scene.entity_locked = live
    with pytest.raises(ValueError, match="Choose groups"):
        doc.command(dict(op="object_batch_rename", names={a.uid: "X", b.uid: "Y"}))
    assert seen == [a, b] and (a.name, b.name) == ("一", "二")


def test_name_comparison_can_change_the_next_row(doc):
    a, b, _ = doc.scene.groups

    class PluginName(str):
        def __eq__(self, value):
            b.locked = True
            return super().__eq__(value)

    with pytest.raises(ValueError, match="Choose groups"):
        doc.command(dict(op="object_batch_rename", names={a.uid: PluginName("X"), b.uid: "Y"}))
    assert b.locked and a.name == "一" and not doc.history.undo_stack


def test_name_check_in_group_edit_never_selects_a_root_sibling(doc):
    scene = doc.scene
    a, b, _ = scene.groups
    a.children = [Group(name="inside-1"), Group(name="inside-2")]
    x, y = a.children
    doc.command(dict(op="enter_group", id=a.uid))
    with pytest.raises(ValueError, match="Choose groups"):
        doc.command(dict(op="object_batch_rename", names={x.uid: "X", b.uid: "Y"}))
    assert (x.name, b.name) == ("inside-1", "二")
    doc.command(dict(op="object_batch_rename", names={x.uid: "X", y.uid: "Y"}))
    assert (x.name, y.name) == ("X", "Y")


@pytest.mark.parametrize("hook", ["lock", "visibility", "lookup", "hidden"])
def test_group_override_on_scene_class_is_respected(doc, monkeypatch, hook):
    scene = doc.scene
    a, b, _ = scene.groups
    cls = type(scene)
    if hook == "lock":
        monkeypatch.setattr(cls, "entity_locked", staticmethod(lambda g: g is b))
    elif hook == "lookup":
        monkeypatch.setattr(cls, "_layer_state", lambda self, g: (True, g is b))
    elif hook == "visibility":
        monkeypatch.setattr(cls, "entity_visible", lambda self, g: g is not b)
    else:
        b.layer = "Off"
        scene.layers.append(layers.Layer("Off", visible=False))
        b.hidden = True
        monkeypatch.setattr(cls, "entity_hidden", lambda self, g: False)
    with pytest.raises(ValueError, match="Choose groups"):
        doc.command(dict(op="object_batch_rename", names={a.uid: "X", b.uid: "Y"}))
    assert a.name == "一" and b.name == "二" and not doc.history.undo_stack
