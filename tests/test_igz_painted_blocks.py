# SPDX-License-Identifier: GPL-3.0-or-later
"""The sparse JSON paint table has the same lifetime and contents as the old loader."""

import json

import numpy as np
import pytest
from PySide6.QtGui import QVector3D

from core import _native
from core.mesh import DeferredMesh, Mesh
from core.scene import Scene
from formats import igz
from tests.test_igz_native_json import assert_same_arrays, blocks_of, document, square, write


@pytest.fixture(autouse=True)
def parse_all_sizes(monkeypatch):
    monkeypatch.setattr(igz, "_NATIVE_JSON_MIN", 0)
    monkeypatch.setattr(igz, "_saw_nonfinite", [False])


def color(i):
    return {"mat": f"涂层 {i}", "color": [0.125, 0.5, 1], "opacity": 0.75}


@pytest.mark.parametrize("indent", [None, 2])
@pytest.mark.parametrize("buffer", [bytes, bytearray])
def test_order_numbers_flags_and_nested_blocks(indent, buffer):
    doc = document()
    doc["scene"]["edges"] = [
        {"a": [0, -0.0, 0], "b": [1.25, 0, 0]},
        {"material": {}, "b": [999999999999999, 0, 1], "a": [1e-8, 0.0, 0]},
    ]
    for i, block in enumerate(blocks_of(doc)):
        for j, edge in enumerate(block.get("edges", [])):
            if j % 3 or j == 0:
                edge["material"] = {**color(i), "ifc": {"code": 2**60 + j, "text": '"}[]"'}}
    raw = buffer(json.dumps(doc, indent=indent, ensure_ascii=indent is None).encode())
    reference = json.loads(raw)
    tree = igz._parse_native(raw)
    assert tree is not None
    if isinstance(raw, bytearray):
        raw[:] = b"unrelated"
    for got, plain in zip(blocks_of(tree), blocks_of(reference), strict=True):
        expected = igz._json_arrays(plain)
        src = got.get("_arrays")
        if src is not None:
            igz._merge_native_attrs(src)
            # Exact JSON also distinguishes integers from rounded floats.
            assert json.dumps(src["meta"].get("edge_materials")) == json.dumps(
                expected["meta"].get("edge_materials")
            )
        assert_same_arrays(src, expected)


def test_sparse_transfer_never_emits_unpainted_edges():
    edges = [{"a": [i, 0, 0], "b": [i, 1, 0]} for i in range(1400)]
    for i in (1, 600, 1399):
        edges[i].update(material=color(i), curve=42, soft=True, hidden=False, layer="线")
    raw = json.dumps({"scene": {"edges": edges, "faces": []}}).encode()
    text, (block,) = _native.require().json_mesh_blocks(raw)
    assert json.loads(text)["scene"]["edges"] == []
    assert json.loads(block[-1]) == [edges[i] for i in (1, 600, 1399)]
    assert block[-2].tolist() == [1, 600, 1399]
    assert len(block[-1]) < len(raw) // 50
    empty = json.dumps({"scene": {"edges": [edges[0]]}}).encode()
    assert _native.require().json_mesh_blocks(empty)[1][0][-1] == b""


def test_extra_wide_integer_coordinate_still_uses_the_plain_reader():
    edge = {"a": [9007199254740993, 0, 1], "b": [0, 0, 0], "material": color(0)}
    raw = json.dumps({"scene": {"edges": [edge]}}).encode()
    assert igz._parse_native(raw) is None
    assert igz._parse_document(lambda: raw)["scene"]["edges"] == [edge]


@pytest.mark.parametrize("coord", [0.0, -0.0, 0.125, 0.1, 2.0**-149, -(2.0**-150), 1.0 + 2.0**-25])
def test_coordinate_compaction_is_bit_exact_including_signed_zero(coord):
    edge = {"a": [coord, -0.0, 0], "b": [1, 0, 0], "material": color(0)}
    raw = json.dumps({"scene": {"edges": [edge]}}).encode()
    points = igz._parse_native(raw)["scene"]["_arrays"]["pos"]
    original = np.array([edge["a"], edge["b"]], dtype=np.float64)
    narrow = original.astype(np.float32)
    fits = narrow.astype(np.float64).tobytes() == original.tobytes()
    assert points.dtype == (np.float32 if fits else np.float64)
    assert points.astype(np.float64).tobytes() == original.tobytes()


def test_texture_walk_restores_the_same_member_on_the_edge_and_face(tmp_path, monkeypatch):
    tag = {"embed": "textures/x.png"}
    edge = {"a": [0, 0, 0], "b": [1, 0, 0], "material": {**color(7), "texture": tag}}
    face = {"vertices": square(0), "texture": tag}
    doc = {"igz_format": 2, "scene": {"edges": [edge], "faces": [face]}}
    path = write(tmp_path, doc, "both.fm")
    monkeypatch.setattr("core.texture.cache_image", lambda data, name, kind: tmp_path / "cached.png")
    a, b = Scene(), Scene()
    igz.load_into(a, path)
    monkeypatch.setattr(igz, "_NATIVE_JSON_MIN", 10**9)
    igz.load_into(b, path)
    src = a.mesh.__dict__["_deferred_source"]
    assert_same_arrays(src, b.mesh.__dict__["_deferred_source"])
    restored = {"path": str(tmp_path / "cached.png")}
    assert src["meta"]["edge_materials"] == [{**edge, "material": {**color(7), "texture": restored}}]
    assert src["meta"]["face_attrs"][0]["texture"] == restored
    assert edge["material"]["texture"] == {"embed": "textures/x.png"}


@pytest.mark.parametrize("value", [b"null", b"false", b"4", b'"name"', b"[]", b'{"color":[NaN]}'])
def test_unusual_materials_leave_the_plain_reader_in_charge(value):
    raw = b'{"scene":{"edges":[{"a":[0,0,0],"b":[1,0,0],"material":' + value + b"}]}}"
    assert igz._parse_native(raw) is None
    doc = igz._parse_document(lambda: raw)
    assert "_arrays" not in doc["scene"]
    assert igz._saw_nonfinite[0] == (b"NaN" in value)


@pytest.mark.parametrize("value", [b'{"color":}', b'{"name":"\\q"}', b'{"color":[1,]}'])
def test_invalid_material_does_not_disappear_into_arrays(value):
    raw = b'{"scene":{"edges":[{"a":[0,0,0],"b":[1,0,0],"material":' + value + b"}]}}"
    assert igz._parse_native(raw) is None
    with pytest.raises(json.JSONDecodeError):
        igz._parse_document(lambda: raw)


@pytest.mark.parametrize("binary", [False, True])
def test_untouched_private_mesh_survives_archive_release_and_resave(tmp_path, monkeypatch, binary):
    edges = [{"a": [i, 0, 0], "b": [i, 1, 0]} for i in range(1250)]
    for i in range(0, len(edges), 5):
        edges[i].update(material=color(i), soft=True, hidden=True, curve=7)
    path = write(tmp_path, {"igz_format": 2, "scene": {"edges": edges, "faces": []}}, "rows.fm")
    monkeypatch.setattr(igz, "_FLAT_MEMBER_MIN", 0)
    plain, archive = igz._read_document(path, mesh_blocks=False)
    archive.close()
    assert plain["scene"]["edges"] == edges
    loaded = Scene()
    igz.load_into(loaded, path, progress=lambda *_: None)
    assert type(loaded.mesh) is DeferredMesh
    assert loaded.mesh.__dict__["_deferred_source"]["meta"]["edge_materials"] == edges[::5]
    target = tmp_path / "copy.fm"
    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
    igz.save_scene(loaded, target, fmt="auto" if binary else "json")
    again = Scene()
    igz.load_into(again, target)
    assert len(again.mesh.edges) == len(edges)
    for i, edge in enumerate(again.mesh.edges):
        assert edge.material == edges[i].get("material")
        if i % 5 == 0:
            assert edge.hidden and edge.soft and edge.curve == 7


def test_materialized_duplicate_edge_uses_the_same_paint_as_the_deferred_reader():
    entries = [
        {"a": [1, 1, 0], "b": [2, 1, 0], "material": color(1)},
        {"b": [1, 1, 0], "a": [2, 1, 0], "material": color(2)},
    ]
    raw = json.dumps({"scene": {"edges": entries, "faces": []}}).encode()
    block = igz._parse_native(raw)["scene"]
    mesh = Mesh()
    mesh.vertex(QVector3D(99, 99, 99))
    igz._load_mesh(mesh, block)
    assert type(mesh) is Mesh and len(mesh.edges) == 1
    assert mesh.edges[0].material == color(2)
