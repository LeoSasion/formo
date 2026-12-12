# SPDX-License-Identifier: GPL-3.0-or-later
"""Candidate order and visible ownership during edits in the open mesh."""
import numpy as np
from PySide6.QtGui import QVector3D as V

from core import topology
from core.layers import Layer
from core.mesh import Mesh
from scripts.formo_workbench import Document


def test_partial_candidates_match_original_predicate_across_blocks():
    rng = np.random.default_rng(1212)
    n = 1089
    lo = rng.integers(-6, 6, size=(n, 3)).astype(float)
    hi = lo + rng.random((n, 3)) * 3
    areas = rng.integers(1, 8, size=n).astype(float)
    normals = np.array([[0., 0., 1.], [0., 0., -1.], [0., 1., 0.]])[np.arange(n) % 3]
    pad = topology._BOX_PAD
    lo[0], hi[0], areas[0] = 0., 1., 1.
    for j in (1, 2, 3):
        lo[j], hi[j], areas[j] = 1. + pad, 2., 2.
    normals[2] = (0., 0., .999)
    lo[3, 0] = np.nextafter(1. + pad, np.inf)
    rows = list(topology._partial_partners(normals, areas, lo, hi))
    assert [i for i, _ in rows] == sorted(set(i for i, _ in rows))
    actual = dict(rows)
    for i in range(n):
        expected = np.flatnonzero((np.abs(normals @ normals[i]) > .999)
                                  & (areas > areas[i])
                                  & (lo <= hi[i] + pad).all(axis=1)
                                  & (hi >= lo[i] - pad).all(axis=1))
        assert list(actual.get(i, ())) == list(expected)


def test_footprint_first_owner_holes_and_miss():
    def square(x, y, size):
        return [V(x, y, 0), V(x + size, y, 0), V(x + size, y + size, 0), V(x, y + size, 0)]

    old = Mesh()
    old.add_face(square(0, 0, 10), [square(2, 2, 4)])
    old.add_face(square(0, 0, 12)[::-1])
    footprint = topology.winding_footprint(old)
    new = Mesh()
    first, second, miss = [new.add_face(square(x, x, 1)) for x in (.25, 3, 14)]
    matches = topology._footprint_matches(footprint, new.faces, {f: f.normal() for f in new.faces})
    assert matches[first].z() == 1
    assert matches[second].z() == -1
    assert miss not in matches


def test_snapshot_shared_edge_uses_first_editable_owner_after_layer_changes():
    doc = Document()
    mesh = doc.scene.mesh
    a, b, c, d = V(), V(1, 0, 0), V(1, 1, 0), V(0, 1, 0)
    first = mesh.add_face([a, b, c])
    second = mesh.add_face([a, c, d])
    layer = Layer("First", locked=True)
    doc.scene.layers.append(layer)
    first.attrs["layer"] = layer.name

    def check(owner, n):
        snapshot = doc.snapshot("test")
        data = snapshot["mesh"]
        assert len(data["triangles"]) == n
        edge = next(e for e in data["edges"] if set(e["points"]) == {a.toTuple(), c.toTuple()})
        assert edge["object"] == doc.face_ids.get(owner)
        return snapshot

    check(second, 2)
    layer.visible = False
    check(second, 1)
    second.attrs["hidden"] = True
    check(None, 0)
    layer.visible, layer.locked = True, False
    check(first, 1)
