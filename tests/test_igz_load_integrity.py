# SPDX-License-Identifier: GPL-3.0-or-later
"""The window's progressive load must preserve metadata and placement identity."""
import json

import pytest
from PySide6.QtGui import QMatrix4x4

from core.group import Group
from core.scene import Scene
from formats import igz


def test_progress_cleanup_preserves_nested_metadata_on_resave(tmp_path):
    source = tmp_path / "source.fm"
    samples = list(range(65))
    scene = Scene()
    scene.plugin_data = {"samples": samples}
    scene.ifc_project = {"values": samples}
    # Ensure the scene and both metadata records cross the cleanup threshold.
    source.write_text(json.dumps({"igz_format": 1, "scene": {
        "groups": [{"name": str(n)} for n in samples],
        "plugin_data": scene.plugin_data, "ifc_project": scene.ifc_project,
    }}), encoding="utf8")
    loaded = Scene()
    igz.load_into(loaded, source, progress=lambda *_: None)
    target = tmp_path / "resaved.fm"
    igz.save_scene(loaded, target)
    reopened = Scene()
    igz.load_into(reopened, target)
    assert reopened.plugin_data == scene.plugin_data
    assert reopened.ifc_project == scene.ifc_project


@pytest.mark.parametrize("slot", ["groups", "kept_components"])
@pytest.mark.parametrize("proto", [-1, 0.5, False, 1])
def test_invalid_prototype_refused_before_replacing_scene(tmp_path, slot, proto):
    path = tmp_path / "invalid.fm"
    group = {"proto": proto, "xform": [int(i % 5 == 0) for i in range(16)]}
    path.write_text(json.dumps({"scene": {"protos": [{}], slot: [group]}}), encoding="utf8")
    scene = Scene()
    original = scene.document_id
    with pytest.raises(ValueError, match="prototype"):
        igz.load_into(scene, path)
    assert scene.document_id == original


@pytest.mark.parametrize("slot", ["groups", "kept_components"])
@pytest.mark.parametrize("child", [
    None, {"children": {}}, {"proto": 0}, {"xform": [1] * 16},
    {"proto": 0, "xform": []}, {"proto": 0, "xform": [1] * 17},
    {"proto": 0, "xform": "1" * 16}, {"axes": [1] * 15 + ["bad"]},
    *({"proto": 0, "xform": [1] * 15 + [value]}
      for value in (True, None, "1", 1e100, float("inf"), float("nan"))),
])
def test_invalid_nested_placement_keeps_active_document(tmp_path, slot, child):
    path = tmp_path / "invalid.fm"
    payload = {"protos": [{}], slot: [{"children": [child]}]}
    path.write_text(json.dumps({"scene": payload}), encoding="utf8")
    scene = Scene()
    original = scene.document_id
    group = Group(name="unsaved")
    scene.groups.append(group)
    with pytest.raises(ValueError):
        igz.load_into(scene, path)
    assert scene.document_id == original
    assert len(scene.groups) == 1 and scene.groups[0] is group


def test_overdeep_group_refused_instead_of_silently_losing_leaf(tmp_path):
    path = tmp_path / "nested.fm"
    group = {"name": "leaf"}
    for _ in range(32):
        group = {"children": [group]}
    scene = Scene()
    path.write_text(json.dumps({"scene": {"groups": [group]}}), encoding="utf8")
    igz.load_into(scene, path)
    leaf = scene.groups[0]
    for _ in range(32):
        leaf, = leaf.children
    assert leaf.name == "leaf"
    original = scene.document_id
    path.write_text(json.dumps({"scene": {"groups": [{"children": [group]}]}}), encoding="utf8")
    with pytest.raises(ValueError, match="depth"):
        igz.load_into(scene, path)
    assert scene.document_id == original


@pytest.mark.parametrize("slot", ["groups", "kept_components"])
@pytest.mark.parametrize("fmt", ["auto", "json"])
def test_group_depth_limit_roundtrips_and_preserves_original(tmp_path, slot, fmt):
    path = tmp_path / "nested.fm"
    scene = Scene()
    root = Group()
    if slot == "kept_components":
        root.xform = QMatrix4x4()
    getattr(scene, slot).append(root)
    leaf = root
    for _ in range(32):
        child = Group()
        leaf.children.append(child)
        leaf = child
    leaf.name = "leaf"
    igz.save_scene(scene, path, fmt=fmt)
    original = path.read_bytes()
    reopened = Scene()
    igz.load_into(reopened, path)
    group, = getattr(reopened, slot)
    for _ in range(32):
        group, = group.children
    assert group.name == "leaf"

    leaf.children.append(Group())
    with pytest.raises(ValueError, match="depth"):
        igz.save_scene(scene, path, fmt=fmt)
    assert path.read_bytes() == original


@pytest.mark.parametrize("kind", ["zip", "stream"])
@pytest.mark.parametrize("fail", [False, True])
def test_staged_writes_leave_an_existing_part_file_alone(tmp_path, kind, fail):
    path = tmp_path / "model.fm"
    sibling = tmp_path / "model.fm.part"
    sibling.write_bytes(b"another job")
    path.write_bytes(b"previous")

    def chunks():
        yield b"first"
        if fail:
            raise OSError("interrupted")
        yield b"second"

    def write():
        if kind == "stream":
            igz._write_stream_atomic(path, chunks())
        else:
            igz._write_container(path, "{}", {"blob": object() if fail else b"ok"})

    if fail:
        with pytest.raises(OSError if kind == "stream" else TypeError):
            write()
        assert path.read_bytes() == b"previous"
    else:
        write()
        assert path.read_bytes() != b"previous"
    assert sibling.read_bytes() == b"another job"
    assert set(tmp_path.iterdir()) == {path, sibling}
