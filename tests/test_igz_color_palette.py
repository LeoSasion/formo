# SPDX-License-Identifier: GPL-3.0-or-later
"""Palette shortcuts must agree with the IGZ compact sorted JSON key."""
import json
from types import SimpleNamespace

import numpy as np
import pytest
from PySide6.QtGui import QVector3D as V

from core.mesh import Mesh
from core.scene import Scene
from formats import igz


def _mesh(attrs):
    m = Mesh()
    for i, a in enumerate(attrs):
        face = m.add_face([V(i, 0, 0), V(i+1, 0, 0), V(i, 1, 0)])
        face.attrs = a
    return m


def _reference(attrs):
    table, ids, ranks = [], [], {}
    for raw in attrs:
        item = igz._face_attrs_json(SimpleNamespace(attrs=raw))
        if not item:
            ids.append(-1)
            continue
        key = json.dumps(item, sort_keys=True, separators=(',', ':'))
        if key not in ranks:
            ranks[key] = len(table)
            table.append(item)
        ids.append(ranks[key])
    return json.dumps(table), ids


def _encoded(mesh):
    sink = {}
    meta = igz._pack_geometry(mesh, sink)
    blob = sink[meta["member"]]
    dtype, shape, offset = meta["arrays"]["face_attr"]
    ids = np.frombuffer(blob, dtype=np.dtype(dtype), count=shape[0], offset=offset)
    return json.dumps(meta.get("face_attrs", [])), ids.tolist()


def test_alternating_materials_use_the_exact_sorted_key_once(monkeypatch):
    attrs = [dict(mat=f"楼层{i%11}", color=[(i%11)/11, float('.125'), -0.]) for i in range(555)]
    m = _mesh(attrs)
    old = igz._attrs_key
    calls = []

    def measure(a):
        calls.append(a)
        return old(a)

    monkeypatch.setattr(igz, "_attrs_key", measure)
    assert _encoded(m) == _reference(attrs)
    assert len(calls) == 11
    m.faces[-1].attrs["color"][1] = 1.0
    assert _encoded(m) == _reference(attrs)
    assert len(calls) == 23


def test_preserves_numeric_kinds_and_first_use_among_complex_recipes():
    attrs = []
    for i, r in enumerate([0., -0., 0, False, 1., 1, True, 1e-150, 1e-260, 1e+35]):
        color = (r, 0., 1.)
        attrs += [
            {"color": color, "mat": "A", "ignored": i},
            {"mat": "B", "color": color},
            {"mat": "A", "color": list(color)}, {},
            {"mat": "A", "color": color, "layer": ""},
            {"color": color, "mat": "A", "texture": {"x": 1, "y": 2}},
            {"color": color, "mat": "A", "texture": {"y": 2, "x": 1}},
            {"mat": "A", "color": color, "hidden": True},
            {"mat": "A", "color": color, "back": True},
            {"mat": "A", "color": (*color, 1.)},
        ]
    assert _encoded(_mesh(attrs)) == _reference(attrs)


def test_large_palette_and_revisiting_early_and_late_recipes():
    attrs = [dict(mat='M', color=(i/7000., .125, .5)) for i in range(4117)]
    attrs.extend(attrs[i].copy() for i in (4102, 10, 0, 4095, 4096, 4102))
    assert _encoded(_mesh(attrs)) == _reference(attrs)


@pytest.mark.parametrize("bad", [float('nan'), float('inf'), -float('inf')])
def test_bad_palette_member_preserves_original(tmp_path, monkeypatch, bad):
    scene = Scene()
    for i in range(4):
        f = scene.mesh.add_face([V(i, 0, 0), V(i+1, 0, 0), V(i, 1, 0)])
        f.attrs = dict(color=[bad if i%2 else .5, .5, .5], mat="M")
    path = tmp_path / 'out.igz'
    path.write_bytes(b'previous')
    monkeypatch.setattr(igz, '_BULK_MIN', 1)
    monkeypatch.setattr(igz, '_LARGE_DOCUMENT', 0)
    with pytest.raises(igz.NonFiniteDocumentError):
        igz.save_scene(scene, path)
    assert path.read_bytes() == b'previous'


def test_original_objects_are_numbered_by_identity_only():
    from core._native import native

    class Equal:
        def __hash__(self):
            raise AssertionError("No hashing Python objects")

        def __eq__(self, other):
            raise AssertionError("No object comparison")

    a, b, c, d = Equal(), Equal(), [], []
    for items in ([], [a], [b, c, b, d, a, a, b, c, d] * 3000):
        ids = np.fromiter(map(id, items), dtype=np.uint64, count=len(items))
        ref = native.first_use_indices(ids.view(np.int64), None)
        out = native.first_use_objects(items)
        assert all(a.dtype == b.dtype and np.array_equal(a, b)
                   for a, b in zip(ref, out, strict=True))


def _deferred_with_attrs(ids, raw):
    from core.mesh import DeferredMesh

    m = _mesh([{} for _ in ids])
    if not len(ids):
        m.add_edge(V(), V(1, 0, 0))
    src = igz._json_arrays(igz._mesh_json(m))
    src["meta"]["face_attrs"] = raw
    src["face_attr"] = ids
    dest = Mesh()
    assert DeferredMesh.defer(dest, lambda m: pytest.fail("materialized"), len(ids), src)
    return dest


@pytest.mark.parametrize("count", [0, 1, 6, 16, 257, 801])
@pytest.mark.parametrize("dtype", ["i4", "i8"])
def test_plan_attr_table_uses_first_canonical_entry_without_sorting(count, dtype):
    from core.lazy_mesh import plan_of

    raw = [
        {"color": [.2, -0., .5], "mat": "黄"},
        {"mat": "yellow", "hidden": True},
        {"mat": "黄", "layer": "", "color": [.2, -0., .5]},
        {"mat": "", "ignore": "drop"},
        {"mat": "黄", "color": [.2, 0., .5]},
        {"back": {"mat": "mirror"}, "opacity": 0.},
        {"color": [True, 0, 1.]},
    ]
    idx = np.resize(np.array([4, 4, 2, -1, 1, -8, 0, 3, 0, 5, 4, -1, 6], dtype=dtype), count)
    ids = np.repeat(idx, 2)[::2]
    m = _deferred_with_attrs(ids, raw)
    plan = plan_of(m)
    before = json.dumps(raw)
    attrs = [igz._face_attrs_from_json(raw[i]) or {} if i >= 0 else {} for i in idx]
    sink = {}
    meta = igz._pack_plan(m, plan, sink)
    dtype, shape, offset = meta["arrays"]["face_attr"]
    assert shape == [count] and np.dtype(dtype) == np.dtype("i4")
    out = np.frombuffer(sink[meta["member"]], dtype=dtype, count=count, offset=offset)
    assert (json.dumps(meta.get("face_attrs", [])), out.tolist()) == _reference(attrs)
    assert json.dumps(raw) == before
    assert np.array_equal(idx, ids)
    assert plan_of(m) is plan


@pytest.mark.parametrize("broken", [3, 20, np.iinfo("i8").max])
def test_plan_attr_index_outside_original_table_still_fails(tmp_path, monkeypatch, broken):
    ids = np.array([-1, 0, broken, 1] * 16, dtype="i8")
    scene = Scene()
    from core.group import Group

    scene.groups.append(Group(_deferred_with_attrs(ids, [{}, {"mat": "ok"}])))
    path = tmp_path / "prior.igz"
    path.write_bytes(b"original")
    monkeypatch.setattr(igz, "_BULK_MIN", 1)
    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
    with pytest.raises(IndexError):
        igz.save_scene(scene, path)
    assert path.read_bytes() == b"original"
    assert not path.with_name(path.name + ".part").exists()
