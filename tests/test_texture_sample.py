# SPDX-License-Identifier: GPL-3.0-or-later
"""SKP tint sampling and cutout thresholds use the decoded image bytes."""
import pytest
from PySide6.QtCore import QBuffer
from PySide6.QtGui import QImage

from core._native import native
from formats import skp_openskp as skp


def _png(rgba):
    raw = bytes(rgba)
    image = QImage(raw, len(raw) // 4, 1, len(raw), QImage.Format_RGBA8888)
    out = QBuffer()
    assert out.open(QBuffer.OpenModeFlag.WriteOnly)
    assert image.save(out, "PNG")
    return bytes(out.data())


def test_sample_uses_alpha_weights_and_strict_thresholds():
    assert native.texture_sample(bytes([42, 1, 0, 32])) == (False, 1344, 32, 0, 32)
    assert native.texture_sample(bytes([255, 1, 0, 32, 0, 2, 0, 31])) == (
        True, 8160, 94, 0, 63)
    for invalid in (b"", b"bad", b"12345"):
        with pytest.raises(ValueError, match="expected one or more RGBA pixels"):
            native.texture_sample(invalid)
    picture = _png([50, 100, 200, 255, 0, 0, 0, 0])
    assert not skp._needs_tint(picture, (26, 100, 200))
    assert skp._needs_tint(picture, (25.999999, 100, 200))
    assert not skp._needs_tint(_png([10, 10, 10, 0]), (255, 0, 0))
    assert not skp._needs_tint(b"bad", (255, 0, 0))
    with pytest.raises(IndexError):
        skp._needs_tint(picture, (0,))

def test_import_reuses_samples_with_distinct_material_colors(tmp_path, monkeypatch):
    from types import SimpleNamespace

    monkeypatch.setenv("INGETRAZO_TEXTURE_CACHE", str(tmp_path / "output"))
    original = native.texture_sample
    calls = []

    def count(data):
        calls.append(len(data))
        return original(data)

    monkeypatch.setattr(native, "texture_sample", count)
    picture = _png([10, 55, 120, 255, 220, 0, 0, 0])
    materials = {
        i: SimpleNamespace(
            colorized=True, color=color, name=f"sheet {i}",
            texture=SimpleNamespace(
                data=bytes(bytearray(picture)), filename="paper.png",
                width=i, height=1.))
        for i, color in enumerate(((10, 55, 120), (220, 0, 0), (12, 55, 121)), 1)
    }
    for _ in range(2):
        rows, _ = skp._material_attrs(SimpleNamespace(materials_by_id=materials),
                                      tmp_path / "drawing.skp")
        assert rows[1]["texture"]["path"].endswith("paper.png")
        assert rows[2]["texture"]["path"].endswith("2_paper.png")
        assert rows[1]["texture"]["path"] == rows[3]["texture"]["path"]
        assert rows[1]["texture"]["sw"] != rows[3]["texture"]["sw"]
    assert calls == [1024, 1024]

@pytest.mark.parametrize("alpha, expected", [(0, True), (31, True), (32, False), (255, False)])
def test_dae_and_common_cutouts_have_independent_caches(tmp_path, alpha, expected):
    from types import SimpleNamespace

    from core.texture import image_has_cutout
    from formats.dae import _image_has_cutout

    path = tmp_path / "decal.png"
    path.write_bytes(_png([35, 4, 221, 255, 46, 160, 120, alpha]))
    common = {}
    dae = SimpleNamespace(_img_alpha={})
    assert image_has_cutout(path, common) is expected
    assert _image_has_cutout(dae, str(path)) is expected
    path.write_bytes(_png([1, 2, 3, 255 if expected else 0]))
    assert image_has_cutout(path, common) is expected
    assert _image_has_cutout(dae, str(path)) is expected
    assert image_has_cutout(path, {}) is not expected
    dae._img_alpha.clear()
    assert _image_has_cutout(dae, str(path)) is not expected
