# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Seekable scratch storage for one large IGZ save, never a document cache."""
import json
import tempfile
from json.encoder import encode_basestring_ascii

from core._native import native

_CHUNK = 1024 * 1024
_COMPACT = json.JSONEncoder(separators=(",", ":"), allow_nan=False).encode


class Fragment:
    """An immutable byte range; the owning save closes the scratch file."""

    def __init__(self, stream, offset, size):
        self.stream, self.offset, self.size = stream, offset, size

    def chunks(self):
        offset, remaining = self.offset, self.size
        while remaining:
            data = self.stream._read(offset, min(_CHUNK, remaining))
            if not data:
                raise OSError("Truncated IGZ scratch data")
            yield data
            offset += len(data)
            remaining -= len(data)


class SaveStream:
    """Keep geometry blocks and completed mesh JSON on disk, one mesh at a time."""

    def __init__(self):
        self.file = tempfile.TemporaryFile()
        self._plan_encoder = native.IgzPlanEncoder()
        self._end = self._cursor = 0
        self.geometry = {}
        self.blobs = {}
        self.resolved = {}
        self.missing = 0

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.file.close()

    def __len__(self):
        return len(self.geometry)

    def __iter__(self):
        return iter(self.geometry)

    def __getitem__(self, member):
        return Fragment(self, *self.geometry[member])

    def __setitem__(self, member, data):
        start = self._end
        self._append(data)
        self.geometry[member] = (start, self._end - start)

    def _read(self, offset, length):
        if self._cursor != offset:
            self.file.seek(offset)
        data = self.file.read(length)
        self._cursor = offset + len(data)
        return data

    def _append(self, data):
        if self._cursor != self._end:
            self.file.seek(self._end)
        size = self.file.write(data)
        expected = len(data) if isinstance(data, (bytes, bytearray)) else memoryview(data).nbytes
        if size != expected:
            raise OSError("Incomplete IGZ scratch write")
        self._cursor = self._end = self._end + size

    def store(self, chunks):
        # A document can read existing ranges of this SAME file while being
        # appended. Most reads and writes within each phase are sequential.
        start = self._end
        pending = bytearray()
        for chunk in chunks:
            pending.extend(chunk)
            if len(pending) >= _CHUNK:
                self._append(pending)
                pending.clear()
        if pending:
            self._append(pending)
        return Fragment(self, start, self._end - start)

    def json(self, value):
        # A small mesh already fits in the encoder's single batch.
        # Keep its delimiters and write the bytes without a token buffer.
        if type(value) in (list, tuple) and len(value) <= 256:
            data = _COMPACT(value).encode("utf-8")
            start = self._end
            self._append(data)
            return Fragment(self, start, len(data))
        return self.store(plain_json_chunks(value))

    def unpainted(self, plan):
        data, split = self._plan_encoder.members(
            plan.pos, plan.edges, plan.soft.view("u1"), plan.hidden.view("u1"),
            plan.corners, plan.ring_sizes, plan.ring_counts)
        start = self._end
        self._append(data)
        return {"edges": Fragment(self, start, split),
                "faces": Fragment(self, start + split, len(data) - split)}

    def document(self, value):
        return self.store(json_chunks(value))


def plain_json_chunks(value):
    """Encode completed mesh records in bounded batches with the C encoder.

    The largest batch is 256 faces/attributes/edges, rather than a complete
    scene or mesh. This preserves stdlib float/escaping semantics without a
    Python generator call for every coordinate and attribute scalar.
    """
    if isinstance(value, dict):
        yield b"{"
        for i, (key, item) in enumerate(value.items()):
            if i:
                yield b","
            header = _COMPACT({key: None})
            yield header[1:-5].encode("utf-8")
            yield from plain_json_chunks(item)
        yield b"}"
    elif isinstance(value, (list, tuple)):
        yield b"["
        for start in range(0, len(value), 256):
            if start:
                yield b","
            batch = _COMPACT(value[start:start + 256])
            yield batch[1:-1].encode("utf-8")
        yield b"]"
    else:
        yield _COMPACT(value).encode("utf-8")


def json_chunks(value):
    """Compact stdlib JSON with already-encoded mesh ranges spliced verbatim.

    Scalar lists use the C encoder together (matrices, coordinates, colours).
    Dictionaries/lists of records stay incremental. No float formatting or
    escaping is reimplemented here; allow_nan=False retains the strict writer.
    """
    if isinstance(value, Fragment):
        yield from value.chunks()
    elif isinstance(value, dict):
        yield b"{"
        for i, (key, item) in enumerate(value.items()):
            if isinstance(key, str):
                header = encode_basestring_ascii(key) + ":"
            else:
                # Let the stdlib convert supported non-string keys and reject
                # unsupported ones, exactly as for the complete document.
                header = _COMPACT({key: None})[1:-5]
            if i:
                header = "," + header
            # A typical group has its name, uid and several fragments.
            # Keep the same scalar encoder but emit fewer separate tokens.
            if type(item) is str:
                yield (header + encode_basestring_ascii(item)).encode("utf-8")
            else:
                yield header.encode("utf-8")
                if isinstance(item, Fragment):
                    yield from item.chunks()
                else:
                    yield from json_chunks(item)
        yield b"}"
    elif isinstance(value, (list, tuple)) and any(
            isinstance(v, (dict, list, tuple, Fragment)) for v in value):
        yield b"["
        for i, item in enumerate(value):
            if i:
                yield b","
            yield from json_chunks(item)
        yield b"]"
    else:
        yield _COMPACT(value).encode("utf-8")
