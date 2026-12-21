# SPDX-License-Identifier: GPL-3.0-or-later
"""Dimension endpoints are addresses within a verified FM snapshot."""
import json
import zipfile

import pytest
from PySide6.QtGui import QVector3D

from core.dimension import Dimension
from core.scene import Scene
from formats import igz
from tests.test_formo_model_api import apply, document, recipe  # noqa: F401
from tests.test_formo_model_component_height import family
from tests.test_formo_model_dimension_anchors import _assert_endpoints, _dimension
from tests.test_formo_model_edit_topology import edit, graph, split
from tests.test_formo_model_height import BOX, change


def coincident(doc, unique=False):
    assert apply(doc, family([BOX], decorate=False))["ok"]
    a, b, _ = doc.scene.groups
    dim = _dimension(doc, b, 10)
    target = {"id": b.uid}
    steps = [{"op": "make_unique", "target": target}] if unique else []
    steps.append({"op": "translate", "target": target, "delta": [-10000, 0, 0]})
    assert apply(doc, steps)["ok"]
    assert (a.mesh is b.mesh) != unique
    _assert_endpoints(dim, b)
    return target


@pytest.mark.parametrize("fmt", ["auto", "json", "binary"])
@pytest.mark.parametrize("unique", [True, False])
def test_coincident_placements_reopen_on_the_right_occurrence(document, tmp_path, monkeypatch, fmt, unique):
    target = coincident(document, unique)
    if fmt == "binary":
        monkeypatch.setattr(igz, "_BULK_MIN", 1)
        monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
    path = tmp_path / "锚点.fm"
    igz.save_scene(document.scene, path, fmt="json" if fmt == "json" else "auto")
    assert zipfile.is_zipfile(path) == (fmt == "binary")
    from scripts.formo_workbench import Document
    document.close()
    doc = Document(path)
    try:
        first, second, _ = doc.scene.groups
        dim, = doc.scene.dimensions
        _assert_endpoints(dim, second)
        assert second.uid == target["id"] and (first.mesh is second.mesh) != unique
        assert apply(doc, [{"op": "translate", "target": target, "delta": [5000, 0, 0]}])["ok"]
        _assert_endpoints(dim, second, 5)
        assert apply(doc, [], action="undo")["ok"]
        _assert_endpoints(dim, second)
        assert apply(doc, [], action="redo")["ok"]
        _assert_endpoints(dim, second, 5)
    finally:
        doc.close()


@pytest.mark.parametrize("broken", ["uid", "copy_path", "proto", "local", "world", "edge", "side", "schema", "duplicate"])
def test_invalid_proof_freezes_instead_of_grabbing_a_neighbor(document, tmp_path, broken):
    coincident(document, True)
    src = tmp_path / "source.fm"
    igz.save_scene(document.scene, src, fmt="json")
    raw = json.loads(src.read_bytes())
    model = raw["scene"]
    dim, = model["dimensions"]
    endpoint = dim["anchors"]["b"]
    if broken == "uid":
        endpoint["path"][0] = "missing"
    elif broken == "copy_path":
        endpoint["path"] = [model["groups"][0]["uid"]]
        endpoint["proto"] = model["groups"][0]["proto"]
    elif broken == "proto":
        endpoint["proto"] = True
    elif broken == "local":
        endpoint["local"][2] = 42
    elif broken == "world":
        dim["b"][2] = 3
    elif broken == "edge":
        endpoint["edge"] = -1
    elif broken == "side":
        endpoint["end"] = False
    elif broken == "duplicate":
        model["groups"][0]["uid"] = model["groups"][1]["uid"]
    else:
        dim["anchors"]["version"] = 2
    invalid = tmp_path / "unresolved.fm"
    invalid.write_text(json.dumps(raw), encoding="utf8")
    for i in range(2):
        scene = Scene()
        igz.load_into(scene, invalid)
        one, = scene.dimensions
        assert one.b.toTuple() == tuple(dim["b"]) and one.anchor_b is None and not one._holds["b"]
        assert (one.anchor_a is None) == (broken in ("schema", "duplicate"))
        if i == 0:
            invalid = tmp_path / "refrozen.fm"
            igz.save_scene(scene, invalid)


def test_legacy_coordinates_and_explicitly_static_endpoint_are_distinct(document, tmp_path):
    assert apply(document, [BOX])["ok"]
    group, = document.scene.groups
    dim = _dimension(document, group)
    dim._holds["b"].clear()
    dim.anchor_b = None
    src = tmp_path / "static.fm"
    igz.save_scene(document.scene, src)
    scene = Scene()
    igz.load_into(scene, src)
    d, = scene.dimensions
    assert d.anchor_a is not None and d.anchor_b is None
    data = json.loads(src.read_bytes())
    data["scene"]["dimensions"][0].pop("anchors")
    legacy = tmp_path / "legacy.fm"
    legacy.write_text(json.dumps(data), encoding="utf8")
    igz.load_into(scene, legacy)
    _assert_endpoints(scene.dimensions[0], scene.groups[0])


def test_native_open_preserves_the_bound_endpoint_even_with_coincident_groups(document, tmp_path):
    from tests.test_formo_native_save import connect

    coincident(document)
    path, out = tmp_path / "measured.fm", tmp_path / "out.fm"
    igz.save_scene(document.scene, path)
    old = path.read_bytes()
    with connect("--open", path, "--allow-save", "--output", out) as call:
        rev = call(body=recipe("query"))["revision"]
        assert call("save_document", {"base": rev})["saved"]
    assert path.read_bytes() == old
    assert json.loads(out.read_bytes()) == json.loads(old)
    scene = Scene()
    igz.load_into(scene, out)
    _assert_endpoints(scene.dimensions[0], scene.groups[1])


def test_staged_split_and_height_survive_the_native_text_reader(document, tmp_path, monkeypatch):
    assert apply(document, [BOX])["ok"]
    group, = document.scene.groups
    _dimension(document, group)
    target = {"id": group.uid}
    assert apply(document, [change(target)])["ok"]
    handle, _ = graph(document, target)
    assert apply(document, [edit(target, split(0), handle)])["ok"]
    path = tmp_path / "split.fm"
    igz.save_scene(document.scene, path)
    monkeypatch.setattr(igz, "_NATIVE_JSON_MIN", 0)
    back = Scene()
    igz.load_into(back, path)
    _assert_endpoints(back.dimensions[0], back.groups[0], height=3.25)


def test_loose_and_nested_endpoints_have_independent_paths(document, tmp_path):
    from core.group import Group
    from PySide6.QtGui import QMatrix4x4
    scene = document.scene
    assert apply(document, [BOX])["ok"]
    child = scene.groups.pop()
    root = Group(name="parent")
    root.xform = QMatrix4x4()
    root.xform.translate(3, 0, 0)
    root.adopt([child])
    scene.groups.append(root)
    scene.mesh.add_edge(QVector3D(0, 0, 0), QVector3D(0, 1, 0))
    d = Dimension(QVector3D(0, 0, 0), QVector3D(3, 0, 2), QVector3D(0, -1, 0))
    d.bind(scene)
    assert d.anchor_b.chain == (root, child)
    scene.dimensions.append(d)
    # Loose points are examined first in a legacy coordinate lookup.
    scene.mesh.add_edge(QVector3D(3, 0, 2), QVector3D(3, 1, 2))
    path = tmp_path / "nested.fm"
    igz.save_scene(scene, path)
    back = Scene()
    igz.load_into(back, path)
    a, = back.dimensions
    root, = back.groups
    assert a.anchor_a.chain == () and a.anchor_a.mesh is back.loose_mesh
    assert a.anchor_b.chain == (root, root.children[0])
    root.xform.translate(4, 0, 0)
    assert a.b.toTuple() == (7, 0, 2)


def test_legacy_edit_upgrades_the_reference_before_a_coincident_reopen(document, tmp_path):
    from scripts.formo_workbench import Document
    assert apply(document, family([BOX], decorate=False))["ok"]
    _dimension(document, document.scene.groups[1], 10)
    saved = tmp_path / "current.fm"
    igz.save_scene(document.scene, saved)
    raw = json.loads(saved.read_bytes())
    raw["scene"]["dimensions"][0].pop("anchors")
    legacy = tmp_path / "legacy.fm"
    legacy.write_text(json.dumps(raw), encoding="utf8")
    document.close()
    doc = Document(legacy)
    try:
        item = doc.scene.groups[1]
        move = {"op": "translate", "target": {"id": item.uid}, "delta": [-10000, 0, 0]}
        assert apply(doc, [move])["ok"]
        out = tmp_path / "upgraded.fm"
        igz.save_scene(doc.scene, out)
        assert json.loads(out.read_bytes())["scene"]["dimensions"][0]["anchors"]["b"]["path"] == [item.uid]
    finally:
        doc.close()
    back = Scene()
    igz.load_into(back, out)
    _assert_endpoints(back.dimensions[0], back.groups[1])


def test_coincident_annotations_on_two_distinct_occurrences_survive_deduplication(document, tmp_path):
    assert apply(document, family([BOX], decorate=False))["ok"]
    first, other, _ = document.scene.groups
    _dimension(document, first)
    d = Dimension(QVector3D(10, 0, 0), QVector3D(10, 0, 2), QVector3D(0, -0.5, 0))
    d.bind(document.scene)
    document.scene.dimensions.append(d)
    assert apply(document, [{"op": "translate", "target": {"id": other.uid},
                             "delta": [-10000, 0, 0]}])["ok"]
    src = tmp_path / "same.fm"
    igz.save_scene(document.scene, src)
    back = Scene()
    igz.load_into(back, src)
    a, b = back.dimensions
    _assert_endpoints(a, back.groups[0])
    _assert_endpoints(b, back.groups[1])
