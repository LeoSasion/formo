# SPDX-License-Identifier: GPL-3.0-or-later
"""``save_scene(..., fmt="json")``: plain JSON for version control.

Always indented text, whatever the size, images in ``<name>.assets/``
beside it — and it opens again as the same model."""
from __future__ import annotations

import json
import shutil

import pytest
from PySide6.QtGui import QVector3D as V

from core.scene import Scene
from formats import igz
from tests.test_igz_formats_unchanged import _PNG, _scene, fingerprint


@pytest.fixture
def textured(tmp_path):
    src = tmp_path / "src"
    src.mkdir()
    png = src / "wood.png"
    png.write_bytes(_PNG)
    return _scene(png)


def _faces(scene) -> int:
    return len(scene.mesh.faces) + sum(len(g.mesh.faces)
                                       for g in scene.groups)


def _texture(scene) -> dict | None:
    for f in scene.mesh.faces:
        if f.attrs.get("texture"):
            return f.attrs["texture"]
    return None


def test_a_textured_document_is_text_with_its_images_beside(textured,
                                                            tmp_path):
    out = tmp_path / "doc" / "Casa.igz"
    out.parent.mkdir()
    stats = igz.save_scene(textured, out, fmt="json")
    raw = out.read_bytes()
    assert not raw.startswith(b"PK")
    data = json.loads(raw)
    assert data["igz_format"] == igz.PLAIN_FORMAT
    assert data["assets"] == "Casa.assets"
    images = list((out.parent / "Casa.assets" / "textures").iterdir())
    assert len(images) == 1 and images[0].read_bytes() == _PNG
    assert stats["assets"] == 1 and stats["missing"] == 0
    # No machine-local path in the text: the entry names the member.
    assert str(tmp_path) not in raw.decode()

    back = Scene()
    igz.load_into(back, out)
    assert _faces(back) == _faces(textured)
    tex = _texture(back)
    assert tex and "embed" not in tex
    with open(tex["path"], "rb") as fh:
        assert fh.read() == _PNG


def test_it_travels_with_its_folder(textured, tmp_path):
    out = tmp_path / "a" / "Casa.igz"
    out.parent.mkdir()
    igz.save_scene(textured, out, fmt="json")
    moved = tmp_path / "elsewhere"
    shutil.copytree(out.parent, moved)
    shutil.rmtree(out.parent)
    back = Scene()
    igz.load_into(back, moved / "Casa.igz")
    assert _texture(back) and _texture(back).get("path")


def test_without_its_folder_the_geometry_still_opens(textured, tmp_path):
    out = tmp_path / "Casa.igz"
    igz.save_scene(textured, out, fmt="json")
    shutil.rmtree(tmp_path / "Casa.assets")
    back = Scene()
    igz.load_into(back, out)
    assert _faces(back) == _faces(textured)
    assert not (_texture(back) or {}).get("path")


def test_saving_twice_gives_the_same_bytes(textured, tmp_path):
    out = tmp_path / "Casa.igz"
    igz.save_scene(textured, out, fmt="json")
    first = out.read_bytes()
    image = next((tmp_path / "Casa.assets" / "textures").iterdir())
    stamp = image.stat().st_mtime_ns
    igz.save_scene(textured, out, fmt="json")
    assert out.read_bytes() == first
    assert image.stat().st_mtime_ns == stamp      # unchanged: not rewritten


def test_a_texture_taken_off_leaves_the_folder(textured, tmp_path):
    out = tmp_path / "Casa.igz"
    (tmp_path / "Casa.assets").mkdir()
    keep = tmp_path / "Casa.assets" / "notes.txt"   # not the writer's
    keep.write_text("mine")
    igz.save_scene(textured, out, fmt="json")
    for f in textured.mesh.faces:
        f.attrs.pop("texture", None)
    igz.save_scene(textured, out, fmt="json")
    assert "assets" not in json.loads(out.read_bytes())
    assert not (tmp_path / "Casa.assets" / "textures").exists()
    assert keep.read_text() == "mine"


def _survey(height):
    import numpy as np
    from PySide6.QtGui import QImage
    from georef.photomesh import PhotoMaterial, PhotoMesh

    mesh = PhotoMesh(np.array([[0, 0, height], [1, 0, 0], [0, 1, 0]], dtype="f4"),
                     np.zeros((3, 2), dtype="f4"), np.array([[0, 1, 2]], dtype="u4"),
                     [PhotoMaterial("ground", None, 0, 1)])
    image = QImage(4, 4, QImage.Format.Format_RGB32)
    image.fill(0xff0000ff if height == 1 else 0xffff0000)
    mesh.images = {0: image}
    return mesh


def _check_survey(path, height):
    back = Scene()
    igz.load_into(back, path)
    assert back.photo_mesh.vertices[0, 2] == height
    pixel = back.photo_mesh.images[0].pixelColor(0, 0)
    assert (pixel.blue() if height == 1 else pixel.red()) > 240
    return back


@pytest.mark.parametrize("failure", ["nonfinite", "replace"])
def test_failed_save_preserves_survey_geometry_and_atlas(tmp_path, monkeypatch, failure):
    out = tmp_path / "Casa.igz"
    scene = Scene()
    scene.photo_mesh = _survey(1)
    igz.save_scene(scene, out, fmt="json")
    first = out.read_bytes()
    assets = tmp_path / "Casa.assets" / "survey"
    old = {p: p.read_bytes() for p in assets.iterdir()}
    scene.photo_mesh = _survey(2)
    if failure == "nonfinite":
        scene.mesh.add_edge(V(0, 0, 0), V(1, 0, 0))
        scene.mesh.vertices[0].position.setX(float("nan"))
        with pytest.raises(igz.NonFiniteDocumentError):
            igz.save_scene(scene, out, fmt="json")
        assert set(assets.iterdir()) == set(old)
    else:
        replace = type(out).replace

        def fail_main(self, target):
            if target == out:
                raise OSError("document busy")
            return replace(self, target)

        monkeypatch.setattr(type(out), "replace", fail_main)
        with pytest.raises(OSError, match="document busy"):
            igz.save_scene(scene, out, fmt="json")
    assert out.read_bytes() == first
    assert all(p.read_bytes() == data for p, data in old.items())
    _check_survey(out, 1)


@pytest.mark.parametrize("legacy", [False, True])
def test_json_backup_retains_textures_and_survey_after_replacement(textured, tmp_path, legacy):
    from georef.photomesh import pack_mesh

    out = tmp_path / "Casa.igz"
    backup = tmp_path / "Casa.igz.bak"
    textured.photo_mesh = _survey(1)
    igz.save_scene(textured, out, fmt="json")
    if legacy:
        # Old JSON writers used the same fixed names as the ZIP layout.
        data = json.loads(out.read_bytes())
        data["scene"]["photo_mesh"], blobs = pack_mesh(textured.photo_mesh)
        for name, blob in blobs.items():
            (tmp_path / data["assets"] / name).write_bytes(blob)
        out.write_text(json.dumps(data), encoding="utf-8")
    shutil.copy2(out, backup)
    updated = Scene()
    updated.photo_mesh = _survey(2)
    igz.save_scene(updated, out, fmt="json")
    _check_survey(out, 2)
    original = _check_survey(backup, 1)
    assert _texture(original).get("path")
    shutil.copy2(out, backup)
    igz.save_scene(Scene(), out, fmt="json")
    _check_survey(backup, 2)
    assert not (tmp_path / "Casa.assets" / "textures").exists()


def test_conflicting_sidecar_is_never_overwritten(textured, tmp_path):
    out = tmp_path / "Casa.igz"
    igz.save_scene(textured, out, fmt="json")
    first = out.read_bytes()
    member = next((tmp_path / "Casa.assets" / "textures").iterdir())
    member.write_bytes(b"changed externally")
    with pytest.raises(FileExistsError):
        igz.save_scene(textured, out, fmt="json")
    assert member.read_bytes() == b"changed externally"
    assert out.read_bytes() == first


def test_save_as_fm_preserves_same_stem_igz_and_unrelated_files(textured, tmp_path):
    old = tmp_path / "Casa.igz"
    new = tmp_path / "Casa.fm"
    textured.photo_mesh = _survey(1)
    igz.save_scene(textured, old, fmt="json")
    partial = tmp_path / "Casa.fm.part"
    partial.write_bytes(b"other work")
    igz.save_scene(Scene(), new, fmt="json")
    assert partial.read_bytes() == b"other work"
    assert _texture(_check_survey(old, 1)).get("path")


@pytest.mark.parametrize("name", ["Archive.fm", "Archive.IGZ", "Archive.fm.bak", "Archive.json"])
def test_retiring_assets_keeps_renamed_copies_readable(textured, tmp_path, name):
    out = tmp_path / "Casa.fm"
    textured.photo_mesh = _survey(1)
    igz.save_scene(textured, out, fmt="json")
    copy = tmp_path / name
    shutil.copy2(out, copy)
    assets = tmp_path / "Casa.assets"
    original = {f: f.read_bytes() for f in assets.rglob("*") if f.is_file()}
    igz.save_scene(Scene(), out, fmt="json")
    assert "assets" not in json.loads(out.read_bytes())
    assert all(f.is_file() and f.read_bytes() == data for f, data in original.items())
    assert _texture(_check_survey(copy, 1)).get("path")


@pytest.mark.parametrize("large", [False, True])
def test_cleanup_leaves_assets_when_backup_cannot_be_checked(textured, tmp_path, large):
    out = tmp_path / "Casa.igz"
    igz.save_scene(textured, out, fmt="json")
    backup = b" " * igz._NATIVE_JSON_MIN + b"{}" if large else b"{"
    (tmp_path / "Casa.igz.bak").write_bytes(backup)
    igz.save_scene(Scene(), out, fmt="json")
    assert "assets" not in json.loads(out.read_bytes())
    assert next((tmp_path / "Casa.assets" / "textures").iterdir()).read_bytes() == _PNG


def test_untextured_it_is_a_format_1_document_with_its_mark(tmp_path,
                                                           monkeypatch):
    import itertools

    import core.group
    for name in ("auto", "json"):
        count = itertools.count()
        monkeypatch.setattr(core.group, "new_uid",
                            lambda: f"{next(count):016x}")
        scene = _scene()
        # PR #1236: every document carries its own random IFC namespace;
        # the two saves must compare as the same document.
        scene.ifc_namespace = "0123456789abcdef0123456789abcdef"
        igz.save_scene(scene, tmp_path / f"{name}.igz", fmt=name)
    auto = json.loads((tmp_path / "auto.igz").read_bytes())
    plain = json.loads((tmp_path / "json.igz").read_bytes())
    assert plain.pop("layout") == igz.PLAIN_JSON_LAYOUT
    assert plain == auto
    assert not (tmp_path / "json.assets").exists()


def test_the_layout_is_remembered_on_open(textured, tmp_path):
    out = tmp_path / "Casa.igz"
    igz.save_scene(textured, out, fmt="json")
    back = Scene()
    igz.load_into(back, out)
    assert back.saved_layout == "json"
    igz.save_scene(textured, tmp_path / "zip.igz")
    igz.load_into(back, tmp_path / "zip.igz")
    assert back.saved_layout is None


def test_a_large_document_stays_text(tmp_path, monkeypatch):
    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
    monkeypatch.setattr(igz, "_BULK_MIN", 1)
    scene = _scene()
    out = tmp_path / "big.igz"
    igz.save_scene(scene, out, fmt="json")
    raw = out.read_bytes()
    assert not raw.startswith(b"PK")
    assert b'"geom"' not in raw and raw.startswith(b"{\n  ")
    back = Scene()
    igz.load_into(back, out)
    assert _faces(back) == _faces(scene)
    # ... while the default still packs it (format 3).
    igz.save_scene(scene, tmp_path / "packed.igz")
    assert (tmp_path / "packed.igz").read_bytes().startswith(b"PK")


def test_a_member_name_cannot_leave_the_folder(tmp_path):
    (tmp_path / "secret.png").write_bytes(_PNG)
    folder = igz._AssetFolder(tmp_path / "Casa.assets")
    for member in ("../secret.png", "textures/../../secret.png",
                   "/etc/passwd", "other/x.png"):
        with pytest.raises(KeyError):
            folder.read(member)


def test_an_unknown_format_is_refused(tmp_path):
    with pytest.raises(ValueError):
        igz.save_scene(Scene(), tmp_path / "x.igz", fmt="xml")


def test_fingerprint_helper_reads_plain_files(tmp_path):
    p = tmp_path / "x.igz"
    igz.save_scene(Scene(), p, fmt="json")
    assert len(fingerprint(p)) == 64
