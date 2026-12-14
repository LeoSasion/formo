# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Large saves retain the exact legacy JSON/ZIP bytes with bounded scratch reads."""
import io
import json
import tracemalloc
import zipfile

import pytest

from core.scene import Scene
from formats import igz, igz_stream
from tests.test_igz_format3 import _scene


class _RetainedStream(dict):
    """Reference: keep mesh dictionaries/blobs, encode the whole JSON in one call."""

    def __init__(self):
        super().__init__()
        self.blobs, self.resolved, self.missing = {}, {}, 0

    def __enter__(self):
        return self

    def __exit__(self, *args):
        pass

    def json(self, value):
        return value

    def document(self, value):
        return json.dumps(value, separators=(",", ":"), allow_nan=False)


def _old_container(path, doc, blobs, fast=False, deflated=None):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as archive:
        for member, data, compression in [
            (igz._DOC_ENTRY, doc, zipfile.ZIP_DEFLATED),
            *((m, deflated[m], zipfile.ZIP_DEFLATED) for m in sorted(deflated or ())),
            *((m, blobs[m], zipfile.ZIP_STORED) for m in sorted(blobs)),
        ]:
            info = zipfile.ZipInfo(member, date_time=igz._ZIP_EPOCH)
            info.compress_type = compression
            archive.writestr(info, data, compresslevel=1 if fast else None)
    path.write_bytes(buf.getvalue())


@pytest.mark.parametrize("binary", [False, True])
def test_full_save_matches_retained_json_and_original_zip(tmp_path, monkeypatch, binary):
    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
    monkeypatch.setattr(igz, "_BULK_MIN", 1 if binary else 10**9)
    scene = _scene(tmp_path)
    scene.plugin_data = {"unicode": {7: ["é", "\\\"\n", -0.0, 1e-20]}}
    before, after = tmp_path / "before.igz", tmp_path / "after.igz"
    result = igz.save_scene(scene, after)
    with monkeypatch.context() as m:
        m.setattr(igz_stream, "SaveStream", _RetainedStream)
        m.setattr(igz, "_write_container", _old_container)
        assert igz.save_scene(scene, before) == result
    assert before.read_bytes() == after.read_bytes()
    # Neither embedding nor spooling mutates the scene's texture paths.
    assert "path" in scene.mesh.faces[0].attrs["texture"]
    loaded = Scene()
    igz.load_into(loaded, after)
    assert loaded.groups[0].mesh is loaded.groups[1].mesh


def test_json_fragments_match_stdlib_and_can_read_their_own_spool():
    leaf = {7: [None, True, False, -0.0, 1e-200, "é\\\"\n"], None: "null key"}
    with igz_stream.SaveStream() as stream:
        fragment = stream.json(leaf)
        actual = stream.document({"nested": [fragment, {"again": fragment}]})
        expected = {"nested": [leaf, {"again": leaf}]}
        assert b"".join(actual.chunks()) == json.dumps(
            expected, separators=(",", ":"), allow_nan=False).encode()


def test_many_completed_meshes_do_not_accumulate_encoded_bytes():
    tracemalloc.start()
    try:
        with igz_stream.SaveStream() as stream:
            fragments = [stream.json(["x" * 1024] * 1024) for _ in range(20)]
            assert sum(f.size for f in fragments) > 20_000_000
            _current, peak = tracemalloc.get_traced_memory()
            assert peak < 5_000_000
            assert all(len(chunk) <= igz_stream._CHUNK
                       for chunk in fragments[0].chunks())
    finally:
        tracemalloc.stop()


@pytest.mark.parametrize("error", [OSError, RuntimeError, KeyboardInterrupt])
def test_write_failure_preserves_old_file_and_closes_scratch(tmp_path, monkeypatch, error):
    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
    monkeypatch.setattr(igz, "_BULK_MIN", 1)
    path = tmp_path / "old.igz"
    path.write_bytes(b"original document")
    opened = []
    original = igz_stream.tempfile.TemporaryFile

    def temporary_file(*args, **kwargs):
        result = original(*args, **kwargs)
        opened.append(result)
        return result

    def fail(*args, **kwargs):
        raise error("injected write failure")

    monkeypatch.setattr(igz_stream.tempfile, "TemporaryFile", temporary_file)
    monkeypatch.setattr(zipfile._ZipWriteFile, "write", fail)
    with pytest.raises(error, match="injected"):
        igz.save_scene(_scene(tmp_path), path)
    assert path.read_bytes() == b"original document"
    assert not path.with_name(path.name + ".part").exists()
    assert opened and all(f.closed for f in opened)


def test_missing_texture_is_counted_once_across_spooled_meshes(tmp_path, monkeypatch):
    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
    scene = _scene(tmp_path)
    for group in scene.groups:
        group.mesh.faces[0].attrs["texture"] = {"path": "/absent-r5c.png"}
    assert igz.save_scene(scene, tmp_path / "missing.igz") == {"embedded": 1, "missing": 1}


def test_nonfinite_fragment_preserves_existing_document(tmp_path, monkeypatch):
    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
    scene = _scene(tmp_path)
    scene.groups[-1].mesh.vertices[0].position.setX(float("nan"))
    path = tmp_path / "old.igz"
    path.write_bytes(b"original")
    with pytest.raises(igz.NonFiniteDocumentError):
        igz.save_scene(scene, path)
    assert path.read_bytes() == b"original"
    assert not path.with_name(path.name + ".part").exists()


@pytest.mark.parametrize("large", [False, True])
def test_the_thumbnail_rides_in_small_and_streamed_saves(tmp_path, monkeypatch, large):
    # The merge of #1145 met the document thumbnail (thumbnail.png) that
    # landed meanwhile: the streamed path must carry it too, and the count
    # of embedded textures must not include it.
    from PySide6.QtCore import QBuffer, QIODevice
    from PySide6.QtGui import QImage
    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0 if large else 10**12)
    img = QImage(8, 8, QImage.Format_RGB32)
    img.fill(0x336699)
    buf = QBuffer()
    buf.open(QIODevice.WriteOnly)
    img.save(buf, "PNG")
    png = bytes(buf.data())
    path = tmp_path / "thumb.igz"
    plain = igz.save_scene(_scene(tmp_path), tmp_path / "plain.igz")
    result = igz.save_scene(_scene(tmp_path), path, thumbnail=png)
    assert result == plain
    assert igz.read_thumbnail(path) == png


def test_reordered_fragments_and_interleaved_reads(monkeypatch):
    from array import array

    monkeypatch.setattr(igz_stream, "_CHUNK", 31)
    with igz_stream.SaveStream() as stream:
        values = [[i, "面" * i, -0.] for i in range(1, 20)]
        records = [stream.json(v) for v in values]
        stream['mesh.bin'] = b'1234' * 19
        words = array("i", (1, 2, -3))
        stream['words.bin'] = memoryview(words)
        stream['empty.bin'] = b''
        iterator = stream['mesh.bin'].chunks()
        first = next(iterator)
        order = [15, 17, 15, 0, 4, 1, 18, 12, 8]
        saved = stream.document([records[i] for i in order])
        assert first + b''.join(iterator) == b'1234' * 19
        stream['tail.bin'] = b'done'
        assert b''.join(stream['empty.bin'].chunks()) == b''
        assert b''.join(stream['words.bin'].chunks()) == words.tobytes()
        assert b''.join(stream['tail.bin'].chunks()) == b'done'
        expected = json.dumps([values[i] for i in order], separators=(",", ":"), allow_nan=False)
        assert b''.join(saved.chunks()) == expected.encode()
        assert b''.join(stream.document([saved, saved]).chunks()) == (
            '[' + expected + ',' + expected + ']').encode()


def test_sequential_fragments_seek_once_per_phase(monkeypatch):
    class CountSeeks(io.BytesIO):
        seeks = 0

        def seek(self, *args):
            self.seeks += 1
            return super().seek(*args)

    file = CountSeeks()
    monkeypatch.setattr(igz_stream.tempfile, "TemporaryFile", lambda: file)
    with igz_stream.SaveStream() as stream:
        records = [stream.json([i, -0.]) for i in range(512)]
        assert file.seeks == 0
        doc = stream.document(records)
        assert file.seeks <= 2
        assert json.loads(b''.join(doc.chunks())) == [[i, -0.] for i in range(512)]
        assert file.seeks <= 3
    assert file.closed


@pytest.mark.parametrize("n", [0, 1, 255, 256, 257, 1025])
def test_batch_boundaries_keep_exact_compact_bytes(n):
    values = [{6: [i, -0., 1e-25, True, None, "图\\层"]} for i in range(n)]
    with igz_stream.SaveStream() as stream:
        expected = json.dumps(values, separators=(",", ":"), allow_nan=False).encode()
        for item in (values, tuple(values)):
            assert b"".join(stream.json(item).chunks()) == expected


def test_reject_partial_scratch_writes_and_close(monkeypatch):
    class ShortWrite(io.BytesIO):
        def write(self, data):
            return super().write(data[:-1])

    file = ShortWrite()
    monkeypatch.setattr(igz_stream.tempfile, "TemporaryFile", lambda: file)
    with pytest.raises(OSError, match="Incomplete IGZ scratch write"):
        with igz_stream.SaveStream() as stream:
            stream.json([1])
    assert file.closed


@pytest.mark.parametrize("key", ["图层", 15, None, True, 6.5, -0.])
def test_compact_headers_keep_escaping_and_non_string_keys(key):
    special = "\U00010000\u0000\ud800\\\"\r\n"
    values = {key: special, "line": [special, 0.125], "quoted\n": {key: special}}
    with igz_stream.SaveStream() as stream:
        fragment = stream.json([values])
        target = stream.document({"embedded": fragment, "entry": values})
        wanted = {"embedded": [values], "entry": values}
        expected = json.dumps(wanted, separators=(",", ":"), allow_nan=False).encode()
        assert b"".join(target.chunks()) == expected
        with pytest.raises(TypeError):
            stream.document({(1, 2): special})
        with pytest.raises(ValueError):
            stream.document({float("nan"): special})


@pytest.mark.parametrize("bad", [False, True])
def test_large_untextured_json_rejects_nonfinite_metadata(tmp_path, monkeypatch, bad):
    import gc
    from PySide6.QtGui import QVector3D

    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
    monkeypatch.setattr(igz_stream, "_CHUNK", 53)
    scene = Scene()
    scene.mesh.add_edge(QVector3D(), QVector3D(1, 2, 3))
    scene.ifc_project = {f"项{i}": ["名字", -0., 1e-5] for i in range(40)}
    if bad:
        scene.ifc_project["tail"] = [float("inf")]
    path = tmp_path / "model.igz"
    path.write_bytes(b"last good version")
    before = gc.isenabled()
    if bad:
        with pytest.raises(igz.NonFiniteDocumentError) as caught:
            igz.save_scene(scene, path)
        assert caught.value.where.endswith("ifc_project › tail[0]")
        assert path.read_bytes() == b"last good version"
    else:
        assert igz.save_scene(scene, path) == {"embedded": 0, "missing": 0}
        payload = json.loads(path.read_bytes())
        assert payload["igz_format"] == 1
        assert payload["scene"]["ifc_project"] == scene.ifc_project
        expected = json.dumps(payload, separators=(",", ":"), allow_nan=False)
        assert path.read_bytes() == expected.encode("utf-8")
    assert not path.with_name(path.name + ".part").exists()
    assert gc.isenabled() == before
