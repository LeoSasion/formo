# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Resolving a dimension's vertex anchor does not build the lazy meshes
it walks past. On Marco's Queñuamarca plaza (3 400 placements) each
anchored cota on a sheet built all 164 deferred meshes to ask their
registries — 3.6 s on opening the composer (2026-11-12)."""
from __future__ import annotations

from PySide6.QtGui import QVector3D as V

from core import mesh as M
from core.dimension import resolve_vertex_anchor
from tests.test_deferred_mesh import _open, binary  # noqa: F401
from tests.test_igz_format3 import _scene
from formats import igz


def test_an_anchor_builds_only_the_mesh_it_sits_on(binary, monkeypatch,
                                                   tmp_path):
    path = tmp_path / "doc.igz"
    igz.save_scene(_scene(tmp_path), path)
    lazy = _open(monkeypatch, path, True)
    meshes = {id(g.mesh): g.mesh for g in lazy.groups}
    deferred = [m for m in meshes.values() if type(m) is M.DeferredMesh]
    assert deferred, "the groups should open deferred"
    # A point on no group: nothing is built, no anchor.
    assert resolve_vertex_anchor(lazy, V(55, 55, 55)) is None
    assert all(type(m) is M.DeferredMesh for m in deferred)
    # The corner of the second chair (placed at x = 5, y = 20): found,
    # and only the chairs' prototype is built.
    mesa = next(g.mesh for g in lazy.groups if g.name == "Mesa")
    mesa_lazy = type(mesa) is M.DeferredMesh
    a = resolve_vertex_anchor(lazy, V(6, 21, 0))
    assert a is not None
    assert (type(mesa) is M.DeferredMesh) == mesa_lazy   # left alone
    # The classic group's corner is found too, after the cache of
    # placements was made.
    assert resolve_vertex_anchor(lazy, V(2, 30, 0)) is not None

def test_dimension_candidates_preserve_first_hit_and_neighbour_cells(monkeypatch):
    from core.dimension import resolve_vertex_anchor
    from core.group import Group
    from core.mesh import Mesh
    from core.scene import Scene
    from PySide6.QtGui import QMatrix4x4, QVector3D

    sc = Scene()
    mesh = Mesh()
    edge = mesh.add_edge(QVector3D(.000049, 0, 0), QVector3D(1, 0, 0))
    for i in range(101):
        g = Group(mesh)
        g.xform = QMatrix4x4()
        if i < 99:
            g.xform.translate(4. * i + 2., 3., 0.)
        sc.groups.append(g)
    calls = []
    before = Mesh.vertex_at

    def count(m, point):
        calls.append(m)
        return before(m, point)

    monkeypatch.setattr(Mesh, "vertex_at", count)
    hit = resolve_vertex_anchor(sc, QVector3D(.000051, 0, 0))
    assert hit.vertex is edge.v0 and hit.chain == (sc.groups[-2],)
    assert calls.count(mesh) < 10
    # Placement matrices have not changed. The mutable registry has.
    fresh = mesh.add_edge(QVector3D(2, 2, 2), QVector3D(3, 2, 2))
    assert resolve_vertex_anchor(sc, QVector3D(2, 2, 2)).vertex is fresh.v0
    assert resolve_vertex_anchor(sc, QVector3D(3.e25, 0., 0.)) is None

def test_registered_rows_never_treat_queries_as_existing_vertices():
    import pytest
    from core._native import require

    fn = require().registered_rows
    pts = [(.000049, 0., 0.), (.000051, 0., 0.), (.0003, 0., 0.)]
    assert fn(pts, {}, 1.e4) == []
    assert fn(pts, {(0, -1, 1): None}, 1.e4) == [0, 1]
    assert fn(pts, {(2, 0, 0): None}, 1.e4) == [1, 2]
    assert fn(pts, {(2**80, 0, 0): None}, 1.e4) is None
    assert fn(pts, {(-2**80, 0, 0): None}, 1.e4) is None
    assert fn(pts, {(i, 0, 0): None for i in range(100)}, 1.e4) is None
    assert fn([(.1, 0., float("inf"))], {}, 1.e4) is None
    with pytest.raises(ValueError):
        fn([], {}, 0.)


def test_deferred_anchor_filter_reuses_the_bounds_but_checks_the_vertices(monkeypatch):
    import numpy as np
    from core._native import require
    from core.dimension import _may_hold

    bounds = require().placement_bounds
    calls = []

    def count(rows):
        calls.append(rows.shape)
        return bounds(rows)

    def deferred(points):
        def unexpected(_):
            raise AssertionError("The filter must not build a mesh")

        mesh = M.Mesh()
        M.DeferredMesh.defer(mesh, unexpected, 0, {"pos": points})
        return mesh

    monkeypatch.setattr(require(), "placement_bounds", count)
    mesh = deferred(np.array([[0., -0., -1.], [3., 2., 1.]], dtype=np.float32))
    assert not _may_hold(mesh, V(11, 9, 8), 1e-4)
    assert not _may_hold(mesh, V(1, 1, 0), 1e-4)
    assert _may_hold(mesh, V(3.00015, 2, 1), 1e-4)
    assert calls == [(2, 3)]
    # Non-finite extension data must not hide a finite point in that array.
    unusual = deferred([[float("nan"), 0., 0.], [3., 2., 1.]])
    assert _may_hold(unusual, V(3, 2, 1), 1e-4)
    assert not _may_hold(deferred([]), V(), 1e-4)
    assert calls == [(2, 3)]


def test_repeated_mesh_with_instance_lookup_visits_short_and_long_runs_in_order():
    from core.group import Group
    from core.scene import Scene
    from PySide6.QtGui import QMatrix4x4

    scene = Scene()
    seen = []
    for length in (1, 4, 15, 16, 100):
        mesh = M.Mesh()
        mesh.vertex_at = lambda p: seen.append(p.x())
        for i in range(length):
            group = Group(mesh)
            group.xform = QMatrix4x4()
            group.xform.translate(len(scene.groups), 0., 0.)
            scene.groups.append(group)
    assert resolve_vertex_anchor(scene, V()) is None
    assert seen == [-i for i in range(len(scene.groups))]
