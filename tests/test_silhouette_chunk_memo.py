# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""The outline pass keeps each loose group's chunk while the scene's
version stays (night of 19-11): every ~80 ms of an orbit it asked all the
groups for theirs again. Frame after frame the outline uploaded is the one
worked out asking afresh, and an edit shows in the next one."""
from __future__ import annotations

import os

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

import math  # noqa: E402

import pytest  # noqa: E402
from PySide6.QtGui import QVector3D as V  # noqa: E402
from PySide6.QtWidgets import QApplication  # noqa: E402

from tests.test_edit_context_keeps_rows import _box  # noqa: E402

_app = QApplication.instance() or QApplication([])


class _Vbo:
    def __init__(self):
        self.raw = None

    def bind(self):
        pass

    def release(self):
        pass

    def allocate(self, raw, n=None):
        self.raw = raw if isinstance(raw, (bytes, bytearray)) else b""


@pytest.fixture
def vp():
    from core.group import Group
    from views.main_window import MainWindow
    win = MainWindow()
    v = win.viewport
    v.resize(1000, 700)
    sc = v.scene
    sc.guides.clear()
    for i in range(12):
        sc.groups.append(Group(_box(2.0 * i, (i % 3) * 2.0, 1.0,
                                    curved=i % 2 == 0), name=f"G{i}"))
    sc.version += 1
    v.camera.set_view("iso")
    v.camera.fit_to(V(-1, -1, 0), V(25, 7, 2))
    v._silhouette_vbo = _Vbo()
    try:
        yield v
    finally:
        win._saved_version = sc.version
        win.close()


def _outline(vp, fresh):
    vp._sil_last = None
    if fresh:
        vp._sil_chunk_memo = None
    vp._upload_silhouette_edges()
    return vp._silhouette_vbo.raw


def test_the_outline_is_the_one_asked_afresh(vp, monkeypatch):
    asked = []
    real = type(vp)._group_chunk

    def spy(self, g):
        asked.append(g.name)
        return real(self, g)

    monkeypatch.setattr(type(vp), "_group_chunk", spy)
    seen = set()
    for k in range(10):
        vp.camera.yaw += math.radians(37)
        vp.camera.pitch = math.radians(10 + 7 * (k % 5))
        got = _outline(vp, fresh=False)
        n = len(asked)
        want = _outline(vp, fresh=True)
        assert got == want, k
        seen.add(got)
        if k:
            assert n == n0, "the kept chunks were asked for again"
        n0 = len(asked)
        asked.clear()
        _outline(vp, fresh=False)              # warm the memo again
        n0 = len(asked)
        asked.clear()
    assert len(seen) > 2 and all(seen)          # the outline changes, and is


def test_outline_table_reuses_its_ids_and_reads_a_caller_list_in_order(vp):
    _outline(vp, fresh=False)
    _, groups, _, ids = vp._sil_groups
    assert isinstance(groups, tuple)
    vp._sil_table = None
    vp._silhouette_table(groups)
    assert vp._sil_table[0][1] is ids

    a, b = (next(g for g in groups if g.name == name) for name in ("G0", "G1"))
    caller = [a, b, a]
    assert vp._silhouette_table(caller)[1] == [a, b, a]
    caller[:] = [a, a, b]
    assert vp._silhouette_table(caller)[1] == [a, a, b]
    assert vp._sil_table[0][1] == tuple(map(id, caller))


def test_outline_cull_keeps_prototype_order_and_raw_bounds(vp, monkeypatch):
    import numpy as np

    def prototype(xs):
        count = len(xs)
        groups = [object() for _ in xs]
        fwd = np.repeat(np.eye(3, 4)[None, :, :], count, axis=0)
        fwd[:, 0, 3] = xs
        return {"groups": groups, "ids": set(map(id, groups)), "rev": 0,
                "fwd": fwd, "inv": np.repeat(np.eye(3, 4)[None, :, :], count, axis=0),
                "lo": np.zeros((count, 3)), "hi": np.zeros((count, 3)),
                "d0": np.zeros(1), "d1": np.zeros(1),
                "n0": np.zeros((1, 3)), "n1": np.zeros((1, 3)),
                "single": np.ones(1, bool), "seg": np.array([[[0, 0, 0], [0, 1, 0]]])}

    a, b, c = table = [prototype([1, 2]), prototype([3]), prototype([4, 5])]
    a["lo"][0, 0] = np.nan  # the positive x plane uses the upper bound
    c["hi"][0, 1] = np.inf  # infinity times -0 must fail this comparison
    c["hi"][1, 0] = -1.0
    monkeypatch.setattr(vp, "_silhouette_table", lambda _: (table, []))
    computed = []
    compute = vp._instanced_silhouette_rows

    def record(t, e, rows):
        computed.append(rows.tolist())
        return compute(t, e, rows)

    monkeypatch.setattr(vp, "_instanced_silhouette_rows", record)

    def outline(*xs, planes, skip=()):
        with np.errstate(invalid="ignore"):
            got, rest = vp._instanced_silhouettes([], V(0, 0, 1), planes, skip)
        want = np.array([[[x, 0, 0], [x, 1, 0]] for x in xs], np.float32)
        assert not rest and got == want.tobytes()

    planes = [(1.0, -0.0, 0.0, 0.0)]
    outline(1, 2, 3, planes=planes)
    assert c["memo"][2] == b""
    assert computed == [[0, 1], [0]]
    kept = b["memo"]
    c["hi"][1, 0] = 1.0
    c["rev"] += 1
    computed.clear()
    outline(2, 3, 5, planes=planes, skip={id(a["groups"][0])})
    assert b["memo"] is kept   # the reused entry stays between both new ones
    assert computed == [[1], [1]]

    c["hi"][1] = (1e16, -1e16, 1.0)
    outline(4, 5, planes=[(1.0, 1.0, 1.0, -0.5)])
    outline(1, 2, 3, 4, 5, planes=None)
    first, fourth = id(a["groups"][0]), id(c["groups"][0])
    kept = b["memo"]
    outline(2, 3, 5, planes=None, skip=(first, fourth, first, id(object())))
    assert b["memo"] is kept
    outline(1, 2, 3, 4, 5, planes=None)
    computed.clear()
    outline(planes=[(0.0, 0.0, 0.0, -1.0)])
    assert not computed


def test_outline_batches_preserve_core_layout_and_prototype_order(vp, monkeypatch):
    import numpy as np

    eye = V(2.0, -3.0, 1.0)
    e = np.array([eye.x(), eye.y(), eye.z()])
    scale = float(2 ** 30)
    segments = np.array([[[scale, 1.0, -scale], [scale, 2.0, -scale]],
                         [[-0.0, -0.0, -0.0], [0.0, 1.0, 0.0]]])
    planes = ((1.0, 0.0, 0.0, 0.0),)
    table = []
    for i in range(66):
        count = 1 + 2 * (i % 2)
        inv = np.empty((count, 4, 3), np.float64).swapaxes(-1, -2)
        inv[:] = np.eye(3, 4)
        fwd = inv.copy(order="K")
        fwd[:, 0, :] = [scale, 1.0, scale, -0.0]
        fwd[:, 1, 3] = i + 0.25 * np.arange(count)
        hi = np.zeros((count, 3))
        hi[1:2, 0] = -1.0   # visible rows may have a gap
        if i == 0:
            fwd = np.ascontiguousarray(fwd)    # a different contraction layout
        table.append({
            "fwd": fwd, "inv": inv, "batch_layout": i != 0,
            "lo": np.zeros_like(hi), "hi": hi,
            "n0": np.eye(2, 3), "n1": np.eye(2, 3),
            "d0": np.array([e[0], e[1]]), "d1": np.nextafter(e[:2], -np.inf),
            "seg": segments, "single": np.array([False, True]), "rev": 0,
        })
    individual = [vp._instanced_silhouette_rows(t, e, np.flatnonzero(t["hi"][:, 0] >= 0))
                  for t in table]
    table[7]["memo"] = ((tuple(e), planes), 0, individual[7], frozenset())
    hit = table[7]["memo"]
    monkeypatch.setattr(vp, "_silhouette_table", lambda _: (table, []))
    calls = []
    batch = vp._instanced_silhouette_batch
    assert batch(e, table, np.array([0]), np.array([[0]])) is None

    def counted(eye, table, prototypes, selected, pack):
        calls.append(len(prototypes))
        assert pack is not None
        assert (selected == ([0, 2] if selected.shape[1] == 2 else [0])).all()
        return batch(eye, table, prototypes, selected, pack)

    monkeypatch.setattr(vp, "_instanced_silhouette_batch", counted)
    got, rest = vp._instanced_silhouettes([], eye, planes)
    assert not rest and got == b"".join(individual)
    assert calls == [32, 32]  # two alternating shapes, one fallback and one hit
    assert table[7]["memo"] is hit

    pack = vp._silhouette_batch_packing(table)
    pack["fwd"] = np.ascontiguousarray(pack["fwd"])
    for i, t in enumerate(table):
        if i != 7:
            del t["memo"]
    got, _ = vp._instanced_silhouettes([], eye, planes)
    assert got == b"".join(individual) and calls == [32, 32, 32, 32]


def test_packed_outline_tracks_moves_and_rebuilt_tables(vp):
    import numpy as np
    from PySide6.QtGui import QMatrix4x4
    from core.group import Group
    from core.history import DeleteGroupCommand, MoveGroupCommand, SetGroupMaterialCommand
    from tests.test_move_incremental_passes import _prisma

    scene = vp.scene
    groups = [Group(_prisma(6, r=1.0 + i / 20.0)) for i in range(66)]
    for i, group in enumerate(groups):
        group.xform = QMatrix4x4()
        group.xform.translate(float(i), 0.0, 0.0)
    scene.groups[:] = groups
    scene.version += 1
    eye = np.array([16.0, -8.0, 4.0])
    row = np.array([0])
    eye_v, planes = V(*eye), [(1.0, 0.0, 0.0, -0.5)]
    preview = {id(groups[0])}

    def check(table, pack):
        selected = np.zeros((len(table), 1), dtype=np.intp)
        assert vp._instanced_silhouette_batch(eye, table, np.arange(len(table)),
                                              selected, pack) == [
            vp._instanced_silhouette_rows(t, eye, row) for t in table]

    table, _ = vp._silhouette_table(scene.groups)
    pack = vp._silhouette_batch_packing(table)
    assert pack is not None
    check(table, pack)
    before, _ = vp._instanced_silhouettes(scene.groups, eye_v, planes)
    bounds = vp._sil_cull_rows
    assert bounds[0] is table
    skipped, _ = vp._instanced_silhouettes(scene.groups, eye_v, planes, preview)
    assert before != skipped and vp._sil_cull_rows is bounds

    assert vp.history.execute(MoveGroupCommand(groups[0], V(-4, 2, 0)))
    moved, _ = vp._silhouette_table(scene.groups)
    assert moved is table and vp._silhouette_batch_packing(moved) is pack
    assert vp._sil_cull_rows is None
    lane = pack["row_starts"][0]
    assert pack["fwd"][lane].tobytes() == moved[0]["fwd"][0].tobytes()
    assert pack["inv"][lane].tobytes() == moved[0]["inv"][0].tobytes()
    check(moved, pack)
    got, _ = vp._instanced_silhouettes(scene.groups, eye_v, planes)
    assert got == skipped and vp._sil_cull_rows is None
    vp._instanced_silhouettes(scene.groups, eye_v + V(1, 0, 0), planes)
    assert vp._sil_cull_rows[0] is table
    assert vp._sil_cull_rows[4][0].tolist() == moved[0]["hi"][0].tolist()

    for command in (SetGroupMaterialCommand(groups[0], {"color": [0.1, 0.2, 0.3]}),
                    DeleteGroupCommand(groups[1])):
        assert vp.history.execute(command)
        rebuilt, _ = vp._silhouette_table(scene.groups)
        assert rebuilt is not table and vp._sil_batch_pack is None
        assert vp._sil_cull_rows is None
        newer = vp._silhouette_batch_packing(rebuilt)
        assert newer is not None and newer is not pack
        check(rebuilt, newer)
        table, pack = rebuilt, newer

    before_points = table[0]["seg"].tobytes()
    mesh = groups[0].mesh
    for v in list(mesh.vertices):
        mesh.place_vertex(v, v.position + V(0, 0, 0.5))
    scene.version += 1
    rebuilt, _ = vp._silhouette_table(scene.groups)
    assert vp._sil_batch_pack is None
    assert rebuilt[0]["seg"].tobytes() != before_points
    newer = vp._silhouette_batch_packing(rebuilt)
    assert newer is not None and newer is not pack
    check(rebuilt, newer)

    vp.reset_document_caches(keep_bakes=True)
    assert vp._sil_batch_pack is None and vp._sil_cull_rows is None


@pytest.mark.parametrize("memo_limit", (256, 8))
def test_dense_outline_refresh_matches_rebuild_and_keeps_packed_rows(vp, monkeypatch, memo_limit):
    import numpy as np
    from PySide6.QtGui import QMatrix4x4
    from core.group import Group
    from core.history import MoveGroupCommand
    from tests.test_move_incremental_passes import _prisma

    monkeypatch.setattr(vp, "_PLACEMENT_FRAME_MEMO_LIMIT", memo_limit)
    meshes = [_prisma(8, r=0.5 + i / 32) for i in range(16)]
    children = [Group(meshes[i % len(meshes)]) for i in range(1031)]
    for i, child in enumerate(children):
        child.xform = QMatrix4x4()
        child.xform.translate(i % 41, i // 41, i % 3 - 1.)
        if i % 3 == 0:
            child.xform.rotate(i % 37, 0., 0., 1.)
        if i % 11 == 0:
            child.xform.scale(-.75, 1.25, 1.)
        if i % 17 == 0:
            child.material = {"color": (.23, .47, .52)}
    parent = Group()
    parent.material = {"color": (.12, .18, .22)}
    parent.adopt(children)
    vp.scene.groups[:] = [parent]
    vp.scene.version += 1
    eye = V(-3., 8., 12.)
    groups = vp._placements()
    table, rest = vp._silhouette_table(groups)
    pack = vp._silhouette_batch_packing(table)
    assert not rest and pack is not None

    def snapshot(entries, packing):
        matrices = tuple((np.asarray(t["xf"], np.float64).tobytes(),
                          *(t[key].tobytes() for key in ("fwd", "inv", "lo", "hi")))
                         for t in entries)
        return matrices, packing["fwd"].tobytes(), packing["inv"].tobytes()

    command = MoveGroupCommand(parent, V(.125, -.375, .625))
    for apply in (lambda: vp.history.execute(command), vp.history.undo):
        assert apply()
        groups = vp._placements()
        moved, rest = vp._silhouette_table(groups)
        assert not rest and moved is table
        assert vp._silhouette_batch_packing(moved) is pack
        actual = vp._instanced_silhouettes(groups, eye, None)
        memo = vp._sil_table, vp._sil_batch_pack, vp._sil_cull_rows
        vp._sil_table = None
        try:
            fresh, rest = vp._silhouette_table(groups)
            assert not rest and fresh is not table
            assert snapshot(moved, pack) == snapshot(fresh, vp._silhouette_batch_packing(fresh))
            assert actual == vp._instanced_silhouettes(groups, eye, None)
        finally:
            vp._sil_table, vp._sil_batch_pack, vp._sil_cull_rows = memo

    # One valid changed row followed by a singular row must leave the table intact.
    before = snapshot(table, pack), tuple(t["rev"] for t in table)
    table[0]["groups"][0].xform.translate(.5, 0., 0.)
    table[-1]["groups"][-1].xform.scale(0., 0., 0.)
    assert not vp._sil_table_moved(table, [])
    assert before == (snapshot(table, pack), tuple(t["rev"] for t in table))


def test_an_edit_shows_in_the_next_outline(vp):
    before = _outline(vp, fresh=False)
    g = next(g for g in vp.scene.groups if g.name == "G1")   # not curved
    g.mesh = _box(2.0, 2.0, 1.0, curved=True)   # its curved remake
    vp.scene.version += 1
    after = _outline(vp, fresh=False)
    assert after == _outline(vp, fresh=True)
    assert len(after) > len(before)


def test_a_vertex_moved_in_place_shows_in_the_next_outline(vp):
    g = next(g for g in vp.scene.groups if g.name == "G0")   # curved
    before = _outline(vp, fresh=False)
    for v in list(g.mesh.vertices):
        g.mesh.place_vertex(v, v.position + V(0.0, 0.0, 0.5))
    vp.scene.version += 1
    after = _outline(vp, fresh=False)
    assert after == _outline(vp, fresh=True)
    assert after != before


def test_a_mesh_swapped_without_a_version_is_read(vp):
    """_group_chunk tells another mesh from its entry's at any version
    (#134): so does the kept chunk."""
    g = next(g for g in vp.scene.groups if g.name == "G3")   # not curved
    before = _outline(vp, fresh=False)
    g.mesh = _box(6.0, 0.0, 1.0, curved=True)
    after = _outline(vp, fresh=False)
    assert after == _outline(vp, fresh=True)
    assert after != before
