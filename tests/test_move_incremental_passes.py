# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""A Move updates the placement passes row by row (#158, «sin lag»).

Picking an object up (the preview) and putting it down (one matrix) made
every per-placement pass start over: on the plant of #158 each was ~1 s.
The placements epoch now remembers what it was made of, so a pass can ask
whether only matrices moved since it was built — and then bring just those
rows up to date. Every answer here is compared with a pass made afresh."""
from __future__ import annotations

import math
import os

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

import numpy as np  # noqa: E402
from PySide6.QtGui import QMatrix4x4, QVector3D as V  # noqa: E402
from PySide6.QtWidgets import QApplication  # noqa: E402

_app = QApplication.instance() or QApplication([])


def _prisma(n=12, r=1.0, h=2.0):
    """A smooth n-sided prism: soft vertical edges, a curved side."""
    from core.mesh import Mesh
    m = Mesh()
    ring = [(r * math.cos(2 * math.pi * i / n), r * math.sin(2 * math.pi * i / n))
            for i in range(n)]
    for i in range(n):
        (x0, y0), (x1, y1) = ring[i], ring[(i + 1) % n]
        m.add_face([V(x0, y0, 0), V(x1, y1, 0), V(x1, y1, h), V(x0, y0, h)])
    for e in m.edges:
        if abs(e.a.z() - e.b.z()) > 1e-9:
            e.soft = True
    return m


def _scene():
    from core.group import Group
    from views.main_window import MainWindow
    win = MainWindow()
    vp = win.viewport
    protos = [_prisma(12), _prisma(7, r=0.5, h=3.0)]
    gs = []
    for k in range(10):
        m = QMatrix4x4()
        m.translate(2.5 * k, (k % 3) * 1.7, 0.2 * k)
        m.rotate(23.0 * k, 0.1 * (k % 2), 0.3, 1.0)
        g = Group(protos[k % 2], name=f"P{k}")
        g.xform = m
        vp.scene.groups.append(g)
        gs.append(g)
    vp.scene.version += 1
    return win, vp, gs


def _close(win):
    win._saved_version = win.viewport.scene.version
    win.close()


def _rows(raw):
    a = np.frombuffer(raw, np.float32).reshape(-1, 6)
    return sorted(map(tuple, np.round(a, 3)))


def _fresh(vp, gs, eye, skip=()):
    return b"".join(vp._instance_silhouette(g, eye, None) for g in gs
                    if id(g) not in skip)


def test_moving_one_placement_updates_its_rows_only():
    win, vp, gs = _scene()
    try:
        eye = V(20, -15, 8)
        vp._instanced_silhouettes(gs, eye, None)
        table = vp._sil_table[1]
        old = vp._placements_epoch()
        m = QMatrix4x4(gs[3].xform)
        m.translate(0.0, 4.0, 1.0)
        m.rotate(40.0, 0.0, 0.0, 1.0)
        gs[3].xform = m
        vp.scene.version += 1
        assert vp._placements_epoch() != old
        assert vp._epoch_only_matrices(old)
        got, rest = vp._instanced_silhouettes(gs, eye, None)
        assert vp._sil_table[1] is table                 # kept, rows moved
        assert rest == [] and _rows(got) == _rows(_fresh(vp, gs, eye))
    finally:
        _close(win)


def test_a_previewed_placement_is_left_out_without_a_new_table():
    win, vp, gs = _scene()
    try:
        eye = V(-6, 9, 3)
        vp._instanced_silhouettes(gs, eye, None)
        table = vp._sil_table[1]
        skip = {id(gs[2]), id(gs[5])}
        got, _ = vp._instanced_silhouettes(gs, eye, None, skip=skip)
        assert vp._sil_table[1] is table
        assert _rows(got) == _rows(_fresh(vp, gs, eye, skip))
    finally:
        _close(win)


def test_frozen_epoch_rehashes_only_when_a_placement_changes(monkeypatch):
    from PySide6.QtGui import QVector4D
    from views.viewport import instancing

    win, vp, groups = _scene()
    try:
        group = groups[0]
        vp.begin_groups_preview([group])
        vp._tick = getattr(vp, "_tick", 0) + 1
        epoch = vp._placements_epoch()
        head, initial, _tops, _ups = vp._epoch_hist[epoch]
        slot = next(i for i in range(head, len(initial)) if initial[i][0] == id(group))
        calls = []

        def counted(parts):
            calls.append(1)
            return hash(parts)

        monkeypatch.setattr(instancing, "hash", counted, raising=False)
        vp.set_groups_preview_offset(V(1.0, 0.0, 0.0))
        vp._tick += 1
        assert vp._placements_epoch() == epoch
        assert not calls

        # Equal numeric matrix tuples hash alike, but the record still
        # needs the latest bytes if only the sign of zero changed.
        m = QMatrix4x4(group.xform)
        m.setRow(0, QVector4D(1.0, -0.0, 0.0, 0.0))
        group.xform = m
        vp._tick += 1
        assert vp._placements_epoch() == epoch
        assert not calls
        parts = vp._epoch_hist[epoch][1]
        assert math.copysign(1.0, parts[slot][3][4]) == -1.0
        assert math.copysign(1.0, initial[slot][3][4]) == 1.0

        m.translate(3.0, 0.0, 0.0)
        vp._tick += 1
        moved_epoch = vp._placements_epoch()
        assert moved_epoch != epoch
        vp._tick += 1
        assert vp._placements_epoch() == moved_epoch
        assert len(calls) == 1
    finally:
        vp.end_groups_preview()
        _close(win)


def test_flat_epoch_ranges_follow_the_order_of_the_groups():
    win, vp, groups = _scene()
    try:
        epoch = vp._placements_epoch()
        initial = vp._epoch_hist[epoch]
        groups[0].xform.translate(3.0, 0.0, 0.0)
        vp.scene.version += 1
        updated = vp._epoch_hist[vp._placements_epoch()]
        assert updated[2] is initial[2] and updated[3] is initial[3]

        vp.scene.groups.reverse()
        vp.scene.version += 1
        head, parts, tops, ups = vp._epoch_hist[vp._placements_epoch()]
        assert tops == [(id(g), i, i + 1)
                        for i, g in enumerate(vp.scene.groups, head)]
        assert [entry[0] for entry in parts[head:]] == [t[0] for t in tops]
        assert ups == (-1,) * len(tops)
    finally:
        _close(win)


def test_flat_matrix_edit_keeps_billboard_membership_but_rechecks_visibility(monkeypatch):
    from core.history import MoveGroupCommand

    win, vp, groups = _scene()
    try:
        vp.scene.groups[:] = groups
        figure, other = groups[:2]
        figure.billboard = True
        vp.scene.version += 1
        membership = vp._faceme_figures(visible_only=False)
        assert membership == [figure]
        initial_x = figure.xform.column(3).x()
        visible = vp.scene.entity_visible
        monkeypatch.setattr(
            vp.scene, "entity_visible",
            lambda g: (g is not figure or g.xform.column(3).x() <= initial_x)
            and visible(g),
        )

        assert vp.history.execute(MoveGroupCommand(figure, V(2.0, 0.0, 0.0)))
        assert vp._faceme_figures(visible_only=False) is membership
        assert vp._faceme_figures() == []
        assert vp.history.undo()
        assert vp._faceme_figures() == [figure]

        other.billboard = True
        vp.scene.version += 1
        assert vp._faceme_figures(visible_only=False) == [figure, other]
    finally:
        _close(win)


def test_placements_rescan_a_replaced_group_list_after_an_epoch_cache_hit():
    from core.group import Group

    win, vp, groups = _scene()
    try:
        sc = vp.scene
        assert vp._placements() is sc.groups

        root = Group(name="Container")
        child = groups[0]
        root.children = [child]
        sc.groups = [root if g is child else g for g in sc.groups]
        vp._tick = getattr(vp, "_tick", 0) + 1

        placed = vp._placements()
        assert len(placed) == len(sc.groups) + 1
        proxy = vp._placement_proxies[id(child)]
        assert proxy in placed and proxy.owner is root
    finally:
        _close(win)


def test_an_edit_of_a_mesh_is_not_only_matrices():
    win, vp, gs = _scene()
    try:
        eye = V(4, 1, 30)
        vp._instanced_silhouettes(gs, eye, None)
        table = vp._sil_table[1]
        old = vp._placements_epoch()
        gs[0].mesh.add_face([V(0, 0, 5), V(1, 0, 5), V(1, 1, 5)])
        vp.scene.version += 1
        assert not vp._epoch_only_matrices(old)
        got, _ = vp._instanced_silhouettes(gs, eye, None)
        assert vp._sil_table[1] is not table             # made again
        assert _rows(got) == _rows(_fresh(vp, gs, eye))
    finally:
        _close(win)


def test_a_new_layer_state_is_not_only_matrices():
    win, vp, gs = _scene()
    try:
        old = vp._placements_epoch()
        gs[4].hidden = True
        vp.scene.version += 1
        assert not vp._epoch_only_matrices(old)
    finally:
        _close(win)


def test_matrix_change_checks_follow_the_current_epoch_records(monkeypatch):
    win, vp, groups = _scene()
    try:
        old = vp._placements_epoch()
        group = groups[0]
        group.xform.translate(2.0, 0.0, 0.0)
        vp.scene.version += 1
        new = vp._placements_epoch()
        checked = []
        compare = vp._compare_placement_matrices

        def count(a, b):
            checked.append(1)
            return compare(a, b)

        monkeypatch.setattr(vp, "_compare_placement_matrices", count)
        assert vp._epoch_only_matrices(old, new)
        assert vp._epoch_only_matrices(old, new)
        assert checked == [1]

        # A publication under an existing epoch must replace both the
        # original record and the result of comparing it.
        head, parts, tops, parents = vp._epoch_hist[new]
        slot = next(i for i in range(head, len(parts)) if parts[i][0] == id(group))
        entry = parts[slot]
        replacement = (*entry[:6], True, *entry[7:])
        vp._epoch_remember(new, head, parts[:slot] + (replacement,) + parts[slot + 1:],
                           tops, parents)
        assert not vp._epoch_only_matrices(old, new)
        assert not vp._epoch_only_matrices(old, new)
        assert checked == [1, 1]

        vp.reset_document_caches()
        assert vp._epoch_matrix_checks is None
        assert not vp._epoch_only_matrices(old, new)
    finally:
        _close(win)


def test_reparenting_in_the_same_order_refreshes_inherited_paint():
    from core.group import Group
    from core.history import ReparentGroupsCommand

    win, vp, groups = _scene()
    try:
        leaf = groups[0]
        target = Group(name="Target")
        target.xform = QMatrix4x4()
        target.material = {"color": [0.2, 0.4, 0.7]}
        root = Group(name="Root")
        root.xform = QMatrix4x4()
        root.material = {"color": [0.7, 0.3, 0.2]}
        root.children = [target, leaf]
        vp.scene.groups = [root]
        vp.scene.version += 1
        vp._gather_instanced()
        old = vp._placements_epoch()
        proxy = vp._placement_proxies[id(leaf)]
        assert proxy.material is root.material
        local = leaf.xform

        assert vp.history.execute(ReparentGroupsCommand([leaf], target))
        assert leaf.xform is local and target.children == [leaf]
        new = vp._placements_epoch()
        assert vp._epoch_hist[new][1] == vp._epoch_hist[old][1]
        assert new != old
        assert not vp._epoch_only_matrices(old, new)
        assert id(root) not in vp._epoch_kept_tops(old, new)
        batches = vp._gather_instanced()
        assert proxy.material is target.material
        assert any(paint == target.material and proxy in batch
                   for _mesh, paint, batch, _mirror in batches.values())

        assert vp.history.undo()
        assert vp._placements_epoch() == old
        vp._gather_instanced()
        assert proxy.material is root.material
    finally:
        _close(win)


def _look(vp):
    cam = vp.camera
    cam.perspective = True
    cam.target = V(12, 2, 1)
    cam.distance, cam.yaw, cam.pitch = 40.0, 0.3, 0.4
    vp._frame_planes = vp._frustum_planes(
        cam.projection_matrix() * cam.view_matrix())


def _batches(vp):
    """{id(placement): its matrix} of what the instanced pass draws."""
    out = {}
    for _m, _p, batch, _mir in vp._gather_instanced().values():
        for i, g in zip(batch.idx.tolist(), batch):
            out[id(g)] = tuple(np.round(batch.mats[i], 5))
    return out


def _fresh_batches(vp):
    keep = (vp._inst_pool, vp._inst_frame_memo)
    vp._inst_pool, vp._inst_frame_memo = None, {}
    try:
        return _batches(vp)
    finally:
        vp._inst_pool, vp._inst_frame_memo = keep


def test_the_instanced_pool_moves_one_row():
    win, vp, gs = _scene()
    try:
        _look(vp)
        gs[0].hidden = True                 # the pool skips an epoch row
        vp.scene.version += 1
        before = _batches(vp)
        assert id(gs[0]) not in before
        pool = vp._inst_pool
        m = QMatrix4x4(gs[6].xform)
        m.translate(1.0, -2.0, 0.5)
        gs[6].xform = m
        vp.scene.version += 1
        after = _batches(vp)
        assert vp._inst_pool[1] is pool[1]                # kept, row moved
        assert after == _fresh_batches(vp)
        assert after[id(gs[6])] != before[id(gs[6])]
    finally:
        _close(win)


def test_nested_matrix_edit_refreshes_world_rows_before_gathering():
    from core.group import Group

    win, vp, groups = _scene()
    try:
        child = groups[0]
        middle = Group(name="Inner container")
        middle.children = [child]
        middle.xform = QMatrix4x4()
        middle.xform.translate(-0.5, 1.0, 0.0)
        parent = Group(name="Container")
        parent.children = [middle]
        parent.xform = QMatrix4x4()
        parent.xform.translate(1.0, 2.0, 0.5)
        parent.xform.rotate(25.0, 0.0, 0.0, 1.0)
        vp.scene.groups[vp.scene.groups.index(child)] = parent
        vp.scene.version += 1
        before = _batches(vp)
        head, parts, tops, parents = vp._epoch_hist[vp._placements_epoch()]
        start, end = next((s, e) for gid, s, e in tops if gid == id(parent))
        assert [p[0] for p in parts[start:end]] == [id(parent), id(middle), id(child)]
        assert parents[start - head:end - head] == (-1, 0, 1)
        proxy = vp._placement_proxies[id(child)]

        for group in (child, parent):
            m = QMatrix4x4(group.xform)
            m.translate(0.5, -1.0, 0.25)
            group.xform = m
            vp.scene.version += 1
            pool = vp._inst_pool
            after = _batches(vp)            # no prior call to _placements
            world = (parent.xform * middle.xform * child.xform).data()
            assert after[id(proxy)] == tuple(np.round(np.float32(world), 5))
            assert after[id(proxy)] != before[id(proxy)]
            assert vp._inst_pool[1] is pool[1]
            row = next(i for i, g in enumerate(pool[1]) if g is proxy)
            assert vp._inst_pool[6][row].tobytes() == np.float32(world).tobytes()
            assert after == _fresh_batches(vp)
            before = after
    finally:
        _close(win)


def test_dense_parent_move_and_undo_match_fresh_pool_and_frames(monkeypatch):
    from PySide6.QtGui import QVector4D
    from core import _native
    from core.group import Group
    from core.history import MoveGroupCommand
    from views.viewport import Viewport

    vp = Viewport()
    try:
        prototypes = (_prisma(5), _prisma(7, h=1.5))
        siblings = []
        for i in range(96):
            group = Group(prototypes[i % 2])
            group.xform = QMatrix4x4()
            group.xform.translate((i % 12) * 1.5, (i // 12) * 1.25, (i % 7) * .2)
            group.xform.rotate(i * 11., .25, .5, 1.)
            if i % 3 == 0:
                group.xform.scale(-1., 1., 1.)
            if i == 5:
                group.xform.setRow(3, QVector4D(.01, 0., 0., 1.))
            if i % 4 == 0:
                group.material = {"color": (.2, .4, .7), "opacity": 1.}
            siblings.append(group)
        middle, parent = Group(prototypes[0]), Group(prototypes[1])
        middle.adopt(siblings)
        middle.xform.rotate(19., 0., 1., 0.)
        parent.adopt([middle])
        parent.xform.rotate(-17., 0., 0., 1.)
        fixed = Group(prototypes[0])
        fixed.xform = QMatrix4x4()
        vp.scene.groups[:] = [parent, fixed]
        vp.scene.version += 1
        assert vp._gather_instanced()
        old = vp._inst_pool
        assert len(old[1]) == len(siblings) + 3
        assert {mirrored for _, _, mirrored in old[5]} == {False, True}

        prepared = []
        prepare = vp._prepared_placement_frame

        def record(group, memo):
            frame = prepare(group, memo)
            if frame is not None:
                prepared.append(frame)
            return frame

        monkeypatch.setattr(vp, "_prepared_placement_frame", record)
        kernel = _native.qt_world_boxes()
        masks = []
        if kernel is not None:
            def record_boxes(bounds, matrices):
                boxes, mask = kernel(bounds, matrices)
                masks.append(mask)
                return boxes, mask

            monkeypatch.setattr(_native, "qt_world_boxes", lambda: record_boxes)
        command = MoveGroupCommand(parent, V(2.25, -.875, .625))
        for apply in (lambda: vp.history.execute(command), vp.history.undo):
            prepared.clear()
            masks.clear()
            assert apply() and vp._gather_instanced()
            moved = vp._inst_pool
            assert moved[1] is old[1]
            moved_count = len(siblings) + 2
            assert np.count_nonzero((moved[6] != old[6]).any(axis=1)) == moved_count
            assert len(prepared) == moved_count
            assert 1 < len(set(map(id, prepared))) < moved_count
            if kernel is not None:
                assert len(masks) == 1
                mask = masks.pop()
                assert len(mask) == moved_count and mask.any() and not mask.all()

            frames = vp._placement_frames
            memos = vp._placements_memo, vp._inst_pv_memo
            vp._placement_frames, vp._placements_memo = {}, None
            try:
                fresh = vp._inst_pool_build(moved[0])
                assert tuple(moved[1]) == tuple(fresh[1]) and moved[5] == fresh[5]
                for i in (2, 3, 4, 6, 7):
                    assert moved[i].tobytes() == fresh[i].tobytes()
                for group in moved[1]:
                    key, (bounds, inverse) = frames[id(group)]
                    ref, (ref_bounds, ref_inverse) = vp._placement_frames[id(group)]
                    assert key[:2] == ref[:2]
                    assert np.asarray(key[2]).tobytes() == np.asarray(ref[2]).tobytes()
                    assert np.asarray(bounds).tobytes() == np.asarray(ref_bounds).tobytes()
                    assert (np.asarray(inverse.data()).tobytes()
                            == np.asarray(ref_inverse.data()).tobytes())
            finally:
                vp._placement_frames = frames
                vp._placements_memo, vp._inst_pv_memo = memos
            old = moved
    finally:
        vp.close()


def test_nested_preview_restores_a_pinned_proxy_to_its_scene_placement():
    from core.group import Group

    win, vp, groups = _scene()
    try:
        child = groups[0]
        middle = Group(name="Moved container")
        middle.children = [child]
        middle.xform = QMatrix4x4()
        middle.xform.translate(0.5, 1.0, 0.0)
        root = Group(name="Outer container")
        root.children = [middle]
        root.xform = QMatrix4x4()
        root.xform.translate(3.0, 0.5, 2.0)
        root.material = {"color": [0.1, 0.2, 0.3]}
        vp.scene.groups[vp.scene.groups.index(child)] = root
        vp.scene.version += 1
        vp._placements()
        proxy = vp._placement_proxies[id(child)]
        assert proxy.owner is root
        assert proxy.material is root.material
        assert id(proxy) in _batches(vp)
        joined = proxy.xform.data()

        vp.begin_groups_preview([middle])
        assert id(proxy) in vp._preview_groups
        assert proxy.owner is middle and proxy.xform.data() != joined

        child.images = []  # the scene proxy must refresh this field too
        vp._tick = getattr(vp, "_tick", 0) + 1
        assert proxy in vp._placements()
        assert proxy.owner is root and vp._placement_top(proxy) == id(root)
        assert proxy.material is root.material and proxy.images is child.images
        assert np.float32(proxy.xform.data()).tobytes() == np.float32(joined).tobytes()
        assert id(proxy) not in _batches(vp)
    finally:
        vp.end_groups_preview()
        _close(win)


def test_editing_a_mesh_with_an_inherited_matrix_refreshes_its_pool_row():
    from core.group import Group

    win, vp, groups = _scene()
    try:
        child = groups[0]
        child.xform = None
        root = Group(name="Container")
        root.children = [child]
        root.xform = QMatrix4x4()
        root.xform.translate(10.0, 0.0, 0.0)
        vp.scene.groups = [root]
        vp.scene.version += 1
        vp._gather_instanced()
        proxy = vp._placement_proxies[id(child)]
        pool = vp._inst_pool
        old_row = next(i for i, g in enumerate(pool[1]) if g is proxy)
        assert pool[3][old_row, 0] == 11.0

        child.mesh.add_face([V(2.0, 0.0, 0.0), V(9.0, 0.0, 0.0), V(2.0, 1.0, 0.0)])
        vp.scene.version += 1
        vp._gather_instanced()
        current = vp._inst_pool
        row = next(i for i, g in enumerate(current[1]) if g is proxy)
        assert current[3][row, 0] == 19.0
        assert pool[3][old_row, 0] == 11.0
    finally:
        _close(win)


def test_moving_a_placement_refreshes_the_cached_frustum_bounds(monkeypatch):
    win, vp, groups = _scene()
    try:
        _look(vp)
        vp._frame_planes = [(-1.0, 0.0, 0.0, 10.0)]
        group = groups[0]
        original = QMatrix4x4(group.xform)
        placement_bbox = vp._placement_bbox

        def bbox(g):
            if g is group and g.xform == original:
                return None
            return placement_bbox(g)

        monkeypatch.setattr(vp, "_placement_bbox", bbox)
        assert id(group) in _batches(vp)
        original_pool = vp._inst_pool
        original_memo = vp._inst_bounds_memo
        assert id(group) in _batches(vp)
        assert vp._inst_bounds_memo is original_memo

        moved = QMatrix4x4(original)
        moved.translate(25.0, 0.0, 0.0)
        group.xform = moved
        vp.scene.version += 1
        assert id(group) not in _batches(vp)
        assert vp._inst_pool[1] is original_pool[1]
        assert vp._inst_bounds_memo[0] is vp._inst_pool
        assert vp._inst_bounds_memo is not original_memo

        group.xform = original
        vp.scene.version += 1
        assert id(group) in _batches(vp)
        vp.reset_document_caches()
        assert vp._inst_bounds_memo is None
        assert vp._inst_pool is None
        assert vp._inst_frame_memo is None
    finally:
        _close(win)


def test_a_picked_up_placement_leaves_the_batches_and_comes_back():
    win, vp, gs = _scene()
    try:
        _look(vp)
        everything = set(_batches(vp))
        assert id(gs[1]) in everything
        pool = vp._inst_pool
        bounds = vp._inst_bounds_memo[1]
        centers, radii = vp._inst_sphere_memo[1:]
        vp.begin_groups_preview([gs[1]])
        vp._tick = getattr(vp, "_tick", 0) + 1            # a new frame
        assert set(_batches(vp)) == everything - {id(gs[1])}
        assert vp._inst_pool[0] != pool[0]
        assert all(new is old for new, old in zip(vp._inst_pool[1:], pool[1:]))
        assert vp._inst_bounds_memo[1] is bounds
        assert vp._inst_sphere_memo[1] is centers
        assert vp._inst_sphere_memo[2] is radii
        vp.end_groups_preview()
        vp._tick += 1
        assert set(_batches(vp)) == everything
    finally:
        _close(win)


def test_preview_preserves_a_new_signed_zero_in_the_matrix_rows():
    from PySide6.QtGui import QVector4D

    win, vp, gs = _scene()
    try:
        vp._gather_instanced()
        pool = vp._inst_pool
        group = gs[0]
        i = next(i for i, g in enumerate(pool[1]) if g is group)
        assert not np.signbit(pool[6][i, 4])

        group.xform.setRow(0, QVector4D(1.0, -0.0, 0.0, 0.0))
        vp.scene.version += 1
        vp._gather_instanced()
        assert vp._inst_pool is pool   # the numeric placement epoch did not change

        vp.begin_groups_preview([gs[1], gs[3]])
        vp._tick = getattr(vp, "_tick", 0) + 1
        batches = _batches(vp)
        assert id(gs[1]) not in batches and id(gs[3]) not in batches
        assert vp._inst_pool[2] is pool[2] and vp._inst_pool[3] is pool[3]
        assert np.signbit(vp._inst_pool[6][i, 4])
    finally:
        vp.end_groups_preview()
        _close(win)


def test_preview_reuploads_only_the_batch_whose_indices_changed():
    from unittest.mock import Mock

    win, vp, gs = _scene()
    try:
        original = vp._gather_instanced()
        uploads = {key: {"mat_vbo": Mock(), "mat_sig": None} for key in original}
        for key, (_m, _p, batch, _mir) in original.items():
            vp._update_inst_matrices(uploads[key], batch)

        vp.begin_groups_preview([gs[1]])
        vp._tick = getattr(vp, "_tick", 0) + 1
        current = vp._gather_instanced()
        assert current.keys() == original.keys()
        for key, (mesh, _p, batch, _mir) in current.items():
            entry = uploads[key]
            assert batch is not original[key][2]
            vp._update_inst_matrices(entry, batch)
            assert entry["mat_batch"] is batch
            allocate = entry["mat_vbo"].allocate
            assert allocate.call_count == (2 if mesh is gs[1].mesh else 1)
            raw = batch.mats[batch.idx].tobytes()
            assert allocate.call_args.args == (raw, len(raw))
    finally:
        vp.end_groups_preview()
        _close(win)


def test_a_turn_into_a_mirror_image_makes_a_new_pool():
    win, vp, gs = _scene()
    try:
        _look(vp)
        _batches(vp)
        pool = vp._inst_pool
        m = QMatrix4x4(gs[2].xform)
        m.scale(-1.0, 1.0, 1.0)
        gs[2].xform = m
        vp.scene.version += 1
        assert _batches(vp) == _fresh_batches(vp)
        assert vp._inst_pool[1] is not pool[1]
    finally:
        _close(win)


def test_moving_a_plain_group_is_only_matrices_unless_its_mesh_is_a_prototype():
    from core.group import Group
    win, vp, gs = _scene()
    try:
        plain = Group(_prisma(5), name="plain")             # no matrix
        vp.scene.groups.append(plain)
        vp.scene.version += 1
        old = vp._placements_epoch()
        plain.mesh.add_face([V(0, 0, 9), V(1, 0, 9), V(1, 1, 9)])   # edited
        vp.scene.version += 1
        assert vp._epoch_only_matrices(old)
        # the same mesh drawn by a placement too: its edit is not a move
        shared = Group(gs[0].mesh, name="shared")
        vp.scene.groups.append(shared)
        vp.scene.version += 1
        old = vp._placements_epoch()
        shared.mesh.add_face([V(0, 0, 7), V(1, 0, 7), V(1, 1, 7)])
        vp.scene.version += 1
        assert not vp._epoch_only_matrices(old)
    finally:
        _close(win)
