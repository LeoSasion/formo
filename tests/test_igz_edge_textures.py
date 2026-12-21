# SPDX-License-Identifier: GPL-3.0-or-later
"""The painted edge follows the same FM asset contract as the painted face."""

from copy import deepcopy
import json
from pathlib import Path
import zipfile

import pytest
from PySide6.QtGui import QImage, QVector3D

from core.mesh import DeferredMesh
from core.scene import Scene
from formats import igz


def edge(material):
    return {"a": [10000.0002, 0, 0], "b": [10001, 0, 0], "material": material}


def archive(path, payload, large, packed, members=None):
    raw = json.dumps({"igz_format": 2 if packed else 1, "scene": payload}).encode()
    if large:
        raw += b" " * (2 << 20)
    if packed:
        with zipfile.ZipFile(path, "x") as z:
            z.writestr("document.json", raw)
            for name, data in (members or {}).items():
                z.writestr(name, data)
    else:
        path.write_bytes(raw)
    return path


@pytest.mark.parametrize("large", [False, True])
@pytest.mark.parametrize("packed", [False, True])
@pytest.mark.parametrize("key", ["path", "base"])
@pytest.mark.parametrize("nested", [False, True])
def test_embedded_only_rejects_before_unpack_or_scene_replacement(
    tmp_path, monkeypatch, large, packed, key, nested
):
    material = {"texture": {key: "external.png", "embed": "textures/a.png"}}
    if nested:
        material = {"back": material}
    block = {"edges": [edge(material)], "faces": []}
    payload = {"groups": [{"children": [block]}]} if nested else block
    source = archive(tmp_path / "source.fm", payload, large, packed, {"textures/a.png": b"synthetic"})
    scene = Scene()
    mesh = scene.mesh
    original = mesh.add_edge(QVector3D(), QVector3D(2, 0, 0))
    document_id = scene.document_id

    def forbidden(*args, **kwargs):
        pytest.fail("a texture must not be resolved before embedded-only validation")

    monkeypatch.setattr("core.texture.cache_image", forbidden)
    monkeypatch.setattr("core.texture.is_image_file", forbidden)
    with pytest.raises(ValueError, match="referenced textures"):
        igz.load_into(scene, source, embedded_only=True)
    assert scene.mesh is mesh and mesh.edges == [original]
    assert scene.document_id == document_id


def test_texture_slots_skip_coordinates_and_non_material_edge_values():
    class Coordinates(list):
        def __iter__(self):
            raise AssertionError("read coordinates")

    ref = {"path": "synthetic.png"}
    stamp = dict(edge({"texture": ref}), a=Coordinates([[0, 1, 2]]), b=Coordinates([[3, 4, 5]]))
    data = {
        "edges": [0, {"material": 3}, stamp],
        "geom": {"edge_materials": [None, stamp]},
        "arrays": {"edges": Coordinates([[0, 1]])},
    }
    assert list(igz._texture_entries(data)) == [ref, ref]
    with pytest.raises(ValueError, match="referenced textures"):
        igz._require_embedded_assets({"scene": {"geom": data["geom"]}}, None)


def image(tmp_path, pixel):
    path = tmp_path / f"color-{pixel}.png"
    img = QImage(2, 2, QImage.Format_RGB32)
    img.fill(pixel)
    assert img.save(str(path))
    return path


@pytest.mark.parametrize("layout", ["container", "json", "stream", "binary"])
@pytest.mark.parametrize("realize", [False, True])
def test_edge_face_back_and_base_share_files_without_mutating_live_scene(
    tmp_path, monkeypatch, layout, realize
):
    cache = tmp_path / "cache"
    monkeypatch.setenv("INGETRAZO_TEXTURE_CACHE", str(cache))
    top, base, back = [image(tmp_path, x) for x in (1, 2, 3)]
    paint = {
        "texture": {"path": str(top), "base": str(base), "sw": 3.5},
        "back": {"texture": {"path": str(back)}},
    }
    payload = {
        "edges": [edge(paint)],
        "faces": [{"vertices": [[0, 0, 0], [1, 0, 0], [0, 1, 0]], "texture": {"path": str(top)}}],
    }
    if layout == "binary":
        payload["edges"].extend({"a": [i, 3, 0], "b": [i, 4, 0]} for i in range(1250))
    if layout in ("stream", "binary"):
        monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
    scene = Scene()
    igz.load_into(scene, archive(tmp_path / "source.fm", payload, True, False))
    assert type(scene.mesh) is DeferredMesh
    if realize:
        live = scene.mesh.edges[0].material
    else:
        src = scene.mesh.__dict__["_deferred_source"]
        live = src["meta"]["edge_materials"][0]["material"]
    snapshot = deepcopy(live)
    assert snapshot == paint

    target = tmp_path / "first.fm"
    fmt = "json" if layout == "json" else "auto"
    result = igz.save_scene(scene, target, fmt=fmt)
    assert result["missing"] == 0
    assert result["assets" if layout == "json" else "embedded"] == 3
    assert live == snapshot
    assert (type(scene.mesh) is DeferredMesh) == (not realize)

    if layout == "json":
        doc = json.loads(target.read_bytes())
        root = tmp_path / doc["assets"]
        blobs = {p.relative_to(root).as_posix(): p.read_bytes() for p in root.rglob("*.png")}
        with pytest.raises(ValueError, match="self-contained"):
            igz.load_into(Scene(), target, embedded_only=True)
    else:
        with zipfile.ZipFile(target) as z:
            doc = json.loads(z.read("document.json"))
            blobs = {k: z.read(k) for k in z.namelist() if k.startswith("textures/")}
    block = doc["scene"]
    if layout == "binary":
        block = block["geom"]
        edge_data = block["edge_materials"][0]["material"]
        face = block["face_attrs"][0]
    else:
        edge_data = block["edges"][0]["material"]
        face = block["faces"][0]
    tex = edge_data["texture"]
    assert tex["embed"] == face["texture"]["embed"]
    assert "path" not in tex and "base" not in tex
    assert blobs[tex["embed"]] == top.read_bytes()
    assert blobs[tex["base_embed"]] == base.read_bytes()
    assert blobs[edge_data["back"]["texture"]["embed"]] == back.read_bytes()
    assert len(blobs) == 3

    reopened = Scene()
    igz.load_into(reopened, target, embedded_only=layout != "json")
    restored = reopened.mesh.edges[0].material
    tex = restored["texture"]
    assert tex["sw"] == 3.5
    assert tex["path"] == reopened.mesh.faces[0].attrs["texture"]["path"]
    for actual, expected in (
        (tex["path"], top),
        (tex["base"], base),
        (restored["back"]["texture"]["path"], back),
    ):
        assert Path(actual).is_relative_to(cache)
        assert Path(actual).read_bytes() == expected.read_bytes()
    again = tmp_path / "again.fm"
    assert igz.save_scene(reopened, again, fmt=fmt) == result
    assert live == snapshot


@pytest.mark.parametrize("large", [False, True])
def test_missing_embedded_edge_and_face_images_keep_other_attributes(tmp_path, large):
    tag = {"embed": "textures/lost.png", "base_embed": "textures/untinted.png", "sw": 4}
    payload = {
        "edges": [edge({"texture": tag, "mat": "Ink"})],
        "faces": [{"vertices": [[0, 0, 0], [1, 0, 0], [0, 1, 0]], "texture": tag}],
    }
    scene = Scene()
    igz.load_into(scene, archive(tmp_path / "missing.fm", payload, large, True), embedded_only=True)
    assert scene.mesh.edges[0].material == {"texture": {"sw": 4}, "mat": "Ink"}
    assert scene.mesh.faces[0].attrs["texture"] == {"sw": 4}


@pytest.mark.parametrize("large", [False, True])
def test_workbench_edge_only_image_survives_without_any_face_or_palette(tmp_path, monkeypatch, large):
    from scripts.formo_workbench import Document

    monkeypatch.setenv("INGETRAZO_TEXTURE_CACHE", str(tmp_path / "cache"))
    ref = image(tmp_path, 0x102030)
    stamp = edge({"texture": {"path": str(ref), "sw": 5}})
    source = archive(tmp_path / "source.fm", {"edges": [stamp]}, large, False)
    with pytest.raises(ValueError, match="referenced textures"):
        Document(source, embedded_only=True)
    doc = Document(source)
    try:
        result = igz.save_scene(doc.scene, tmp_path / "self-contained.fm")
        assert result == {"embedded": 1, "missing": 0}
        assert not doc.history.undo_stack and not doc.history.redo_stack
    finally:
        doc.close()

    reopened = Document(tmp_path / "self-contained.fm", embedded_only=True)
    try:
        mesh = reopened.scene.mesh
        assert not mesh.faces
        (painted,) = mesh.edges
        assert painted.material["texture"]["sw"] == 5
        restored = Path(painted.material["texture"]["path"])
        assert restored != ref and restored.read_bytes() == ref.read_bytes()
        assert not reopened.history.undo_stack and not reopened.history.redo_stack
    finally:
        reopened.close()


def test_missing_edge_only_source_is_counted_once_and_kept(tmp_path):
    path = str(tmp_path / "not-present.png")
    material = {"texture": {"path": path, "base": path}}
    scene = Scene()
    scene.mesh.add_edge(QVector3D(), QVector3D(1, 0, 0)).material = deepcopy(material)
    target = tmp_path / "missing.fm"
    assert igz.save_scene(scene, target, fmt="auto") == {"embedded": 0, "missing": 1}
    assert json.loads(target.read_bytes())["scene"]["edges"][0]["material"] == material


def test_asset_fields_in_document_records_are_not_real_edges(tmp_path, monkeypatch):
    monkeypatch.setenv("INGETRAZO_TEXTURE_CACHE", str(tmp_path / "cache"))
    ref = image(tmp_path, 0x112233)
    scene = Scene()
    scene.mesh.add_edge(QVector3D(), QVector3D(1, 0, 0)).material = {"texture": {"path": str(ref)}}
    records = {
        "formo.plugin.v1/schedule": {
            "edges": [{"material": {"texture": {"path": "business-data"}}}],
            "texture": {"embed": "paint-category"},
        },
        "formo.plugin.v4/future": {"texture": {"path": "opaque"}},
        "legacy": {"edges": [{"material": {"texture": {"embed": "label"}}}]},
    }
    scene.plugin_data.update(deepcopy(records))
    path = tmp_path / "record.fm"
    assert igz.save_scene(scene, path) == {"embedded": 1, "missing": 0}
    restored = Scene()
    igz.load_into(restored, path, embedded_only=True)
    assert restored.plugin_data == records == scene.plugin_data
    assert Path(restored.mesh.edges[0].material["texture"]["path"]).read_bytes() == ref.read_bytes()


@pytest.mark.parametrize("table", ["face_attrs", "edge_materials"])
def test_sparse_material_check_reads_past_a_missing_first_entry(table):
    texture = {"base": "external.png"}
    row = {"texture": texture}
    payload = {"geom": {table: [None, edge(row) if table == "edge_materials" else row]}}
    with pytest.raises(ValueError, match="referenced textures"):
        igz._require_embedded_assets({"scene": payload}, None)


@pytest.mark.parametrize("large", [False, True])
def test_embedded_check_also_covers_pairs_accepted_by_material_decoder(tmp_path, large):
    paint = {"texture": [["path", "external.png"]]}
    payload = {"edges": [edge(paint)]}
    source = archive(tmp_path / "pairs.fm", payload, large, True)
    with pytest.raises(ValueError, match="referenced textures"):
        igz.load_into(Scene(), source, embedded_only=True)
