# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Locking a group protects edits without removing its inference points (#1210)."""
from __future__ import annotations

import pytest
from PySide6.QtCore import Qt
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core.group import Group
from core.history import History, LockCommand
from core.mesh import Mesh
from tools.line import LineTool
from views.viewport import Viewport


@pytest.fixture(params=["group", "component", "nested", "lazy", "native_lazy"])
def box(request):
    vp = Viewport(None)
    vp.flash_status = lambda *args, **kwargs: None
    vp.resize(900, 600)
    vp.camera.set_aspect(900, 600)
    vp.camera.target = V(0.5, 0.5, 0.5)
    vp.camera.distance = 5.0
    vp.active_tool = LineTool()
    mesh = Mesh()
    p = [V(0, 0, 0), V(1, 0, 0), V(1, 1, 0), V(0, 1, 0),
         V(0, 0, 1), V(1, 0, 1), V(1, 1, 1), V(0, 1, 1)]
    for ids in ((0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4),
                (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)):
        mesh.add_face([p[i] for i in ids])
    group = Group(mesh, "box")
    if request.param != "group":
        group.xform = QMatrix4x4()
        group.xform.translate(2, 3, 1)
        group.xform.rotate(25, 0, 0, 1)
    transform = QMatrix4x4(group.xform) if group.xform is not None else QMatrix4x4()
    if request.param == "nested":
        parent = Group(Mesh(), "parent")
        parent.xform = QMatrix4x4()
        parent.xform.translate(-1, 2, 0)
        parent.children = [group]
        transform = parent.xform * transform
        group = parent
    if request.param == "native_lazy":
        from core._native import native
        if native is None or not hasattr(native, "InstanceSet"):
            vp.close()
            pytest.skip("native module not built")
    vp._PICK_LAZY_MIN_FACES = 1 if "lazy" in request.param else 10 ** 9
    vp.camera.target = transform.map(V(0.5, 0.5, 0.5))
    vp.scene.groups.append(group)
    vp.scene.version += 1
    yield vp, group, transform
    vp.close()


@pytest.mark.parametrize("point, kind", [
    ((1, 0, 1), "endpoint"),
    ((0.5, 0, 1), "midpoint"),
    ((0.25, 0, 1), "on_edge"),
])
def test_lock_keeps_the_same_snap_and_undo_redo_keeps_it(box, point, kind):
    vp, group, transform = box
    target = transform.map(V(*point))
    px = vp._world_to_pixel(target)
    history = History(vp.scene)

    def check():
        snap = vp._snap_at(*px, Qt.NoModifier)
        assert snap.kind == kind
        assert (snap.point - target).length() < 1e-5

    check()  # Build the caches before the lock changes.
    history.execute(LockCommand([group], True))
    check()
    assert vp.pick_group(*px) is None
    assert not vp.scene.entity_selectable(group)
    vp.begin_group_edit(group)
    assert vp.scene.edit_group is None
    history.undo()
    check()
    history.redo()
    check()


def test_hidden_locked_group_does_not_offer_edges(box):
    vp, group, transform = box
    group.locked = True
    vp.scene.version += 1
    px = vp._world_to_pixel(transform.map(V(1, 0, 1)))
    assert vp._nearby_group_edges(*px)
    group.hidden = True
    vp.scene.version += 1
    assert vp._nearby_group_edges(*px) == []


def test_locked_layer_offers_snap_edges(box):
    """A locked layer protects from editing, not from snapping (#1510):
    the #1210-era policy kept locked layers out of the snap entirely."""
    from core.layers import Layer
    vp, group, transform = box
    vp.scene.layers.append(Layer("reference", locked=True))
    group.layer = "reference"
    group.locked = True
    vp.scene.version += 1
    px = vp._world_to_pixel(transform.map(V(1, 0, 1)))
    assert vp._nearby_group_edges(*px)
    assert vp.pick_group(*px) is None
    assert not vp.scene.entity_selectable(group)


def test_native_candidates_keep_locked_references_out_of_editable_picks(monkeypatch):
    """Exercise the native masks even on CI without the compiled engine."""
    from types import SimpleNamespace
    from core.layers import Layer
    from core.scene import Scene
    from views.viewport import picking

    scene = Scene()
    groups = [Group(Mesh(), name) for name in
              ("editable", "locked", "hidden", "locked layer", "outside context")]
    groups[1].locked = True
    groups[2].hidden = True
    groups[3].layer = "reference"
    scene.layers.append(Layer("reference", locked=True))
    table = (groups,)
    iset = SimpleNamespace(corners_near=lambda: None)
    key = (1, id(scene.edit_group), False, id(table))
    candidates = (key, {id(g) for g in groups[:4]}, [],
                  {id(g): (i, g) for i, g in enumerate(groups)})
    stub = SimpleNamespace(
        scene=scene, _pick_lazy_table=lambda: table,
        _pick_instance_set=lambda _: iset, _placements_epoch=lambda: 1,
        _pick_cands_memo=candidates,
    )
    monkeypatch.setattr(picking, "_LAZY_NATIVE", True)
    native = Viewport._lazy_native(stub)
    # Snap set: editable, object-locked, locked-layer and outside-context
    # groups are all references (#1510: a locked layer no longer keeps
    # its group out of the snap); hidden stays out.
    assert native[1].tolist() == [0, 1, 3, 4]
    assert native[2].tolist() == [0, 1, 3, 4]
    assert Viewport._lazy_sel_rows(stub, native).tolist() == [0]

    scene.show_hidden_objects = True
    stub._pick_cands_memo = (key, candidates[1], [],
                             {id(groups[3]): (8, groups[3]),
                              id(groups[2]): (1, groups[2])})
    native = Viewport._lazy_native(stub)
    assert native[1].tolist() == [2, 3]  # positions, not dictionary order
    assert native[2].tolist() == [3]     # the ghost snaps but does not occlude
    assert Viewport._lazy_sel_rows(stub, native).tolist() == [2]

    monkeypatch.setattr(scene, "group_snappable", lambda g: g is groups[2])
    stub._lazy_native_memo = None
    native = Viewport._lazy_native(stub)
    assert native[1].tolist() == [2] and native[2].tolist() == [3]


def test_native_masks_reuse_only_current_draw_visibility(monkeypatch):
    from types import SimpleNamespace
    from core.scene import Scene
    from views.viewport import picking

    scene = Scene()
    groups = [Group(Mesh()) for _ in range(4)]
    for g in groups:
        g.xform = QMatrix4x4()
    groups[1].locked = True
    table = (groups,)
    ids = {id(g): (i, g) for i, g in enumerate(groups)}
    key = (1, id(scene.edit_group), False, id(table))
    iset = SimpleNamespace(corners_near=lambda: None)
    stub = SimpleNamespace(
        scene=scene, _pick_lazy_table=lambda: table,
        _pick_instance_set=lambda _: iset, _placements_epoch=lambda: 1,
        _pick_cands_memo=(key, set(ids), [], ids),
        _pick_lazy_memo=(1, table, None),
        _inst_pool=((1, id(scene.mesh)), groups),
    )
    asked = []
    layer_state = scene._layer_state
    monkeypatch.setattr(scene, "_layer_state",
                        lambda g: asked.append(id(g)) or layer_state(g))
    monkeypatch.setattr(picking, "_LAZY_NATIVE", True)

    _, snap, vis = Viewport._lazy_native(stub)
    assert snap.tolist() == vis.tolist() == [0, 1, 2, 3]
    assert not asked

    groups[0].material = {"opacity": 0.6}
    groups[2].hidden = scene.show_hidden_objects = True
    stub._inst_pool = ((1, id(scene.mesh)), [groups[1], groups[3]])
    stub._lazy_native_memo = None
    _, snap, vis = Viewport._lazy_native(stub)
    assert snap.tolist() == [0, 1, 2, 3]
    assert vis.tolist() == [0, 1, 3]
    assert asked == [id(groups[0]), id(groups[2])]

    asked.clear()
    stub._inst_pool = ((0, id(scene.mesh)), groups)
    stub._lazy_native_memo = None
    _, snap, vis = Viewport._lazy_native(stub)
    assert snap.tolist() == [0, 1, 2, 3] and vis.tolist() == [0, 1, 3]
    assert asked == list(ids)


@pytest.fixture
def flat_native_mask_scene(monkeypatch):
    from types import SimpleNamespace
    from core.layers import Layer
    from views.viewport import picking

    vp = Viewport(None)
    mesh = Mesh()
    mesh.add_face([V(0, 0, 0), V(1, 0, 0), V(0, 1, 0)])
    groups = [Group(mesh) for _ in range(6)]
    for group in groups:
        group.xform = QMatrix4x4()
    groups[1].locked = True
    groups[2].hidden = groups[3].hidden = groups[3].locked = True
    groups[4].layer, groups[5].layer = "locked", "invisible"
    vp.scene.layers.extend([Layer("locked", locked=True),
                            Layer("invisible", visible=False)])
    vp.scene.groups.extend(groups)
    vp.scene.show_hidden_objects = True
    vp.scene.version += 1
    vp._PICK_LAZY_MIN_FACES = 1

    # Exercise the real placement and candidate caches even without Rust.
    constructed = []

    def instance_set(table):
        if not constructed or constructed[-1][0] is not table:
            constructed.append((table, SimpleNamespace(corners_near=lambda: None)))
        return constructed[-1][1]

    monkeypatch.setattr(vp, "_pick_instance_set", instance_set)
    monkeypatch.setattr(picking, "_LAZY_NATIVE", True)
    try:
        yield vp, groups
    finally:
        vp.close()


def test_native_masks_survive_a_flat_matrix_move_and_undo(flat_native_mask_scene):
    from core.history import MoveGroupCommand

    vp, groups = flat_native_mask_scene
    initial = vp._lazy_native()
    positions = vp._pick_cands_memo[3]
    assert initial[1].tolist() == [0, 1, 2, 4]
    assert initial[2].tolist() == [0, 1, 4]

    assert vp.history.execute(MoveGroupCommand(groups[0], V(2, 0, 0)))
    moved = vp._lazy_native()
    assert vp.history.undo()
    undone = vp._lazy_native()
    assert moved[0] is not initial[0] and undone[0] is not moved[0]
    assert vp._pick_cands_memo[3] is positions
    assert moved[1] is undone[1] is initial[1]
    assert moved[2] is undone[2] is initial[2]

    vp.scene.show_hidden_objects = False
    vp.scene.bump_view()
    changed = vp._lazy_native()
    assert changed[1].tolist() == changed[2].tolist() == [0, 1, 4]


@pytest.mark.parametrize("override", ["instance", "class"])
def test_matrix_move_rechecks_custom_layer_policy(
        flat_native_mask_scene, monkeypatch, override):
    from core.history import MoveGroupCommand

    vp, groups = flat_native_mask_scene
    initial = vp._lazy_native()
    positions = vp._pick_cands_memo[3]
    scene, mover = vp.scene, groups[0]
    layer_state = scene._layer_state

    def layer_for(group):
        if group is mover and group.xform.column(3).x() > 1.0:
            return False, False
        return layer_state(group)

    if override == "class":
        monkeypatch.setattr(type(scene), "_layer_state", lambda _, g: layer_for(g))
    else:
        monkeypatch.setattr(scene, "_layer_state", layer_for)

    assert vp.history.execute(MoveGroupCommand(mover, V(2, 0, 0)))
    moved = vp._lazy_native()
    assert vp._pick_cands_memo[3] is positions
    assert moved[1].tolist() == [1, 2, 4] and moved[2].tolist() == [1, 4]
    assert vp.history.undo()
    restored = vp._lazy_native()
    assert restored[1].tolist() == initial[1].tolist()
    assert restored[2].tolist() == initial[2].tolist()


def test_locked_billboard_keeps_its_feet_reference():
    from views.main_window import MainWindow
    win = MainWindow()
    vp = win.viewport
    try:
        figure = next(g for g in vp.scene.groups if g.billboard)
        before = vp._billboard_snap_edges()
        assert len(before) == 1
        figure.locked = True
        vp.scene.version += 1
        after = vp._billboard_snap_edges()
        assert len(after) == 1
        assert after[0].a == before[0].a
        figure.hidden = True
        vp.scene.version += 1
        assert vp._billboard_snap_edges() == []
    finally:
        win._saved_version = vp.scene.version
        win.close()


def test_native_selection_checks_crossed_rows_before_gathering_triangles():
    from types import SimpleNamespace
    import numpy as np
    from core.scene import Scene

    scene = Scene()
    groups = [Group(Mesh()) for _ in range(8)]
    groups[0].locked = True
    touched = {id(g) for i, g in enumerate(groups) if i != 1}
    rows = np.arange(len(groups), dtype=np.int64)

    class Rays:
        crossed = rows[:3]
        queries = 0

        def ray_places(self, *_args):
            self.queries += 1
            return self.crossed

        def ray_cands(self, selected, *_args):
            return (selected,)

    engine = Rays()
    stub = SimpleNamespace(scene=scene, _pick_lazy_table=lambda: (groups,),
                           _pick_cands_memo=(None, touched))
    nat = (engine, rows, rows)
    o, d = np.array([0., 0., 1.]), np.array([0., 0., -1.])

    def selected():
        return Viewport._lazy_ray_cands(stub, nat, o, d, float("inf"), "sel")[0]

    assert selected().tolist() == [2]
    assert getattr(stub, "_lazy_sel_memo", None) is None
    engine.crossed = rows
    assert selected().tolist() == [2, 3, 4, 5, 6, 7]
    assert stub._lazy_sel_memo[0] is nat
    assert selected().tolist() == [2, 3, 4, 5, 6, 7] and engine.queries == 2
