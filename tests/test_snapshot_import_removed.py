# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""SnapshotImport undoes what the mutation removed, not only what it added.

An extension that replaces its own container group (remove the old one,
append the new one) lost the old group on undo: undo took the new one away
and never put the old one back. A console line that only deleted a group
was worse: the run looked unchanged, so it left no undo step at all."""
from __future__ import annotations

from core.group import Group
from core.history import History, SnapshotImport
from core.layers import Layer
from core.mesh import Mesh
from core.scene import Scene


def _names(items):
    return [x.name for x in items]


def _scene_with_groups(*names):
    scene = Scene()
    for name in names:
        scene.groups.append(Group(Mesh(), name=name))
    return scene


def test_replacing_a_group_undoes_and_redoes():
    scene = _scene_with_groups("old")
    old = scene.groups[0]
    history = History(scene)

    def replace(s):
        s.groups.remove(old)
        s.groups.append(Group(Mesh(), name="new"))

    history.execute(SnapshotImport(replace))
    assert _names(scene.groups) == ["new"]
    history.undo()
    assert _names(scene.groups) == ["old"]
    assert scene.groups[0] is old                   # the same object back
    history.redo()
    assert _names(scene.groups) == ["new"]
    history.undo()
    assert _names(scene.groups) == ["old"]


def test_a_removed_group_goes_back_to_its_place():
    scene = _scene_with_groups("a", "b", "c", "d")
    b, c = scene.groups[1], scene.groups[2]
    history = History(scene)

    def remove_two(s):
        s.groups.remove(b)
        s.groups.remove(c)

    history.execute(SnapshotImport(remove_two))
    assert _names(scene.groups) == ["a", "d"]
    history.undo()
    assert _names(scene.groups) == ["a", "b", "c", "d"]
    history.redo()
    assert _names(scene.groups) == ["a", "d"]


def test_redo_leaves_no_removed_group_selected():
    scene = _scene_with_groups("old")
    old = scene.groups[0]
    history = History(scene)
    history.execute(SnapshotImport(lambda s: s.groups.remove(old)))
    history.undo()
    scene.selection.add(old)
    history.redo()
    assert old not in scene.groups
    assert old not in scene.selection


def test_a_removed_layer_comes_back_on_undo():
    scene = Scene()
    walls = Layer("Walls")
    scene.layers.append(walls)
    before = list(scene.layers)
    history = History(scene)
    history.execute(SnapshotImport(lambda s: s.layers.remove(walls)))
    assert walls not in scene.layers
    history.undo()
    assert scene.layers == before


def test_a_run_that_only_removes_counts_as_a_change():
    scene = _scene_with_groups("old")
    old = scene.groups[0]
    cmd = SnapshotImport(lambda s: s.groups.remove(old))
    History(scene).execute(cmd)
    assert cmd.changed
    assert cmd.removed_groups == [(0, old)]


def test_a_run_that_touches_nothing_is_unchanged():
    scene = _scene_with_groups("a")
    cmd = SnapshotImport(lambda s: None)
    History(scene).execute(cmd)
    assert not cmd.changed


def test_a_failed_run_still_restores_everything():
    scene = _scene_with_groups("a", "b")
    groups = list(scene.groups)
    history = History(scene)

    def boom(s):
        s.groups.remove(groups[0])
        s.groups.append(Group(Mesh(), name="half"))
        raise ValueError("halfway")

    history.execute(SnapshotImport(boom))
    assert scene.groups == groups
    assert history.undo_stack == []

def test_import_tracks_absent_identities_in_order_across_equal_names():
    from core._native import require

    a, b, c, d = [Group(Mesh(), name="same") for _ in range(4)]
    before = [a, a, b, c]
    now = [c, d, c, d]
    fresh, gone = require().import_changes(before, now)
    assert fresh == [d, d] and gone == [(0, a), (1, a), (2, b)]
    assert before == [a, a, b, c] and now == [c, d, c, d]

    class Equal:
        def __eq__(self, other):
            return isinstance(other, Equal)

    assert require().import_changes([Equal()], [Equal()]) == ([], [])


def test_import_first_append_is_detached_and_retained_item_uses_identity():
    from core._native import require

    class IdentityOnly:
        def __eq__(self, other):
            raise AssertionError("Identity membership should never call equality")

    a, b = IdentityOnly(), IdentityOnly()
    now = [a, b, a]
    added, removed = require().import_changes([], now)
    assert added is not now and not removed
    now.clear()
    assert added == [a, b, a]
    assert require().import_changes([a], [a]) == ([], [])
    assert require().import_changes([], []) == ([], [])


def test_bulk_import_replay_preserves_order_and_removes_first_occurrences():
    from core._native import require

    a, b, c, d, e, f = [Group(Mesh(), name="same") for _ in range(6)]
    items = [a, b, a, c, d]
    selection = {a, b, e}
    require().revise_import(items, [a, a, a, e],
                            [(0, b), (1, a), (2, a), (3, f)], True, selection)
    assert items == [b, a, c, f, d]
    assert selection == {b}
    # Extensions may provide value objects or a list with custom hooks.
    called = []

    class Items(list):
        def remove(self, value):
            called.append(value)
            super().remove(value)

    values = Items([["one"], ["two"]])
    require().revise_import(values, [["two"], ["three"]], [(0, ["one"])], False, None)
    assert values == [["two"], ["three"]]
    assert called == [["one"]]

def test_consecutive_group_deletes_only_sweep_once_per_run(monkeypatch):
    from core.history import Command, CompoundCommand, DeleteGroupCommand
    from PySide6.QtGui import QVector3D

    sc = _scene_with_groups("A", "B", "C", "D")
    original = sc.groups.copy()
    m = sc.mesh
    calls = []
    purge = m.purge_debris

    def sweep():
        calls.append(len(m.vertices))
        return purge()

    class LeaveOrphan(Command):
        def do(self, scene):
            scene.mesh.vertex(QVector3D(4., 5., 6.))

        def undo(self, scene):
            pass

    monkeypatch.setattr(m, "purge_debris", sweep)
    m.vertex(QVector3D(1., 2., 3.))
    commands = [DeleteGroupCommand(g) for g in original]
    commands.insert(2, LeaveOrphan())
    cmd = CompoundCommand(commands)
    cmd.do(sc)
    assert calls == [1, 1] and not m.vertices and not sc.groups
    cmd.undo(sc)
    assert sc.groups == original
    cmd.do(sc)
    assert calls == [1, 1, 0, 1] and not m.vertices and not sc.groups

def test_group_delete_indices_match_sequential_deletion_and_replay():
    from core.history import CompoundCommand, DeleteGroupCommand
    from core._native import require

    sc = _scene_with_groups(*["copy"] * 100)
    original = sc.groups.copy()
    picked = original[1::3][::-1] + original[::3]
    commands = [DeleteGroupCommand(g) for g in picked]
    command = CompoundCommand(commands)
    expected = original.copy()
    slots = []
    for g in picked:
        slots.append(expected.index(g))
        expected.remove(g)
    sc.selection.update(picked)
    for _ in range(2):
        command.do(sc)
        assert sc.groups == expected and not sc.selection
        assert [c.index for c in commands] == slots
        assert all(c._owner is sc.groups for c in commands)
        command.undo(sc)
        assert sc.groups == original
    a, b, c = original[:3]
    assert require().removal_slots([a, b, a, c], [a, a, c]) == [0, 1, 1]
    assert require().removal_slots([b, a, b], [a, a]) == []
