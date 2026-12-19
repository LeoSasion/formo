# SPDX-License-Identifier: GPL-3.0-or-later
"""Surface maps in one Workbench reply are independent of the asset identity."""
import math

from PySide6.QtGui import QVector3D as V

from scripts import formo_workbench as wb


def test_cached_axes_are_local_to_one_snapshot_and_side(monkeypatch):
    d = wb.Document()
    try:
        calls = []
        original = wb.face_uv_axes

        def count(surface, normal):
            calls.append(surface["path"])
            return original(surface, normal)

        monkeypatch.setattr(wb, "face_uv_axes", count)
        monkeypatch.setattr(wb, "texture_asset", lambda path: (path, {"alpha": False}))
        faces = []
        for x in range(4):
            f = d.scene.mesh.add_face([V(x, 0, 0), V(x + 1, 0, 0), V(x, 1, 0)])
            f.attrs["texture"] = {"path": str(x), "sw": 2., "rot": 90.}
            f.attrs["back"] = {"texture": {"path": str(x), "sw": .5, "rot": 90.}}
            faces.append(f)
        a = d.snapshot("textures")["mesh"]["triangles"]
        assert len(calls) == 2
        assert [tri["texture"] for tri in a] == [str(i) for i in range(4)]
        assert math.isclose(a[0]["uv"][2][0], .5)
        assert math.isclose(a[0]["back"]["uv"][2][0], 2.)
        faces[0].attrs["texture"]["sw"] = 4.
        faces[1].attrs["texture"]["uvw"] = [1., 0., 0., 3., 0., 1., 0., -.25]
        b = d.snapshot("textures")["mesh"]["triangles"]
        assert math.isclose(b[0]["uv"][2][0], .25)
        assert b[1]["uv"][0] == (4., 1.25)
        assert b[2]["uv"] == a[2]["uv"]
        assert b[0]["back"]["uv"] == a[0]["back"]["uv"]
    finally:
        d.close()

def test_native_triangle_drops_only_its_invalid_side_and_preserves_rounding():
    from core._native import native, qt_hypot

    h = qt_hypot()
    q = [(0., 1.)] * 3
    uv = native.texture_triangle_dots(q, 0., 2.**-53)
    assert uv == [(0., 0.)] * 3
    assert native.texture_triangle_dots([*q[:2], (0., float("inf"))], 0., 0.) is None
    if h is not None:
        x = (1., 0., 0.)
        y = (0., 1., 0.)
        assert native.texture_triangle([y] * 3, x, 0., y, 2.**-53, h) == uv
        assert native.texture_triangle([y] * 3, x, 0., y, math.nan, h) is None
        t = native.texture_triangle([(-0., -0., -0.)] * 3, (1., 1., 1.), -0., y, 0., h)
        assert math.copysign(1., t[0][0]) == -1.
