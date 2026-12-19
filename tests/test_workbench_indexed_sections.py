# SPDX-License-Identifier: GPL-3.0-or-later
"""Clipping should preserve immutable placements until their geometry changes."""
import json

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core import _native
from core.group import Group
from core.section import SectionBox, SectionPlane
from formats import igz
from scripts import formo_workbench as wb
from scripts.workbench_annotations import clip


def _plane(doc, x):
    plane = SectionPlane(V(x, 0., 0.), V(1., 0., 0.), active=True, uid=900)
    plane.fill = {"pattern": "none"}
    doc.scene.section_planes.append(plane)
    return plane


def _tile(i):
    group = Group(name=f'共享 "{i}"', uid=f"unit-{i}")
    igz._load_mesh(group.mesh, {"faces": [{"vertices": [
        [i, -0., 0.], [i+1, 0., 0.], [i+1, 1., 0.], [i, 1., 0.]]}]})
    return group


def _request(doc):
    handler = object.__new__(wb.WorkbenchHandler)
    handler.headers = {"X-Formo-Sync": "3", "X-Formo-Geometry": "prototypes-v1"}
    handler.path = "/api/session"
    result = handler._versioned(doc, handler._document_snapshot(doc, "s"))
    public = handler._versioned(doc, doc.snapshot("s", prototypes=True))
    assert type(public["mesh"]["triangles"]) is type(public["mesh"]["edges"]) is list
    for key in ("triangles", "edges"):
        assert len(result["mesh"][key]) == len(public["mesh"][key])
    assert wb._snapshot_json(result) == wb._compact_json(public).encode()
    return result


def _owners(rows):
    return [row[1] for row in list.__iter__(rows) if type(row) is tuple]


def test_complete_omitted_and_partial_placements_leave_group_sizes_uncut():
    if _native.qt_hypot() is None:
        pytest.skip("display indices need a calibrated platform formula")
    doc = wb.Document()
    try:
        # Keep the response above the batched JSON threshold even when
        # almost every placement is clipped away.
        groups = [_tile(i) for i in range(256)]
        doc.scene.groups = groups
        plane = _plane(doc, 2.5)
        original = _request(doc)
        before = wb._snapshot_json(original)
        mesh = original["mesh"]
        for key in ("triangles", "edges"):
            assert _owners(mesh[key]) == ["unit-0", "unit-1"]
        assert doc.group_sizes == {g.uid: (2, 4) for g in groups}
        assert any(row.get("caps") for row in json.loads(before)["mesh"]["edges"])
        plane.point = V(-1., 0., 0.)
        discarded = _request(doc)
        assert not discarded["mesh"]["triangles"] and not discarded["mesh"]["edges"]
        plane.point = V(300., 0., 0.)
        visible = _request(doc)
        assert _owners(visible["mesh"]["edges"]) == [g.uid for g in groups]
        assert wb._snapshot_json(original) == before
        assert wb._compact_json({"current": original}).encode() == b'{"current":' + before + b'}'
        assert wb._snapshot_json(original) == before
    finally:
        doc.close()


def _translated(x=0.):
    m = QMatrix4x4()
    m.translate(x, 0., 0.)
    a, b, c = (0., 0., 0.), (1., 0., 0.), (0., 1., 0.)
    return _native.require().TranslatedDrawing.from_rows([[a, b, c]], [[a, b]]).at(m.data())


def _regular(lines, entries):
    rows = wb._DrawingRows(lines)
    for item in entries:
        if type(item) is tuple:
            drawing = item[0]
            rows.placement(item, drawing.edge_count if lines else drawing.triangle_count)
        else:
            rows.append(item)
    return rows


@pytest.mark.parametrize("box", [False, True])
def test_mixed_textured_patches_refer_to_logical_source_and_physical_destination(box):
    doc = wb.Document()
    try:
        s = doc.scene
        _plane(doc, .5)
        if box:
            volume = SectionBox(V(-10., -2., -1.), V(2., 1.5, 1.), uid=901)
            volume.fill = {"pattern": "none"}
            s.section_boxes.append(volume)
        styles = ({"color": [1, 2, 3, 255], "object": None}, {"object": None})
        a = _translated(-2.), "untouched", styles
        b = _translated(1.), "out", styles
        c = _translated(), "split", styles
        tex = {"points": [[-1., 0., -0.], [1., 0., 0.], [-1., 1., 0.]],
               "uv": [[0., 0.], [4., 0.], [0., 3.]], "object": "p",
               "back": {"uv": [[0., 1.], [3., 4.], [2., 7.]]}}
        line = {"points": [[0., 0., -0.], [1., 0., 0.]], "id": "e", "caps": [False, True]}
        keep = {"points": [[-2., 0., 0.], [-1., 0., 0.], [-1., 1., 0.]], "object": "q"}
        triangles = [a, b, c, tex, keep, a, tex]
        edges = [a, c, b, line, a, line]
        regular = [list(_regular(i, rows)) for i, rows in enumerate([triangles, edges])]
        expected = clip(s, *regular)
        inputs = _regular(False, triangles), _regular(True, edges)
        actual = clip(s, *inputs)
        assert _owners(inputs[0]) == ["untouched", "out", "split", "untouched"]
        for rows in actual:
            assert _owners(rows) == ["untouched", "untouched"]
            # Each retained run has one primitive. A zero count correction
            # still requires expansion when a nested response is encoded.
            assert rows.extra == 0
        assert wb._compact_json(actual) == wb._compact_json(expected)
        assert any(row is keep for row in actual[0])
        assert all(row is not line for row in actual[1])
        assert any(row.get("caps") == [True, False] for row in actual[1])
        assert tex["uv"][1] == [4., 0.] and tex["back"]["uv"][1] == [3., 4.]
        assert all(row["back"] is not tex["back"] for row in actual[0] if row.get("object") == "p")
    finally:
        doc.close()


def test_invalid_internal_drawings_and_empty_source_are_checked():
    native = _native.require()
    eq = [[1., 0., 0., 0.]]
    empty = native.TranslatedDrawing.from_rows([], [])
    with pytest.raises(ValueError, match="invalid section placement"):
        native.workbench_section_strokes([(empty, None, ())], eq)
    with pytest.raises(ValueError, match="expected a workbench drawing"):
        native.workbench_section_surfaces([(None, None, ())], eq)
    with pytest.raises(KeyError, match="points"):
        native.workbench_section_surfaces([{}], eq)
    with pytest.raises(ValueError, match="cutting plane"):
        native.workbench_section_surfaces([], [])
    array, (rows, extra, (patches, positions), origins), chords = native.workbench_section_surfaces([], eq)
    assert array.shape == patches.shape == (0, 3, 3)
    assert rows == origins == [] and extra is None and positions.size == 0
    assert len(chords) == 1 and chords[0][0].shape == (0, 2, 3)
