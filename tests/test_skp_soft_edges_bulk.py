# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Bulk flag resolution matches the original final-registry lookup exactly."""
from types import SimpleNamespace

import numpy as np
from PySide6.QtGui import QMatrix4x4, QVector3D

from core.mesh import Mesh
from core.scene import Scene
from formats import igz, skp, skp_openskp


_IDENTITY = QMatrix4x4()


def _payload():
    source = SimpleNamespace(
        vertices={i: SimpleNamespace(x=x, y=y, z=0) for i, (x, y) in enumerate(
            [(0, 0), (40, 0), (40, 40), (0, 40)])},
        edges={i: SimpleNamespace(v1_id=i, v2_id=(i + 1) % 4,
                                  soft=i == 0, hidden=i == 1, smooth=i == 2,
                                  curve_id=17 if i >= 2 else None)
               for i in range(4)})
    segments = []
    skp_openskp._soft_edge_segments(source, QMatrix4x4(), segments)
    square = skp_openskp._world_points(
        np.array([(v.x, v.y, v.z) for v in source.vertices.values()])
        * skp_openskp._INCH, QMatrix4x4())
    faces = [(square, [], {"color": [0.2, 0.4, 0.6], "back": True})]
    # A point first welds to the neighbouring cell; a later point claims
    # its own cell. vertex_at must resolve against that FINAL registry.
    a, b, c = (-4e-5, 0, 0), (5.1e-5, 0, 0), (14.9e-5, 0, 0)
    y, z = (0, 2, 0), (0, 0, 2)
    faces += [([p, y, z], [], {"mat": "Boundary"}) for p in (a, b, c)]
    segments += [(b, y), (y, b), (b, b), ((90, 90, 90), y)]
    for i in range(280):
        x = float(i + 3)
        ring = [(x, 0, 0), (x + 1, 0, 0), (x + 1, 1, 0), (x, 1, 0)]
        holes = [[(x + .2, .2, 0), (x + .4, .2, 0), (x + .4, .4, 0)]] \
            if i % 19 == 0 else []
        faces.append((ring, holes, {"layer": "Faces", "opacity": 0.5}))
        segments += [(ring[0], ring[1]), (ring[1], ring[0])]
    group = {"name": "Large", "faces": faces, "soft_edges": segments}
    proto = dict(group, name="Prototype", instances=[_IDENTITY, _IDENTITY],
                 children=[{"proto": 1, "xform": _IDENTITY}])
    child = {"name": "Child", "faces": faces[:1], "soft_edges": segments[:3],
             "instances": []}
    small = dict(child, name="Small")
    return {"groups": [group, small], "protos": [proto, child]}


def _reference_soften(mesh, vertices, edge_map, segments, tick):
    for k, (a, b) in enumerate(segments):
        if not k & 4095:
            tick()
        va = mesh.vertex_at(QVector3D(*a))
        vb = mesh.vertex_at(QVector3D(*b))
        if va is None or vb is None or va is vb:
            continue
        edge = mesh.find_edge(va, vb)
        if edge is not None:
            edge.soft = True


def _signature(scene):
    def group(g, path):
        # Imports create fresh UUIDs. Give both executions the same ids
        # before comparing their complete re-save bytes.
        g.uid = path
        mesh = g.mesh
        vid = {v: i for i, v in enumerate(mesh.vertices)}
        fid = {f: i for i, f in enumerate(mesh.faces)}
        return (g.name, g.xform.data() if g.xform is not None else None,
                [v.position.toTuple() for v in mesh.vertices],
                [(vid[e.v0], vid[e.v1], e.soft, e.hidden, e.curve, e.layer,
                  [fid[f] for f in e.faces]) for e in mesh.edges],
                [([vid[v] for v in f.loop], [[vid[v] for v in h] for h in f.hole_loops],
                  f.attrs) for f in mesh.faces],
                [group(c, f"{path}/{i}") for i, c in enumerate(g.children or [])])
    return [group(g, str(i)) for i, g in enumerate(scene.groups)]


def test_bulk_flags_match_original_lookup_and_resave(tmp_path, monkeypatch):
    original = Mesh.vertex_at
    calls = []

    def counted(mesh, position):
        calls.append(1)
        return original(mesh, position)

    monkeypatch.setattr(Mesh, "vertex_at", counted)
    expected, actual = Scene(), Scene()
    with monkeypatch.context() as mp:
        mp.setattr(skp, "_soften_bulk_edges", _reference_soften)
        skp.apply_payload(expected, _payload())
    old_calls = len(calls)
    calls.clear()
    skp.apply_payload(actual, _payload())
    assert len(calls) < old_calls // 4
    assert _signature(actual) == _signature(expected)
    assert actual.groups[2].mesh is actual.groups[3].mesh
    # The existing adapter maps soft, hidden and smooth to soft. Curve ids
    # are not imported; this optimization keeps that contract unchanged.
    for edge in actual.groups[0].mesh.edges[:4]:
        assert not edge.hidden and edge.curve is None
    assert [e.soft for e in actual.groups[0].mesh.edges[:4]] == [True, True, True, False]
    actual.ifc_namespace = expected.ifc_namespace   # one namespace (#1236)
    before, after = tmp_path / "before.igz", tmp_path / "after.igz"
    igz.save_scene(expected, before)
    igz.save_scene(actual, after)
    assert before.read_bytes() == after.read_bytes()


def test_bulk_flags_keep_reporting_inside_a_large_group(monkeypatch):
    import time

    ticks = iter(range(100000))
    monkeypatch.setattr(time, "monotonic", lambda: next(ticks))
    payload = _payload()
    payload["groups"][0]["soft_edges"] *= 40
    reports = []
    scene = Scene()

    def progress(fraction, text):
        assert all(g.mesh.faces or g.children for g in scene.groups)
        reports.append(fraction)

    skp.apply_payload(scene, payload, progress)
    assert len(reports) > 10
    assert reports == sorted(reports)


def test_noisy_segments_match_final_lookup_without_changing_other_flags():
    for seed in range(20):
        rng = np.random.default_rng(seed)
        points = rng.integers(-3, 4, size=(90, 3)) * .5
        points += rng.choice([0, 4.9e-5, 5.1e-5, 1.49e-4], size=points.shape)
        segments = [(points[a] + noise, points[b])
                    for a, b, noise in zip(rng.integers(len(points), size=200),
                                            rng.integers(len(points), size=200),
                                            rng.choice([0, 1e-6, -1e-6], size=200))]
        meshes = []
        for soften in (_reference_soften, skp._soften_bulk_edges):
            mesh = Mesh()
            vertices, inverse = mesh.bulk_weld(points)
            edges = {}
            mesh.add_faces_welded(vertices, inverse, [3] * 30, [1] * 30, edge_map=edges)
            for i, edge in enumerate(mesh.edges):
                edge.hidden, edge.curve, edge.layer = i % 2 == 0, i + 10, "Edges"
            soften(mesh, vertices, edges, segments, lambda: None)
            meshes.append([(e.soft, e.hidden, e.curve, e.layer) for e in mesh.edges])
        assert meshes[0] == meshes[1]


def test_native_endpoint_index_keeps_float_equality_and_unbounded_list_integers():
    from core._native import require

    m, tiny = 2.**-24, 2.**-150
    infinity, nan = float("inf"), float("nan")
    lookup = require().WeldedPointIndex([
        (1. + m, 1. + 3 * m, 0.), (0., 0., 0.), (-tiny, tiny, 0.),
        (nan, 1., 2.), (infinity, 1., 2.), (1.e308, 1., 2.), (2.**53, 0., 0.)])
    assert lookup.endpoints([
        [(1., 1. + 4 * m, 0.), (1. + m, 1. + 3 * m, 0.)],
        [(-0., 0., 0.), (-tiny, tiny, 0.)],
        [(nan, 1., 2.), (infinity, 1., 2.)],
        [(2**53 + 1, 0., 0.), (2**53, 0., 0.)],
        [(2**1024, 1., 2.), (-2**1024, 1., 2.)],
    ]) == [0, -1, 2, -1, -1, 5, -1, 6, -1, -1]


def test_packed_soft_segments_respect_tick_boundaries_and_final_registry(monkeypatch):
    from formats.skp_consumption import SoftSegments

    payload = _payload()
    original = payload["groups"][0]["soft_edges"]
    # Boundaries cross a read-only, unaligned input and a reversed slice.
    pairs = np.asarray(original * 16, dtype=np.float32)
    first = pairs[:4050]
    view = np.ndarray(first.shape, np.float32,
                      buffer=bytearray(first.nbytes + 1), offset=1)
    view[:] = first
    packed = SoftSegments()
    for part in (view, pairs[4050:4096], pairs[:0], pairs[4096:][::-1]):
        packed.add(part)
    before = [a.tobytes() for a in packed.chunks]
    snapshots = []

    for lookup in (_reference_soften, skp._soften_bulk_edges):
        mesh = Mesh()
        rows = payload["groups"][0]["faces"]
        xyz = [p for outer, _, _ in rows for p in outer]
        sizes = [len(outer) for outer, _, _ in rows]
        vs, ids = mesh.bulk_weld(xyz)
        edges = {}
        mesh.add_faces_welded(vs, ids, sizes, [1] * len(sizes), edge_map=edges)
        at_tick = []

        def record():
            at_tick.append(tuple(e.soft for e in mesh.edges))

        if lookup is skp._soften_bulk_edges:
            def fail(_):
                raise AssertionError("Packed edges should not expand to Python tuples")
            monkeypatch.setattr(SoftSegments, "__iter__", fail)
        lookup(mesh, vs, edges, packed, record)
        assert len(at_tick) == (len(packed) + 4095) // 4096
        record()
        snapshots.append(at_tick)
    assert snapshots[0] == snapshots[1]
    assert [a.tobytes() for a in packed.chunks] == before



def test_small_parts_keep_seams_empty_rings_and_partial_point_registration():
    a, b, c, d = (0., 0., 0.), (1., 0., 0.), (1., 1., 0.), (0., 1., 0.)
    unused = (3., 2., 1.)
    faces = [
        ([a, b, c], [[]], {"mat": "Panel"}),
        ([], [], {"empty": True}),
        ([unused, (float("nan"), 0., 0.), a], [], None),
        ([c, d, a], [], {"mat": "Panel"}),
    ]
    # The shared coplanar seam must stay hard. Older lists can carry a
    # fourth value after xyz. Duplicated and reversed marks are idempotent.
    flags = [(a + (4,), b + (5,)), (b, a), (b, b)]
    scene = Scene()
    skp.apply_payload(scene, {"groups": [
        {"name": "Panels", "faces": faces, "soft_edges": flags}]})
    mesh = scene.groups[0].mesh
    assert [v.position.toTuple() for v in mesh.vertices] == [a, b, c, unused, d]
    assert not mesh.vertices[3].edges
    assert [f.attrs for f in mesh.faces] == [faces[i][2] for i in (0, 1, 3)]
    assert mesh.faces[0].hole_loops == [[]]
    assert mesh.faces[1].loop == []
    assert [e.soft for e in mesh.edges] == [True, False, False, False, False]
    assert mesh.edges[2].faces == [mesh.faces[0], mesh.faces[-1]]
    assert mesh._mut_serial == 4 + 6



def test_ordered_group_reuses_first_edge_rows_and_resolves_late_cells():
    a = (-4e-5, -0., 0.)
    b = (5.1e-5, 0., 0.)
    c = (14.9e-5, 0., 0.)
    y, z = (0., 2., 0.), (0., 0., 2.)
    mesh = Mesh()
    points = [a, y, z, b, y, z, c, y, z]
    index = mesh.add_ordered_faces(points, [3] * 3, [1] * 3, [None] * 3, with_index=True)
    pairs = [(a, y), (y, a), (a, a), (y, b), (a, c), (z, c)]
    # Every pair contains a double that is not exactly representable as
    # a float32. Resolve those through the registry without rounding first.
    assert index.edge_rows(pairs) == [-1] * len(pairs)
    packed = np.asarray(pairs, np.float32)
    assert index.edge_rows(packed.tolist()) == [0, 0, -2, -1, -2, 4]
    assert index.edge_rows(packed) == [0, 0, -2, -1, -2, 4]
    scene = Scene()
    skp.apply_payload(scene, {"groups": [{"faces": [([p, y, z], [], None) for p in (a, b, c)],
                                          "soft_edges": [(b, y)]}]})
    actual = scene.groups[0].mesh
    assert [e.soft for e in actual.edges] == [False, False, False, True, False]
    assert actual.edges[0].faces == actual.faces[:2]
    assert actual.edges[3].faces == actual.faces[-1:]
