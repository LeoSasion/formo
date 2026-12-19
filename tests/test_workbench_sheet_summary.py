# SPDX-License-Identifier: GPL-3.0-or-later
"""Document metadata contains both formatted and unmodified measurements."""
from dataclasses import replace

import pytest

from core.composition import CotaItem, Composicion
from core.scene import Scene
from scripts.workbench_sheets import Sheets


def summary(items):
    scene = Scene()
    sheet = Composicion(name="Page")
    sheet.cotas.extend(items)
    scene.compositions.append(sheet)
    return Sheets().summary(scene, {})[0]["items"]


@pytest.mark.parametrize("unit", ("m", "mm", "cm", "in", "ft", "ft-in", "ft-in-frac", "in-frac"))
def test_labels_measures_axes_and_custom_names(unit):
    rows = []
    for i, axis in enumerate(("h", "v", None)):
        for j, text in enumerate(("", "N-02", "尺寸 <>, 复核 <>")):
            d = CotaItem(x_mm=8., y_mm=-4., dx_mm=3., dy_mm=-4., axis=axis,
                         units=unit, sep_mm=-8., scale_n=200., text=text)
            if j == 1:
                d.list_name = "Line"
            rows.append(d)
    for item, wire in zip(rows, summary(rows), strict=True):
        assert wire["kind"] == "dimension" and wire["text"] == item.text
        assert wire["label"] == (getattr(item, "list_name", "") or item.label())
        assert wire["measured"] == replace(item, text="").label()
        assert wire["origin"] == [8., -4.]
        xs, ys = zip((0, 0), (item.dx_mm, item.dy_mm), *item.line_points())
        assert wire["bounds"] == [8. + min(xs), -4. + min(ys),
                                  max(3., max(xs) - min(xs)), max(4., max(ys) - min(ys))]


def test_custom_dimension_label_keeps_its_override():
    class Custom(CotaItem):
        def label(self):
            return self.text or self.units

    row = summary([Custom(units="cm", text="manual")])[0]
    assert (row["measured"], row["label"]) == ("cm", "manual")

def test_compute_each_automatic_measurement_once(monkeypatch):
    seen = []
    original = CotaItem.auto_label

    def measure(item):
        seen.append(item)
        return original(item)

    rows = [CotaItem(text=t) for t in ("", "<> ≠ <>", "custom", "hidden")]
    rows[-1].list_name = "East"
    monkeypatch.setattr(CotaItem, "auto_label", measure)
    data = summary(rows)
    assert seen == rows
    assert data[0]["label"] == data[0]["measured"]
    assert data[1]["label"] == "{0} ≠ {0}".format(data[1]["measured"])
    assert data[2]["label"] == "custom" and data[3]["label"] == "East"

def test_dimension_bounds_keep_numeric_types_and_first_equal_value():
    from core._native import require

    bounds = require().sheet_dimension_bounds
    items = [
        CotaItem(x_mm=i, y_mm=j, dx_mm=a, dy_mm=b, sep_mm=s, axis=axis)
        for i, j in [(0, 0), (-0., -2.), (2**54, 2**54 + 9)]
        for a, b, s in [(9, -7, 0.), (-0., 0., -0.), (-4, 5, 2.), (1e-10, -1e-10, 3.)]
        for axis in ("h", "v", "aligned")
    ]
    for item in items:
        box = bounds(item.x_mm, item.y_mm, item.dx_mm, item.dy_mm, item.line_points())
        xs, ys = zip((0, 0), (item.dx_mm, item.dy_mm), *item.line_points())
        expected = (item.x_mm + min(xs), item.y_mm + min(ys),
                    max(3., max(xs) - min(xs)), max(4., max(ys) - min(ys)))
        assert repr(box) == repr(expected)
    with pytest.raises(IndexError):
        bounds(0, 0, 1, 2, ())


def test_mixed_number_types_keep_exact_wire_spelling():
    data = summary([
        CotaItem(x_mm=10, y_mm=20, dx_mm=-9, dy_mm=6, axis="h", sep_mm=-4),
        CotaItem(x_mm=10, y_mm=20, dx_mm=-3, dy_mm=4, axis="h", sep_mm=0),
        CotaItem(x_mm=10, y_mm=20, dx_mm=-12, dy_mm=6, axis="", sep_mm=0.),
    ])
    assert [repr(w["bounds"]) for w in data] == [
        "[1, 16, 9, 10]", "[7, 20, 3.0, 4.0]", "[-2, 20, 12, 6]"]
    with pytest.raises(TypeError, match="not supported between instances"):
        summary([CotaItem(axis="h", sep_mm="bad")])
    with pytest.raises(TypeError, match="abs"):
        summary([CotaItem(axis="h", dx_mm="bad")])
    with pytest.raises(AttributeError, match="replace"):
        summary([CotaItem(text=44), CotaItem(dx_mm="bad")])

def test_problem_uses_saved_name_even_if_id_missing_and_last_duplicate_wins():
    from core.composition import MarcoVista
    from core.saved_views import SavedView
    from scripts.workbench_sheets import frame_problem

    scene = Scene()
    views = [SavedView(name=name) for name in ("原图", "detail", "原图", "")]
    scene.saved_views.extend(views)
    sheet = Composicion(name="Page")
    scene.compositions.append(sheet)
    for key in ("scene:detail", "scene:原图", "scene:lost", "scene:", "std:top"):
        frame = MarcoVista(view_key=key, perspective=key in {"scene:lost", "std:top"},
                           style="vectorial")
        sheet.frames.append(frame)
    ids = {views[0]: "first", views[2]: "last", views[3]: "blank"}
    data = Sheets().summary(scene, ids)[0]["items"]
    assert [(row["source"], row["problem"]) for row in data] == [
        (None, None), ("last", None), (None, "missing_scene"),
        ("blank", None), (None, "raster")]
    assert [row["problem"] for row in data] == [
        frame_problem(frame, scene) for frame in sheet.frames]


def test_each_summary_refreshes_source_names():
    from core.composition import MarcoVista
    from core.saved_views import SavedView

    scene = Scene()
    sheet = Composicion(name="Page")
    scene.compositions.append(sheet)
    sheet.frames.append(MarcoVista(view_key="scene:Roof", style="vectorial", perspective=False))
    view = SavedView(name="Roof")
    scene.saved_views.append(view)
    pages = Sheets()
    assert pages.summary(scene, {})[0]["items"][0]["problem"] is None
    view.name = "Plan"
    assert pages.summary(scene, {})[0]["items"][0]["problem"] == "missing_scene"
