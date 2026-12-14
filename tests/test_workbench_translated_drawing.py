# SPDX-License-Identifier: GPL-3.0-or-later
"""An edited component and its translated, untouchable neighbors."""
import math
import struct

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core import _native, layers
from core.group import Group
from scripts import formo_workbench as wb


def _bits(rows):
    return bytes().join(struct.pack("<d", number) for row in rows for number in row)


def _instance(dx, **fields):
    matrix = QMatrix4x4()
    matrix.translate(dx, 0., 0.)
    result = Group(**fields)
    result.xform = matrix
    result.component = True
    return result


def test_shared_rows_keep_qt_precision_and_all_indices():
    drawing = _native.require().TranslatedDrawing
    a, b, c = (0., 0., 0.), (1., 2., 3.), (2., 0., 4.)
    triangles = [[a, b, c], [c, b, a], [b, b, b]]
    edges = [(a, b), (b, a), (c, c)]
    local = drawing.from_rows(triangles, edges)
    assert local.triangle_count == local.edge_count == 3
    for offset in (V(), V(2**24, -2., -0.), V(-.5, 1e14, 2**-127)):
        m = QMatrix4x4()
        m.translate(offset)
        for actual in (m, QMatrix4x4(*m.copyDataTo())):
            translated = local.at(actual.data())
            for result, source in zip(translated.points(), [triangles, edges], strict=True):
                expected = [[actual.map(V(*p)).toTuple() for p in row] for row in source]
                assert len(result) == len(expected)
                assert [_bits(row) for row in result] == [_bits(row) for row in expected]
            translated.points()[0][0].clear()
            assert translated.points()[0][0]
    m = QMatrix4x4()
    pose = m.data()
    assert local.at(pose[:15]) is None
    for i in range(16):
        wrong = list(pose)
        wrong[i] = math.inf if 12 <= i <= 14 else 2.
        assert local.at(wrong) is None
    for x in (-0., math.nan, math.inf, 1.e-200, 1.e300, 2**24 + 1):
        assert drawing.from_rows([], [(a, (float(x), 0., 0.))]) is None
    assert drawing.from_rows([], []).at(pose).points() == ([], [])


def _request(doc):
    h = object.__new__(wb.WorkbenchHandler)
    h.headers = {"X-Formo-Sync": "3", "X-Formo-Geometry": "prototypes-v1"}
    h.path = "/api/session"
    return h._versioned(doc, h._document_snapshot(doc, "s"))


def _compare(doc, expect_placed):
    run = _request(doc)
    cls = _native.require().TranslatedDrawing
    rows = run["mesh"]["triangles"]
    placed = sum(type(v) is tuple and isinstance(v[0], cls) for v in list.__iter__(rows))
    assert bool(placed) == expect_placed
    raw = wb._snapshot_json(run)
    assert wb._compact_json(run).encode() == raw
    # An override of the scene's visibility policy must be consulted for
    # each instance. Use it to compare the ordinary placed-face path.
    doc.scene.entity_visible = doc.scene.entity_visible
    try:
        expected = _request(doc)
        assert wb._compact_json(expected).encode() == raw
    finally:
        del doc.scene.entity_visible
    return raw


def test_edit_context_rechecks_paint_visibility_and_the_original_matrix():
    doc = wb.Document()
    try:
        root = _instance(0., name="source")
        mesh = root.mesh
        mesh.add_face([V(), V(2., 0., 0.), V(2., 3., 0.), V(0., 2., 0.)])
        mesh.add_edge(V(0., 9., 0.), V(4., 9., 0.))
        doc.scene.groups = [root, *[_instance(float(i), name=str(i), mesh=mesh) for i in range(80)]]
        doc.scene.groups[-1].xform.rotate(18., V(0., 0., 1.))
        doc.scene.groups[-2].xform.scale(-1., 1., 1.)
        doc.scene.groups[-3].material = {"color": [.2, .3, .4]}
        doc.scene.groups[-8].xform.map = lambda p: p + V(0., 1., 4.)
        doc.scene.groups[-4].hidden = True
        doc.scene.groups[-5].locked = True
        doc.scene.groups[-6].xform = QMatrix4x4()
        doc.scene.groups[-7].xform = QMatrix4x4(*QMatrix4x4().copyDataTo())
        doc.scene.layers.append(layers.Layer("Off", visible=False))
        doc.command({"op": "enter_group", "id": root.uid})
        assert doc.scene.mesh is not mesh
        doc.edit_preferences.update(mode="fade", fade_strength=38)
        saved = _request(doc)
        old = _compare(doc, True)
        for strength in (0, 47, 100):
            doc.edit_preferences["fade_strength"] = strength
            _compare(doc, True)
        mesh.edges[0].layer = "Off"
        mesh.edges[1].hidden = True
        mesh.edges[2].soft = True
        _compare(doc, True)
        mesh.faces[0].attrs["back"] = {"color": [.1, .4, .7]}
        _compare(doc, False)
        del mesh.faces[0].attrs["back"]
        vertex = mesh.faces[0].loop[0]
        original = vertex.position
        vertex.position = V(-0., 0., 0.)
        _compare(doc, False)
        vertex.position = original
        doc.scene.hide_similar_components = True
        _compare(doc, False)
        doc.scene.hide_similar_components = False
        doc.edit_preferences["mode"] = "hide"
        _compare(doc, False)
        assert wb._snapshot_json(saved) == old
    finally:
        doc.close()
