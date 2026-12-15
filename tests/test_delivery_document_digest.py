# SPDX-License-Identifier: GPL-3.0-or-later
"""Delivery review hashes describe stored IGZ values, not loader-specific arrays."""
import hashlib
import json
from zipfile import ZipFile, is_zipfile

import pytest
from PySide6.QtGui import QImage

from core import zip_limits
from core.delivery_workflow import model_fingerprint
from formats import igz
from tests.test_turkiye_delivery import example


def _stored(scene, path):
    igz.save_scene(scene, path)
    members = {}
    if is_zipfile(path):
        with ZipFile(path) as archive:
            raw = archive.read("document.json")
            members = {k: archive.read(k) for k in archive.namelist() if k != "document.json"}
    else:
        raw = path.read_bytes()
    payload = json.loads(raw)["scene"]
    if not any(frame.view_key == "__current__"
               for sheet in scene.compositions for frame in sheet.frames):
        payload.pop("camera", None)
    for key in ("review", "documents", "validator"):
        payload.get("ifc_project", {}).pop(key, None)
    canonical = json.dumps(payload, sort_keys=True, separators=(",", ":"), ensure_ascii=True)
    digest = hashlib.sha256(canonical.encode("utf-8"))
    for name in sorted(members):
        digest.update(name.encode("utf-8"))
        digest.update(members[name])
    return digest.hexdigest(), len(raw), members


@pytest.mark.parametrize("grouped", [False, True])
def test_large_saved_json_uses_the_same_digest_as_small_models(tmp_path, monkeypatch, grouped):
    scene = example(grouped=grouped)
    scene.ifc_project.update(name="楼层", review={"model_fingerprint": "earlier"},
                             documents=[{"id": "record"}], validator={"version": 3})
    # Exceed the production threshold without requiring a very large model.
    scene.plugin_data = {"author": "ñ", "notes": "x" * (2 << 20)}
    path = tmp_path / "geometry.igz"
    expected, size, _ = _stored(scene, path)
    assert size > igz._NATIVE_JSON_MIN
    loaded, archive = igz._read_document(path)
    assert archive is None
    mesh = loaded["scene"]["protos"][0] if grouped else loaded["scene"]
    assert "_arrays" in mesh
    assert model_fingerprint(scene) == expected
    # The old generic decoder is an independent compatibility reference.
    monkeypatch.setattr(igz, "_NATIVE_JSON_MIN", size + 100)
    assert model_fingerprint(scene) == expected
    scene.ifc_project["review"]["model_fingerprint"] = expected
    scene.ifc_project["documents"].append({"id": "signed"})
    assert model_fingerprint(scene) == expected
    assert scene.ifc_project["validator"] == {"version": 3}
    scene.plugin_data["author"] = "changed"
    assert model_fingerprint(scene) != expected


def _paint(scene, path, color):
    img = QImage(3, 2, QImage.Format.Format_RGB32)
    img.fill(color)
    assert img.save(str(path))
    scene.mesh.faces[0].attrs["texture"] = {"path": str(path), "sw": .5}


def test_attachments_and_original_archive_checks_are_retained(monkeypatch, tmp_path):
    scene = example()
    image = tmp_path / "木.png"
    monkeypatch.setattr(igz, "_NATIVE_JSON_MIN", 1)
    _paint(scene, image, 0xff0a7502)
    before, _, parts = _stored(scene, tmp_path / "first.igz")
    assert parts
    assert model_fingerprint(scene) == before
    _paint(scene, image, 0xffa73319)
    after, _, more = _stored(scene, tmp_path / "second.igz")
    assert more != parts and after != before
    assert model_fingerprint(scene) == after

    def reject(archive, name):
        assert igz._DOC_ENTRY in archive.namelist()
        raise zip_limits.ArchiveTooLarge("test limit")

    monkeypatch.setattr(zip_limits, "check", reject)
    with pytest.raises(zip_limits.ArchiveTooLarge, match="test limit"):
        model_fingerprint(scene)


def test_binary_geometry_bytes_are_part_of_the_hash(monkeypatch, tmp_path):
    scene = example()
    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
    monkeypatch.setattr(igz, "_BULK_MIN", 1)
    path = tmp_path / "binary.igz"
    expected, _, parts = _stored(scene, path)
    assert any(k.startswith("geom/") for k in parts)
    assert model_fingerprint(scene) == expected
    scene.mesh.vertices[0].position.setY(.25)
    changed, _, new_parts = _stored(scene, path)
    assert parts != new_parts and expected != changed
    assert model_fingerprint(scene) == changed


def test_plain_fingerprint_keeps_json_key_normalization_and_project_identity(tmp_path):
    scene = example()
    scene.ifc_project["values"] = {2: 1., 10: 2, "中文": "ok", "2": "last"}
    scene.ifc_project["review"] = {"owner": "reviewer"}
    project = scene.ifc_project
    expected, _, _ = _stored(scene, tmp_path / "numbers.igz")
    assert model_fingerprint(scene) == expected
    assert scene.ifc_project is project and project["review"] == {"owner": "reviewer"}
    assert project["values"][2] == 1.


def test_nonfinite_metadata_is_refused_even_in_an_omitted_field():
    scene = example()
    scene.ifc_project["review"] = {"weight": float("nan")}
    with pytest.raises(igz.NonFiniteDocumentError):
        model_fingerprint(scene)
