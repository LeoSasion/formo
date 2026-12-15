# SPDX-License-Identifier: GPL-3.0-or-later
"""IFC duplicate keys preserve ordered comparisons and the original spelling."""
from decimal import Decimal
from math import inf, nan
from types import SimpleNamespace
import random
import struct

import pytest
from PySide6.QtGui import QVector3D as V

from core import delivery_workflow as delivery
from core._native import native
from core.mesh import Face, Vertex


def _object(rings, name="A", cls="IfcColumn"):
    faces = []
    for coords in rings:
        face = Face([Vertex(V(*p)) for p in coords])
        face.attrs["ifc"] = {"class": cls}
        faces.append(face)
    return {"class": cls, "name": name, "faces": faces}


def _key(obj):
    rings = sorted(tuple(sorted((round(v.position.x(), 7), round(v.position.y(), 7),
                                 round(v.position.z(), 7)) for v in face.loop))
                   for face in obj["faces"])
    return obj["class"], repr(rings)


def test_signed_ties_prefixes_repeated_points_and_empty_rings():
    a = (-0., 0., -1.e-8)
    b = (0., -0., 0.)
    c = (1. / 256, -3. / 256, -0.)
    d = (1.+2.**-24, 1.+3.*2.**-24, -2.**-150)
    rings = [[a, b], [], [b], [b, a], [d, c, d], [a, b, c], [c], [d]]
    for rows in ([], [[]], rings, rings[::-1]):
        obj = _object(rows)
        assert delivery._duplicate_signature(obj) == _key(obj)
        assert native.delivery_signature(rows) == _key(obj)[1]
    assert native.delivery_signature([[a, b]]) != native.delivery_signature([[b, a]])


def test_float32_spelling_across_the_exponent_range():
    rng = random.Random(391)
    values = [1e-7, -1e-7, 1e-4, 1e16, 2**-149, 3.4028234663852886e38, -0., 0., .00390625]
    for _ in range(1900):
        raw = rng.randrange(0x7f800000) | (rng.randrange(2) << 31)
        values.append(struct.unpack("<f", raw.to_bytes(4, "little"))[0])
    rows = [[tuple(rng.choices(values, k=3)) for _ in range(rng.randrange(14))]
            for _ in range(92)]
    assert native.delivery_signature(rows) == _key(_object(rows))[1]


@pytest.mark.parametrize("x", [nan, inf, -inf])
def test_nonfinite_values_keep_python_order(x):
    rows = [[(3., 0., 0.), (x, -0., 1.), (1., 1., 0.)], [(x, 2., 1.)]]
    obj = _object(rows)
    assert native.delivery_signature(rows) is None
    assert delivery._duplicate_signature(obj) == _key(obj)


def test_swapped_axis_and_per_instance_readers(monkeypatch):
    obj = _object([[(7., 8., 2.), (9., 8., 3.)]])
    with monkeypatch.context() as patch:
        patch.setattr(V, "x", V.y)
        assert delivery._duplicate_signature(obj) == _key(obj)
    obj["faces"][0].loop[0].position.x = lambda: Decimal("7.00000005")
    assert delivery._duplicate_signature(obj) == _key(obj)


def test_live_coordinates_finish_before_class_lookup_and_repr():
    events = []

    class Num(float):
        def __round__(self, n):
            events.append(("round", n))
            return self

        def __repr__(self):
            events.append("repr")
            return "custom"

    class Provider(dict):
        def __getitem__(self, field):
            events.append(field)
            return super().__getitem__(field)

    obj = Provider(_object([[(1., 2., 3.)]]))
    obj["faces"][0].loop[0].position.x = lambda: Num(2.)
    events.clear()
    assert delivery._duplicate_signature(obj) == ("IfcColumn", "[((custom, 2.0, 3.0),)]")
    assert events == ["faces", ("round", 7), "class", "repr"]


def test_class_partition_and_last_matching_name_include_extension_objects():
    a = [(0., 1., 2.), (1., 2., 3.), (3., 2., 1.)]
    b = [(0., 0., 2.), (1., 0., 2.)]
    first, second, third = (_object([a, b], name) for name in "ABC")
    second["faces"].reverse()
    second["faces"][1].loop.reverse()
    second["faces"][0].loop[0].position.x = lambda: 0.
    other = _object([a, b], "other", "IfcBeam")
    shifted = _object([a[:2], a[2:]+b], "split")
    out = delivery.geometry_checks(SimpleNamespace(ifc_project={}),
                                   [first, other, second, shifted, third])
    assert out["duplicates"] == ["B / A", "C / B"]


def test_delivery_bounds_do_not_round_or_sort_original_world_coordinates():
    rng = random.Random(888)
    for _ in range(100):
        first = (-0., 0., 1.1e-8)
        rows = [[first, (0., -0., 2.2e-8)], [], [(0., 0., 1.7e-8)]]
        rows.extend([[(rng.uniform(-1e8, 1e8), rng.uniform(-1e8, 1e8), rng.random() * 1.e-6)
                      for _ in range(rng.randrange(1, 10))] for _ in range(rng.randrange(8))])
        obj = _object(rows)
        key, outer = native.delivery_shape(rows)
        assert key == _key(obj)[1]
        expected = delivery.bounds(obj)
        for actual, source in zip(outer, expected, strict=True):
            assert struct.pack("ddd", *actual) == struct.pack("ddd", *source)
    assert native.delivery_shape([[], []]) == ("[(), ()]", None)
    for x in (nan, inf, -inf):
        assert native.delivery_shape([[(0., 0., x)]]) is None
