# SPDX-License-Identifier: GPL-3.0-or-later
"""Stable first-use indices over multiple OBJ batches and live projections."""
from decimal import Decimal
from math import inf, nan, nextafter
import random

import pytest
from core._native import native


def _row(mesh, pairs):
    return [mesh.uv_index(pair) for pair in pairs]


def _expect(registry, pairs):
    return [registry.setdefault((round(u, 6), round(v, 6)), len(registry)+1) for u, v in pairs]


def test_reuse_the_first_pair_after_rounding_without_changing_its_value(tmp_path):
    mesh = native.ObjMesh()
    assert _row(mesh, [(0.0078125, -0.), (.007812, 0.), (.0234375, .5)]) == [1, 1, 2]
    assert mesh.uv_index((.023438, .5)) == 2
    assert mesh.uv_index((.007813, -0.)) == 3
    path = tmp_path/"seams.obj"
    mesh.write_indexed(path, "a.mtl", [])
    rows = [row for row in path.read_text(encoding="utf8").splitlines() if row.startswith("vt ")]
    assert rows[0] == "vt 0.007812 -0.000000"
    assert len(rows) == 3


def test_rounding_cutoffs_and_ties():
    mesh = native.ObjMesh()
    seen = {}
    rnd = random.Random(2412)
    coords = [(a, -a) for a in [0., -0., 5e-7, nextafter(5e-7, inf),
              .0000015, .0000025, inf, -inf, nan, nan, 1e308, 5e-324]]
    for base, sign in [(2.**32, 1), (2.**33, -1)]:
        coords.extend((x, -x) for x in (base+sign*k*2.**-20 for k in range(36)))
    for _ in range(600):
        mid = (rnd.randint(-10**9, 10**9)+.5)/1e6
        coords.extend([(mid, .75), (nextafter(mid, inf), .75), (nextafter(mid, -inf), .75)])
    for i in range(0, len(coords), 3):
        row = coords[i:i+3]
        assert _row(mesh, row) == _expect(seen, row)
    for pair in reversed(coords):
        assert mesh.uv_index(pair) == _expect(seen, [pair])[0]


def test_protocol_switch_preserves_existing_hits_and_file_order(tmp_path):
    mesh = native.ObjMesh()
    assert _row(mesh, [(.25, .75), (nan, 1.), (.25, .75)]) == [1, 2, 1]
    assert mesh.uv_index((Decimal(".25"), Decimal(".75"))) == 1
    assert mesh.uv_index((Decimal(".5"), Decimal(".125"))) == 3
    assert _row(mesh, [(.5, .125), (nan, 1.), (.25, .75)]) == [3, 4, 1]
    path = tmp_path/"coordinates.obj"
    mesh.write_indexed(path, "a.mtl", [])
    rows = [row for row in path.read_text(encoding="utf8").splitlines() if row.startswith("vt ")]
    assert len(rows) == 4
    assert [float(x) for x in rows[2].split()[1:]] == [.5, .125]


def test_call_order_and_errors_are_preserved():
    mesh = native.ObjMesh()
    calls = []

    class Number(float):
        def __round__(self, n):
            calls.append(("round", float(self), n))
            return float(self)

    class Pair:
        def __getitem__(self, key):
            calls.append(key)
            return Number(key)

    p = Pair()
    assert mesh.uv_index(p) == 1
    assert calls == [0, ("round", 0., 6), 1, ("round", 1., 6), 0, 1]
    calls.clear()
    assert mesh.uv_index(p) == 1
    assert calls == [0, ("round", 0., 6), 1, ("round", 1., 6)]
    with pytest.raises(IndexError):
        mesh.uv_index((1.,))
    with pytest.raises(TypeError, match="round"):
        mesh.uv_index((None, 0.))


def test_failing_first_custom_reader_keeps_earlier_corners():
    mesh = native.ObjMesh()
    assert mesh.uv_index((1., 2.)) == 1
    with pytest.raises(IndexError):
        mesh.uv_index([])
    assert mesh.uv_index((3., 4.)) == 2
    assert mesh.uv_index((1., 2.)) == 1


def test_bulk_indices_and_live_values_share_one_dictionary():
    from PySide6.QtGui import QVector3D as V
    tri = [(V(0.,0.,0.), V(1.,0.,0.), V(1.,1.,0.)),
           (V(1.,1.,0.), V(0.,1.,0.), V(0.,0.,0.))]
    affine = (1.,0.,0.,.25, 0.,1.,0.,0.)
    mesh = native.ObjMesh()
    assert mesh.projected_indices(tri, V, affine=affine) == [[1, 2, 3], [3, 4, 1]]
    assert mesh.uv_index((.25, 1.)) == 4
    assert mesh.uv_index((Decimal(".25"), 1)) == 4
    assert mesh.projected_indices(tri, V, affine=affine) is None
    assert mesh.uv_index((.25, 0.)) == 1
    assert mesh.uv_index((8., 8.)) == 5


def test_rejecting_an_irregular_batch_does_not_register_earlier_pairs():
    from PySide6.QtGui import QVector3D as V
    tri = (V(0.,0.,0.), V(1.,0.,0.), V(1.,1.,0.))
    affine = (1.,0.,0.,.25, 0.,1.,0.,0.)
    mesh = native.ObjMesh()
    assert mesh.projected_indices([tri, tri[:2]], V, affine=affine) is None
    assert mesh.uv_index((90., 100.)) == 1
    with pytest.raises(TypeError):
        mesh.write("ignored.obj", "none", [], None)
