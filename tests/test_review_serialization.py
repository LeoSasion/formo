# SPDX-License-Identifier: GPL-3.0-or-later
"""The review serializer is still the IGZ writer, including its live hooks."""
import json
from pathlib import Path

import pytest

from core.delivery_workflow import model_fingerprint
from formats import igz
from tests.test_delivery_document_digest import _stored
from tests.test_turkiye_delivery import example


@pytest.mark.parametrize("name", ["save_scene", "_read_document", "_write_atomic"])
def test_file_hooks_still_see_the_actual_igz(name, monkeypatch, tmp_path):
    scene = example()
    expected, _, _ = _stored(scene, tmp_path / "control.igz")
    original = getattr(igz, name)
    events = []

    def hook(*args, **kwargs):
        path = args[1] if name == "save_scene" else args[0]
        assert isinstance(path, Path) and path.name == "model.igz"
        result = original(*args, **kwargs)
        assert json.loads(path.read_bytes())["scene"].get("faces")
        events.append(path)
        return result

    monkeypatch.setattr(igz, name, hook)
    assert model_fingerprint(scene) == expected
    assert len(events) == 1 and not events[0].exists()


def test_private_review_capture_does_not_write_an_uncompressed_copy(tmp_path):
    scene = example()
    path = tmp_path / "model.igz"
    def encode(data):
        return json.dumps(data).encode()

    with igz._review_document(scene, path, encode=encode) as (raw, archive):
        assert not path.exists() and archive is None
    original = tmp_path / "public.igz"
    igz.save_scene(scene, original)
    assert json.loads(raw) == json.loads(original.read_bytes())
    assert original.read_text(encoding="utf8").startswith('{\n  "igz_format"')


def test_review_serialization_observes_plugin_items_once(tmp_path):
    scene = example()
    events = []

    class Plugin(dict):
        def items(self):
            events.append("save")
            return super().items()

    scene.plugin_data = Plugin({"key": "中", "emoji": "🎲"})
    expected, _, _ = _stored(scene, tmp_path / "normal.igz")
    order = events[:]
    assert order
    events.clear()
    assert model_fingerprint(scene) == expected
    assert events == order


def test_an_unencodable_value_in_an_omitted_property_still_raises():
    scene = example()
    scene.ifc_project["validator"] = {"reader": object()}
    with pytest.raises(TypeError):
        model_fingerprint(scene)


def test_archive_is_closed_on_encoding_error(tmp_path, monkeypatch):
    from tests.test_delivery_document_digest import _paint
    scene = example()
    _paint(scene, tmp_path / "test.png", 0xff110032)
    opened = []
    reader = igz._read_document

    def inspect(*args, **kwargs):
        data, archive = reader(*args, **kwargs)
        opened.append(archive)
        return data, archive

    def reject(data):
        assert opened[0].fp is not None
        raise RuntimeError("encoding stopped")

    monkeypatch.setattr(igz, "_read_document", inspect)
    with pytest.raises(RuntimeError, match="encoding stopped"):
        with igz._review_document(scene, tmp_path / "model.igz", encode=reject):
            pytest.fail("encoding completed unexpectedly")
    assert len(opened) == 1 and opened[0].fp is None
