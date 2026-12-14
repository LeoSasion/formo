# SPDX-License-Identifier: GPL-3.0-or-later
"""Watermark metadata stays independent of editor and render payloads."""
from dataclasses import asdict, replace
from hashlib import sha256
from types import SimpleNamespace

from core.watermark import Watermark
from scripts import workbench_appearance as appearance


def test_storage_and_editor_entries_are_fresh_and_recursive():
    from dataclasses import dataclass

    mark = Watermark("beam", "橡木", "aW1hZ2U=", create_mask=True)
    plain = mark.to_dict()
    plain["image"] = ""
    assert list(mark.to_dict().items()) == list(asdict(mark).items())
    mutable = replace(mark, name=["old"])
    row = mutable.to_dict()
    row["name"].append("changed")
    assert mutable.name == ["old"]

    @dataclass(frozen=True)
    class Extended(Watermark):
        custom: int = 7

    ext = Extended("a", "name", "YWJj")
    assert ext.to_dict()["custom"] == 7
    mutable.name.append("another")
    assert mutable.to_dict()["name"] == ["old", "another"]

def test_frozen_image_digest_survives_metadata_edits_not_image_changes():
    mark = Watermark("logo", "方墨", "YWJj")
    style = SimpleNamespace(watermarks=[mark], watermarks_visible=True)
    row = appearance._watermark_values(style)["watermarks"][0]
    assert "image" not in row and not row["create_mask"]
    assert row["image_key"] == sha256(b"YWJj").hexdigest()
    row.update(name="edited", image_key=None)
    style.watermarks_visible = False
    next_row = appearance._watermark_values(style)["watermarks"][0]
    assert next_row["name"] == "方墨"
    assert next_row["image_key"] == sha256(b"YWJj").hexdigest()
    assert "image_key" not in mark.to_dict()
    assert "create_mask" not in mark.to_dict()
    style.watermarks[0] = replace(mark, image="MTIzNA==", create_mask=True)
    changed = appearance._watermark_values(style)["watermarks"][0]
    assert changed["create_mask"]
    assert changed["image_key"] == sha256(b"MTIzNA==").hexdigest()
    assert style.watermarks[0].to_dict() == asdict(style.watermarks[0])
