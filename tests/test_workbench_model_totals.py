# SPDX-License-Identifier: GPL-3.0-or-later
"""Model information counts each placement and each ordered paint contribution."""
import csv
from io import StringIO

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core import _native, bim
from core.group import Group
from core.mesh import Mesh
from core.model_info import collect_stats, material_rows, materials_csv
from core.scene import Scene
from scripts import workbench_model_info as info
from tests.test_formo_model_api import apply, document  # noqa: F401


def quad(mesh, z=0):
    return mesh.add_face([V(x, y, z) for x, y in ((0, 0), (4, 0), (4, 4), (0, 4))])


def test_reduction_counts_placements_and_preserves_every_float_addition():
    totals = _native.require().model_totals
    geometry, counts, areas = totals([[0, 0, 3], [4, 4, 4, 2, 5]],
                                     [[0], [0, 0, 1]], [[1e16], [1., 1., .5]], [0, 1, 1])
    assert list(geometry) == [8, 8, 7, 11]
    assert counts == [5, 2] and areas == [1e16, 1.]
    top = (1 << 63) - 1
    assert totals([[0, 0, top, 4], [-1]], [[], []], [[], []], [0])[0][-1] == top
    for args in [
        ([[0, 0, top, 5]], [[]], [[]], [0]),
        ([[0, 0, top]], [[]], [[]], [0, 0]),
        ([[0, 0, 3]], [[1]], [[1.]], [0]),
        ([[0, 0, 3]], [[0]], [[]], [0]),
        ([[0, 0, 3]], [[0]], [[0.]], [-1]),
    ]:
        with pytest.raises(ValueError, match="Invalid model information rows"):
            totals(*args)


def test_material_order_inherited_texture_holes_and_flattened_zero_area():
    scene, mesh = Scene(), Mesh()
    face = quad(mesh)
    mesh.add_hole(face, [V(x, y, 0) for x, y in ((1, 1), (1, 2), (2, 2), (2, 1))])
    quad(mesh, 1).attrs.update({"mat": "蓝", "color": [0., .5, 1.]})
    parent = Group(name="parent")
    parent.material = {"mat": "瓦,甲", "texture": {"path": "tile.png"}}
    entries = []
    for i, sx in enumerate([1., -1., 2., 0.]):
        child = Group(mesh, name=str(i))
        child.xform = QMatrix4x4()
        child.xform.scale(sx, 1., 1.)
        if i == 2:
            child.material = {"mat": "瓦,乙", "color": (.1, .3, .5)}
        if i == 3:
            child.material = {"mat": "扁平", "color": (.4, .3, .5)}
        entries.append(child)
    parent.adopt(entries)
    scene.groups.append(parent)
    scene.loose_mesh.add_edge(V(22, 23, 24), V(22, 23, 25))
    report = collect_stats(scene)
    assert (report["group_faces"], report["tri_count"], report["loose_edges"]) == (8, 16, 1)
    assert report["bbox"]["max_z"] == 25
    rows = material_rows(report)
    assert [(r["label"], r["faces"], r["area"]) for r in rows] == [
        ("蓝", 4, 64.), ("瓦,甲", 2, 30.), ("瓦,乙", 1, 30.), ("扁平", 1, 0.)]
    table = list(csv.reader(StringIO(materials_csv(report))))
    assert table[2] == ["瓦,甲", "2", "30.0000"]
    assert info.snapshot(scene)["materials_csv"] == materials_csv(report)
    assert not ({"location", "location_anchored", "materials_csv"} & set(info.snapshot(scene, for_mcp=True)))


def test_summary_uses_qt_positions_not_translated_double_or_rotated_local_box():
    mesh, scene = Mesh(), Scene()
    mesh.add_face([V(0, 0, 0), V(1, 0, 0), V(0, 4, 0)])
    group = Group(mesh)
    group.xform = m = QMatrix4x4()
    scene.groups.append(group)
    m.translate(2**24, 2., 1.)
    box = collect_stats(scene)["bbox"]
    assert box["width"] == 0.0 and box["max_x"] == 2**24
    for degrees in [13., 43., 90., 180., 270.]:
        m.setToIdentity()
        m.translate(-100., 0., 0.)
        m.rotate(degrees, 0., 0., 1.)
        m.scale(-2., .5, 1.)
        box = collect_stats(scene)["bbox"]
        positions = [m.map(v.position).toTuple() for v in mesh.vertices]
        for axis, values in zip("xyz", zip(*positions), strict=True):
            assert (box["min_" + axis], box["max_" + axis]) == (min(values), max(values))


def test_stats_invalidate_on_edit_and_undo_with_shared_prototype(document):
    doc = document
    base = {"ref": "base"}
    steps = [{"op": "cylinder", "radius": 500, "height": 3000, "segments": 128, "as": "base"},
             {"op": "make_component", "target": base},
             {"op": "place_instances", "target": base, "grid": {
                 "origin": [2000, 0, 0], "counts": [10, 10, 1], "spacing": [2000, 2000, 0]}},
             {"op": "define_material", "name": "灰", "rgb": [111, 111, 111]},
             {"op": "edit_objects", "targets": {"filter": {"layer": "Layer 0"}, "expected": 101},
              "edit": {"op": "paint", "material": "灰"}}]
    made = apply(doc, steps)
    assert made["ok"], made.get("error")
    state = doc.revision, doc.history.state
    result = info.snapshot(doc.scene)
    assert result["geometry"]["instances"] == 101 and result["geometry"]["total_faces"] == 13130
    row, = result["materials"]
    assert row["label"] == "灰" and row["faces"] == 13130
    assert (doc.revision, doc.history.state) == state
    uid = made["events"][0]["changes"]["created"][-1]
    assert apply(doc, [{"op": "translate", "target": {"id": uid}, "delta": [5000, 0, 0]}])["ok"]
    moved = info.snapshot(doc.scene)
    assert moved["geometry"]["bbox"]["width"] == result["geometry"]["bbox"]["width"] + 5
    assert moved["materials_csv"] == result["materials_csv"]
    assert doc.history.undo() and info.snapshot(doc.scene) == result
    assert doc.history.redo() and info.snapshot(doc.scene) == moved


def test_untagged_sibling_does_not_hide_ifc_after_live_change():
    scene, mesh = Scene(), Mesh()
    face = quad(mesh)
    scene.groups.extend([Group(mesh), Group(mesh)])
    assert not info.snapshot(scene)["bim"]
    bim.tag_faces([face], "IfcSlab", "重用", obj_id=5)
    assert [b["area"] for b in info.snapshot(scene)["bim"]] == [16., 16.]
    bim.untag_faces([face])
    assert not info.snapshot(scene)["bim"]
