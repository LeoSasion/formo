# SPDX-License-Identifier: GPL-3.0-or-later
"""Read and write real v1 endpoints across the internal PyO3 batch boundary."""

import json
import zipfile
from uuid import UUID

import pytest
from PySide6.QtGui import QVector3D as V

from core._native import native
from core.dimension import Dimension, VertexAnchor
from core.ifc_identity import document_guids
from core.scene import Scene
from formats import igz
from tests.test_formo_model_api import apply, document  # noqa: F401
from tests.test_formo_model_height import BOX


def test_native_batch_matches_saved_json_identity_for_unicode_empty_paths_and_signed_zero():
    key = "14bc83716c9043eaaa4b79797d0a5f04"
    original = document_guids(key)
    rows = [
        ("a", [], None, 0, 0, (-0.0, 1.0e-5, 0.1)),
        ("b", ["三层/🌕", 'x\t"\\\u007f', "建筑\n旧名"], 5, 12, 1, (-1.2e-8, 1e16, 1.0e-4)),
        ("a", ["é\x01\u2028"], None, 300, 1, (1.0, -0.0, 2.0)),
        ("b", ["faa0dec7bc328e13"] * 33, 0, 0, 1, (0.0, 0.0, 0.0)),
    ]
    expected = [original("formo.dimension.anchor.v1", *row) for row in rows]
    ns = UUID(key).bytes
    assert native.model_dimension_proofs(ns, []) == []
    assert native.model_dimension_proofs(ns, rows * 128) == expected * 128
    with pytest.raises(ValueError, match="512"):
        native.model_dimension_proofs(ns, rows * 128 + rows[:1])
    with pytest.raises(ValueError, match="namespace"):
        native.model_dimension_proofs(ns[:8], rows)
    bad = [
        ("b", [""], None, 0, 0, (0.0, 0.0, 0.0)),
        ("b", ["z"] * 34, None, 0, 0, (0.0, 0.0, 0.0)),
        ("z", [], None, 0, 0, (0.0, 0.0, 0.0)),
        ("a", [], 0, 0, 2, (0.0, 0.0, 0.0)),
        ("a", [], 0, 0, 1, (0.0, float("nan"), 0.0)),
    ]
    assert native.model_dimension_proofs(ns, [rows[0], *bad, rows[-1]]) == [
        expected[0],
        *([None] * len(bad)),
        expected[-1],
    ]


def add_rows(scene, count):
    (group,) = scene.groups
    scene.mesh.add_edge(V(), V(0, 1, 0))
    left = VertexAnchor(scene.loose_mesh.vertex_at(V()), scene.loose_mesh, [])
    right = VertexAnchor(group.mesh.vertex_at(V(0, 0, 2)), group.mesh, [group])
    for i in range(count):
        d = Dimension(V(), V(0, 0, 2), V(0, -(i + 1) * 0.125, 0), text=f"标注 {i}")
        d._scene = scene
        d._hold("a", left)
        d._hold("b", right)
        scene.dimensions.append(d)


@pytest.mark.parametrize("fmt", ["auto", "json", "binary"])
def test_both_full_and_partial_batches_round_trip(document, tmp_path, fmt, monkeypatch):
    assert apply(document, [BOX])["ok"]
    add_rows(document.scene, 513)
    path = tmp_path / "initial.fm"
    if fmt == "binary":
        monkeypatch.setattr(igz, "_BULK_MIN", 1)
        monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
    igz.save_scene(document.scene, path, fmt="json" if fmt == "json" else "auto")
    assert zipfile.is_zipfile(path) == (fmt == "binary")
    scene = Scene()
    igz.load_into(scene, path)
    assert len(scene.dimensions) == 513
    for i, d in enumerate(scene.dimensions):
        assert d.anchor_a.mesh is scene.loose_mesh and not d.anchor_a.chain
        assert d.anchor_b.chain == (scene.groups[0],)
        assert d.value() == 2 and d.text == f"标注 {i}"
    saved = tmp_path / "saved.fm"
    igz.save_scene(scene, saved, fmt="json")
    data = json.loads(saved.read_bytes())["scene"]
    old = document_guids(data["ifc_namespace"])
    for dim in data["dimensions"]:
        for key in ("a", "b"):
            item = dim["anchors"][key]
            assert list(item) == ["path", "proto", "edge", "end", "local", "proof"]
            assert item["proof"] == old(
                "formo.dimension.anchor.v1",
                key,
                item["path"],
                item["proto"],
                item["edge"],
                item["end"],
                item["local"],
            )


def test_only_the_invalid_ends_freeze_at_a_batch_boundary(document, tmp_path):
    assert apply(document, [BOX])["ok"]
    add_rows(document.scene, 258)
    source = tmp_path / "rows.fm"
    igz.save_scene(document.scene, source, fmt="json")
    data = json.loads(source.read_bytes())
    dims = data["scene"]["dimensions"]
    dims[255]["anchors"]["b"]["proof"] = "wrong"
    dims[256]["anchors"]["a"].pop("proof")
    damaged = tmp_path / "damaged.fm"
    damaged.write_text(json.dumps(data), encoding="utf8")
    scene = Scene()
    igz.load_into(scene, damaged)
    target = tmp_path / "recovered.fm"
    igz.save_scene(scene, target, fmt="json")
    out = json.loads(target.read_bytes())["scene"]["dimensions"]
    assert len(scene.dimensions) == len(out) == 258
    for i, d in enumerate(scene.dimensions):
        assert (d.anchor_a is None) == (i == 256)
        assert (d.anchor_b is None) == (i == 255)
        assert (out[i]["anchors"]["a"] is None) == (i == 256)
        assert (out[i]["anchors"]["b"] is None) == (i == 255)
        assert d.a == V() and d.b == V(0, 0, 2)


def test_two_ends_of_one_dimension_can_span_consecutive_batches(document, tmp_path):
    assert apply(document, [BOX])["ok"]
    add_rows(document.scene, 258)
    source = tmp_path / "two_batches.fm"
    igz.save_scene(document.scene, source, fmt="json")
    data = json.loads(source.read_bytes())
    dims = data["scene"]["dimensions"]
    # 511 bound ends precede dimension 256. Its first end fills the current
    # read batch and its second starts the next one. Save keeps their order.
    dims[0]["anchors"]["b"] = None
    dims[-1].pop("anchors")
    edited = tmp_path / "mixed.fm"
    edited.write_text(json.dumps(data), encoding="utf8")
    restored = Scene()
    igz.load_into(restored, edited)
    assert restored.dimensions[0].anchor_b is None
    for d in restored.dimensions[1:-1]:
        assert d.anchor_a.mesh is restored.loose_mesh
        assert d.anchor_b.chain == (restored.groups[0],)
    target = tmp_path / "again.fm"
    igz.save_scene(restored, target, fmt="json")
    after = json.loads(target.read_bytes())["scene"]["dimensions"]
    assert json.dumps(after) == json.dumps(dims)


def test_historical_group_id_with_unpaired_surrogate_keeps_the_exact_json_identity(document, tmp_path):
    assert apply(document, [BOX])["ok"]
    add_rows(document.scene, 2)
    source = tmp_path / "original.fm"
    igz.save_scene(document.scene, source, fmt="json")
    payload = json.loads(source.read_bytes())
    scene = payload["scene"]
    uid = "x\ud800"
    scene["groups"][0]["uid"] = uid
    old = document_guids(scene["ifc_namespace"])
    for dim in scene["dimensions"]:
        end = dim["anchors"]["b"]
        end["path"] = [uid]
        end["proof"] = old(
            "formo.dimension.anchor.v1", "b", [uid], end["proto"], end["edge"], end["end"], end["local"]
        )
    legacy = tmp_path / "legacy.fm"
    legacy.write_text(json.dumps(payload, ensure_ascii=True), encoding="ascii")
    restored = Scene()
    igz.load_into(restored, legacy)
    assert restored.groups[0].uid == uid
    for dim in restored.dimensions:
        assert dim.anchor_a.mesh is restored.loose_mesh
        assert dim.anchor_b is not None and dim.anchor_b.chain == (restored.groups[0],)
    again = tmp_path / "reopened.fm"
    igz.save_scene(restored, again, fmt="json")
    assert json.loads(again.read_bytes())["scene"]["dimensions"] == scene["dimensions"]
