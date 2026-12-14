# SPDX-License-Identifier: GPL-3.0-or-later
"""Unpainted small plans in a streamed document preserve the exact JSON bytes."""
import json

import numpy as np
import pytest
from PySide6.QtGui import QVector3D as V

from core._native import native
from core.group import Group
from core.lazy_mesh import plan_of
from core.mesh import DeferredMesh, Mesh
from core.scene import Scene
from formats import igz, igz_stream


def planned(*, n=0, curve=None, layer=None, material=None, painted=False):
    source = Mesh()
    a = source.add_face([V(-0., 0, 0), V(4, 0, 0), V(4, 4, 0), V(0, 4, 0)], [
        [V(.5, .5, 0), V(.5, 1., 0), V(1., 1., 0), V(1., .5, 0)]])
    if painted:
        a.attrs.update(mat="桦", color=[0., -0., 1.], layer="one")
    if n:
        for j in range(n - len(source.edges)):
            source.add_edge(V(j, 5, 0), V(j+.5, 5, 0))
        assert len(source.edges) == n
    for i, e in enumerate(source.edges):
        e.soft = bool(i % 2)
        e.hidden = bool((i // 2) % 2)
    edge = source.edges[0]
    edge.curve, edge.layer, edge.material = curve, layer, material
    src = igz._json_arrays(igz._mesh_json(source))
    dest = Mesh()
    assert DeferredMesh.defer(dest, lambda m: pytest.fail("materialized"), 1, src)
    return dest


def members(plan):
    return [plan.pos, plan.edges, plan.soft.view('u1'), plan.hidden.view('u1'),
            plan.corners, plan.ring_sizes, plan.ring_counts]


def encoded(*arrays):
    data, split = native.IgzPlanEncoder().members(*arrays)
    return data[:split], data[split:]


@pytest.mark.parametrize('n', [0, 255, 256, 257, 1019, 1020, 1021])
def test_small_mesh_boundary_and_exact_bytes(tmp_path, monkeypatch, n):
    monkeypatch.setattr(igz, '_LARGE_DOCUMENT', 0)
    scene = Scene()
    mesh = planned(n=n)
    plan = plan_of(mesh)
    scene.groups.append(Group(mesh, name='p', uid='1'*32))
    edges, faces = encoded(*members(plan))
    doc = b'{"edges":' + edges + b',"faces":' + faces + b'}'
    expected = igz._plan_json(mesh, plan)
    assert doc == json.dumps(expected, separators=(',', ':'), allow_nan=False).encode()
    calls = []
    collect = igz_stream.SaveStream.unpainted

    def record(stream, current):
        calls.append(current)
        return collect(stream, current)

    monkeypatch.setattr(igz_stream.SaveStream, 'unpainted', record)
    path = tmp_path / 'out.igz'
    igz.save_scene(scene, path)
    assert calls == ([plan] if n < 1020 else [])
    assert type(mesh) is DeferredMesh and plan_of(mesh) is plan
    reopened = Scene()
    igz.load_into(reopened, path)
    assert igz._mesh_json(reopened.groups[0].mesh) == expected


@pytest.mark.parametrize("attrs", [
    dict(curve=0), dict(layer="X"), dict(painted=True),
    dict(material={"mat": "edge", "color": [.25, .5, .25]})])
def test_keep_the_annotated_records(tmp_path, monkeypatch, attrs):
    monkeypatch.setattr(igz, '_LARGE_DOCUMENT', 0)
    scene = Scene()
    mesh = planned(**attrs)
    scene.groups.append(Group(mesh, name='test'))
    assert not igz._unpainted_plan(mesh, plan_of(mesh))
    before = igz._plan_json(mesh, plan_of(mesh))
    path = tmp_path / 'out.igz'
    igz.save_scene(scene, path)
    assert type(mesh) is DeferredMesh
    back = Scene()
    igz.load_into(back, path)
    assert igz._mesh_json(back.groups[0].mesh) == before


def test_invalid_layout_before_nonfinite_and_do_not_overwrite(tmp_path, monkeypatch):
    mesh = planned()
    plan = plan_of(mesh)
    args = members(plan)
    args[0][0, 0] = np.nan
    with pytest.raises(ValueError, match='non-finite'):
        native.IgzPlanEncoder().members(*args)
    for k, broken in [
        (0, np.zeros((10, 4), dtype='f8')), (1, np.array([[-1, 0]] * len(plan.edges), dtype='i8')),
        (2, np.zeros(0, dtype='u1')), (3, np.zeros(0, dtype='u1')),
        (4, np.full_like(plan.corners, len(plan.pos))),
        (5, np.array([2**63-1, 2**63-1, 10], dtype='i8')),
        (6, np.array([3], dtype='i8')), (6, np.array([0, 2], dtype='i8'))]:
        rows = args.copy()
        rows[k] = broken
        with pytest.raises(ValueError, match='invalid small mesh layout'):
            native.IgzPlanEncoder().members(*rows)
    scene = Scene()
    scene.groups.append(Group(mesh))
    path = tmp_path / 'original.igz'
    path.write_bytes(b'prior')
    monkeypatch.setattr(igz, '_LARGE_DOCUMENT', 0)
    with pytest.raises(igz.NonFiniteDocumentError):
        igz.save_scene(scene, path)
    assert path.read_bytes() == b'prior'
    assert not path.with_name(path.name + '.part').exists()
    assert type(mesh) is DeferredMesh


def test_no_nan_from_unreferenced_points_or_empty_rings():
    v = np.array([[0., -0., 1.], [np.nan, 1., 2.]], dtype='f8')
    empty = np.empty((0, 2), dtype='i8')
    flags = np.empty(0, dtype='u1')
    rows = [np.array(row, dtype='i8') for row in ([0], [0, 1], [2])]
    edges, faces = encoded(v, empty, flags, flags, *rows)
    assert edges == b'[]'
    assert faces == b'[{"vertices":[],"holes":[[[0.0,-0.0,1.0]]]}]'


def test_unpainted_members_need_no_per_mesh_token_buffer(monkeypatch):
    from io import BytesIO

    plan = plan_of(planned(n=257))
    text = encoded(*members(plan))
    monkeypatch.setattr(igz_stream, "_CHUNK", 101)
    monkeypatch.setattr(igz_stream.tempfile, "TemporaryFile", BytesIO)
    with igz_stream.SaveStream() as stream:
        monkeypatch.setattr(stream, "store", lambda *args: pytest.fail("extra copy"))
        writes = []
        append = stream._append

        def collect(data):
            writes.append(data)
            append(data)

        monkeypatch.setattr(stream, "_append", collect)
        for _ in range(3):
            pair = stream.unpainted(plan)
            assert b"".join(pair["faces"].chunks()) == text[1]
            assert b"".join(pair["edges"].chunks()) == text[0]
            assert all(len(chunk) <= 101 for chunk in pair["edges"].chunks())
        assert writes == [b"".join(text)] * 3
        assert stream.file.getvalue() == b"".join(text) * 3


def test_member_cache_owns_no_live_arrays_and_handles_capacity():
    plan = plan_of(planned())
    source = members(plan)
    encoder = native.IgzPlanEncoder()
    for i in [0., -0., *range(0, 4500, 7), .5, -.5, 1.e-310, 1.e307, -0., 0.]:
        plan.pos[:, 1] = np.arange(len(plan.pos), dtype='f8') * 2. + i
        plan.pos[0, 0] = i
        assert encoder.members(*source) == native.IgzPlanEncoder().members(*source)
    plan.pos[0, 1] = np.nan
    with pytest.raises(ValueError):
        encoder.members(*source)
    plan.pos[0, 1] = .625
    assert encoder.members(*source) == native.IgzPlanEncoder().members(*source)
