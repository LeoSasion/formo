# SPDX-License-Identifier: GPL-3.0-or-later
"""Batched export preserves per-face material order and exact corner identities."""

import pytest
from PySide6.QtGui import QVector3D

from core import _native, orient
from core.mesh import Face, Vertex
from formats.meshexport import export_triangles, painted_triangles


def ring(*coords):
    return [Vertex(QVector3D(*point)) for point in coords]


def corner_ids(tris):
    return [tuple(map(id, tri)) for tri in tris]


@pytest.mark.parametrize("qt", [False, True])
def test_batched_export_preserves_holes_repeats_and_providers(monkeypatch, qt):
    if qt:
        monkeypatch.setattr(_native, "_hypot", None)
    else:
        _native.qt_hypot()
    outer = ring((0, 0, 0), (0, 4, 0), (6, 4, 0), (6, 0, 0))
    hole = ring((1, 1, 0), (3, 1, 0), (3, 3, 0), (1, 3, 0))
    a, b = Face(outer, [hole]), Face(list(reversed(outer)), [list(reversed(hole))])

    class Other(Face):
        def triangulate(self):
            return [[v.position for v in reversed(self.loop[:3])]]

    faces = [a, b, Other(outer), Face(ring((0, 0, 0), (1, 0, 0), (2, 1.998e-9, 0))),
             Face(ring((0, 0, 0), (1, 0, 0), (2, 2.002e-9, 0))), a,
             Face(ring((0, 0, 0), (2, 0, 0), (1, 1, 0.04), (2, 2, 0), (0, 2, 0)))]
    pairs = [(f, {"mat": str(i)}) for i, f in enumerate(faces)]
    expected = [corner_ids(export_triangles(f)) for f in faces]
    rows = list(painted_triangles(iter(pairs)))
    assert [(f, attrs) for f, attrs, _ in rows] == pairs
    assert [corner_ids(tris) for _, _, tris in rows] == expected
    assert list(painted_triangles([])) == []


def test_many_painted_faces_and_two_sides_share_splits(monkeypatch):
    from formats.meshexport import SmoothNormals, _add_faces

    points = ring((0, 0, 0), (0, 4, 0), (6, 4, 0), (6, 0, 0))
    faces = [Face(points) for _ in range(4101)]
    for face in faces:
        face.attrs.update(color=(1, 0, 0), back={"color": (0, 1, 0)})
    calls = []
    native = orient.triangulate_face_indices

    def count(shapes, **options):
        calls.append(len(shapes))
        return native(shapes, **options)

    monkeypatch.setattr(orient, "triangulate_face_indices", count)
    materials, prims = {}, {}
    _add_faces(((f, f.attrs) for f in faces), materials, prims, SmoothNormals())
    assert calls == [4096, 5]
    front, back = prims.values()
    assert len(front) == len(back) == 2 * len(faces)
    for (n, a), (m, b) in zip(front, back, strict=True):
        assert n == -m
        assert all(p is q and u == v and x == -y
                   for (p, u, x), (q, v, y) in zip(a, reversed(b), strict=True))


@pytest.mark.parametrize("qt", [True, False])
def test_shading_reuses_exact_projection_normals_for_outer_loops(monkeypatch, qt):
    import random
    import struct
    from formats.meshexport import SmoothNormals

    if qt:
        monkeypatch.setattr(_native, "_hypot", None)
    else:
        if _native.qt_hypot() is None:
            pytest.skip("Qt supplies the projection on this build")
    rand = random.Random(421797)
    block = []
    for i in range(127):
        q = 10.0 ** ((i % 15) - 8)
        coords = [[q * rand.uniform(-3, 3) for _ in range(3)] for _ in range(3 + i % 8)]
        block.append(Face(ring(*coords)))
    block.append(Face(ring((0, 0, 0), (1, 0, 0), (2, 0, 0))))
    block.append(Face(ring((0, 0, 0), (4, 0, 1), (4, 4, 1), (0, 4, 0)),
                      [ring((1, 1, .25), (2, 1, .5), (1, 2, .25))]))
    flat = Face.normal

    def packed(v):
        return struct.pack("=3f", *v.toTuple())

    expected = [packed(flat(f)) for f in block]
    calls = []

    def record(f):
        calls.append(f)
        return flat(f)

    monkeypatch.setattr(Face, "normal", record)
    smoother = SmoothNormals()
    entries = ((f, f.attrs) for f in block)
    assert [packed(smoother.flat(f)) for f, _, _ in painted_triangles(entries, smoother)] == expected
    assert len(calls) == (len(block) if qt else 0)


def test_native_shading_checks_output_before_writing():
    import numpy as np

    xyz = np.eye(3, dtype=np.float32)
    invoke = _native.native.triangulate_faces
    for output in (xyz, np.empty((1, 4), dtype=np.float32),
                   np.zeros((1, 6), dtype=np.float32)[:, ::2]):
        with pytest.raises(ValueError):
            invoke(xyz, [0, 3], [0, 1], True, "msvc", probes=False, normals=output)
    readonly = np.empty((1, 3), dtype=np.float32)
    readonly.setflags(write=False)
    with pytest.raises(ValueError):
        invoke(xyz, [0, 3], [0, 1], True, "msvc", probes=False, normals=readonly)
    with pytest.raises(ValueError):
        invoke(xyz, [0, 3], [0, 1], True, "msvc", probes=False, normals=xyz[:1])
    with pytest.raises(ValueError):
        invoke(xyz, [0, 3], [0, 1], True, "msvc", probes=True, normals=readonly.copy())
    with pytest.raises(ValueError):
        invoke(xyz, [0, 3], [0, 1], True, None, np.eye(3, 2),
               probes=False, normals=readonly.copy())


def test_obj_tuple_batches_match_packed_input_and_cross_block_seams(tmp_path):
    import numpy as np

    from core._native import native

    rows = native.ObjMesh()
    arrays = native.ObjMesh()
    for x in [-0., 0., 1.125, 1.125000125, -5e-7, 1e11, float("nan")]:
        pos = [(x, 0., -1.), (0., 1., 1.), (1., 1., 1.)] * 2
        norms = [(0., 0., 1.)] * 3 + [(5.00001e-6, -0., .9)] * 3
        texture = [0, 0, 0, 1, 2, 3]
        materials = [0, 1]
        rows.add_corners(pos, norms, texture, materials)
        arrays.add_triangles(np.asarray(pos, dtype="f"), np.asarray(norms, dtype="f"),
                             texture, materials)
    for args in ((pos[:-1], norms, texture, materials),
                 (pos, norms[:-1], texture, materials),
                 (pos, norms, texture, materials[:-1])):
        with pytest.raises(ValueError, match="Invalid OBJ triangle arrays"):
            rows.add_corners(*args)
    a, b = tmp_path / "rows.obj", tmp_path / "arrays.obj"
    for mesh, path in [(rows, a), (arrays, b)]:
        mesh.write(path, "m.mtl", ["玫瑰", "Green"], [(0., 1.), (1., 0.), (1., 1.)])
    assert a.read_bytes() == b.read_bytes()
    text = a.read_text(encoding="utf-8")
    assert text.count("\nf ") == 14 and text.count("\nusemtl ") == 2
    assert text.count("\nv nan ") == 2
    assert "v -0.000000 0.000000 -1.000000\n" in text
    assert "f 1//1 2//1 3//1" in text and "f 1/1/2 2/2/2 3/3/2" in text
