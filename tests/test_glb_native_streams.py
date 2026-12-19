# SPDX-License-Identifier: GPL-3.0-or-later
"""GLB attributes preserve independently indexed seams and the first exact values."""
import math
import struct

import pytest
from PySide6.QtGui import QVector3D as V

from core._native import native
from formats.gltf import _corner_batches


def reference(rows, textured):
    def yup(v):
        return v.x(), v.z(), -v.y()

    first, unique = {}, []
    indices = []
    for pos, uv, normal in rows:
        p, n = yup(pos), yup(normal)
        key = (tuple(round(c, 6) for c in p), tuple(round(c, 4) for c in n),
               tuple(round(c, 6) for c in uv) if textured else ())
        if key not in first:
            first[key] = len(unique)
            unique.append((p, n, uv))
        indices.append(first[key])
    xyz, normals, uvs = zip(*unique)
    return (b"".join(struct.pack("<3f", *p) for p in xyz),
            b"".join(struct.pack("<3f", *n) for n in normals),
            b"".join(struct.pack("<2f", u, 1. - v) for u, v in uvs) if textured else b"",
            struct.pack(f"<{len(indices)}I", *indices),
            [min(a) for a in zip(*xyz)], [max(a) for a in zip(*xyz)])


@pytest.mark.parametrize("textured", [True, False])
def test_first_occurrence_spans_blocks_and_keeps_uv_seams(textured):
    n = V(0, 0, 1)
    a = (V(-0., 0., 3.), (.0000005, 1 + 2**-24), n)
    b = (V(0., -0., 3.), (math.nextafter(.0000005, math.inf), 1.), n)
    c = (V(1.e-8, 0., 3.), (0., 1.), n)
    d = (V(1., 2., 1.), (.0000025, .75), -n)
    e = (d[0], d[1], n)
    f = (d[0], (.000002, .75), n)
    tris = [(n, [a, b, c])] * 4096 + [(n, [b, d, e]), (n, [a, c, f])]
    blocks = list(_corner_batches(tris, textured))
    assert list(map(len, blocks)) == [3 * 4096, 6]
    expected = reference([a, b, c] * 4096 + [b, d, e, a, c, f], textured)
    actual = native.gltf_primitive(iter(blocks), textured)
    assert actual[:4] == expected[:4]
    for got, want in zip(actual[4:], expected[4:], strict=True):
        assert struct.pack("<3f", *got) == struct.pack("<3f", *want)


def test_primitive_checks_each_batch_and_preserves_first_error():
    assert native.gltf_primitive([[]], False) is None
    row = ((0., 0., 0.), (0., 0., 1.), None)
    with pytest.raises(ValueError, match="complete GLB triangles"):
        native.gltf_primitive([[row]], False)
    with pytest.raises(ValueError, match="texture coordinates"):
        native.gltf_primitive([[row] * 3], True)
    with pytest.raises(ValueError, match="texture coordinates"):
        native.gltf_primitive([[(*row[:2], (0., 1.))] * 3], False)

    def broken():
        yield [(*row[:2], (0., 1.e50))] * 3
        raise AssertionError("must stop at the first overflow")

    with pytest.raises(OverflowError, match="float too large to pack with f format"):
        native.gltf_primitive(broken(), True)
