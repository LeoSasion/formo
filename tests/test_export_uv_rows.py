# SPDX-License-Identifier: GPL-3.0-or-later
"""Corner streams use the stored point precision, with a different scale from rendering."""
import math
import random
import struct

import pytest
from PySide6.QtGui import QVector3D as V

from core import texture
from core._native import native


def _bits(pairs):
    return b"".join(struct.pack("<dd", *pair) for pair in pairs)


@pytest.mark.parametrize("angle", [0., 37.5, -120., 720.])
@pytest.mark.parametrize("size", [(10., -2.), (1e-9, -2.), (-0., 1.e-9), (math.nan, math.inf),
                                  (math.nextafter(1e-9, 1.), math.nextafter(-1e-9, -1.))])
def test_reuse_one_planar_map_with_qt_dots_and_double_scales(angle, size):
    rng = random.Random(472851)
    def point():
        return V(*(rng.uniform(-200., 200.) for _ in range(3)))

    triangles = [(V(3., 4., 5.), V(-0., 0., -0.), V(2**24+1., 3., 4.))]
    triangles += [(point(), point(), point()) for _ in range(49)]
    for normal in [V(0., 0., 1.), V(0., 0., -1.), V(.001, 0., 1.), point()]:
        got = texture._triangle_uvs(triangles, normal, *size, angle, None)
        if texture._uv_dot_mode() is None:
            assert got is None
            continue
        assert len(got) == len(triangles)
        for row, tri in zip(got, triangles, strict=True):
            assert _bits(row) == _bits(texture.planar_uv(normal, tri, *size, angle))


def test_affine_map_keeps_double_coefficients_and_only_rounds_stored_points():
    xyz = (16777217., .125, 0.)
    point = V(*xyz)
    coeff = [1., 0., 0., 0., 0., math.nextafter(1., 2.), -1., -.125]
    original = texture.affine_uv(coeff, [xyz, point])
    assert [p[0] for p in original] == [16777217., 16777216.]
    assert original[0][1] > 0.
    tri = (point, point, point)
    got, = texture._triangle_uvs([tri], None, None, None, None, coeff)
    assert _bits(got) == _bits([original[1]]*3)
    assert texture._triangle_uvs([(xyz, point, point)], None, None, None, None, coeff) is None
    assert texture._triangle_uvs([tri], None, None, None, None, coeff[:-1]) is None
    assert texture._triangle_uvs([tri], None, None, None, None, coeff+[3.]) is None
    assert texture.affine_uv(coeff+[object()], [point]) == [original[1]]
    with pytest.raises(IndexError):
        texture.affine_uv(coeff[:-1], [])


def test_singular_mapping_arguments_and_nonstandard_corners():
    p = V(1., 2., 3.)
    tri = (p, p, p)
    with pytest.raises(ValueError, match="single texture map"):
        native.texture_export_uvs([tri], V)
    with pytest.raises(ValueError, match="single texture map"):
        native.texture_export_uvs([tri], V, planar=((0.,0.,1.), None, 1., 1., "msvc"), affine=[0.]*8)
    coeff = [0.]*8
    for damaged in ((p, p), [p, p, p], (p, p, p, p), (object(), p, p)):
        assert native.texture_export_uvs([tri, damaged], V, affine=coeff) is None
    p.x = lambda: 800.
    assert native.texture_export_uvs([tri], V, affine=coeff) is None
    coeff[0] = 1.
    assert texture.affine_uv(coeff, [p])[0][0] == 800.


def test_dot_discriminator_matches_the_selected_mode():
    import numpy as np
    p, q = V(1.+2.**-23, -1., 0.), V(1.-2.**-23, 1., 0.)
    mode = texture._uv_dot_mode()
    if mode is not None:
        rows = np.array([p.toTuple(), q.toTuple()], np.float32)
        got, = native.qt_dot_rows(rows[:1], rows[1:], mode)
        assert got == V.dotProduct(p, q)
