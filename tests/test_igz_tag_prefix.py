# SPDX-License-Identifier: GPL-3.0-or-later
"""The binary geometry attribute table keeps the first exact JSON entry."""
import json

import numpy as np
import pytest
from PySide6.QtGui import QVector3D

from core import _native
from core.mesh import Face, Mesh, Vertex
from formats import igz


def _row(n, token=None, name="名"):
    tag = {"name": name, "id": n, "class": "IfcSpace"}
    if token is not None:
        tag["uid"] = token
    return {"ifc": tag}


def _mesh(rows):
    points = [Vertex(QVector3D(x, y, 0.)) for x, y in ((0, 0), (1, 0), (0, 1))]
    m = Mesh()
    for raw in rows:
        f = Face(points[:])
        f.attrs = raw
        m.faces.append(f)
    return m


def _stored(mesh):
    sink = {}
    meta = igz._pack_geometry(mesh, sink)
    dtype, shape, offset = meta["arrays"]["face_attr"]
    raw = sink[meta["member"]]
    ids = np.frombuffer(raw, dtype=dtype, count=shape[0], offset=offset)
    return json.dumps(meta["face_attrs"]), ids.tolist(), raw


def test_first_spelling_wins_even_if_keys_are_reordered():
    a = _row(2, "")
    b = {"ifc": dict(reversed(a["ifc"].items()))}
    rows = [a, b, _row(2), _row(3), _row(2, "0"), _row(2, "", "名\0"),
            _row(-2**63, "x"), _row(2**63 - 1, "x"), _row(2, "", "😀")]
    mesh = _mesh(rows * 36)
    saved = [json.dumps(f.attrs) for f in mesh.faces]
    table, ids = igz._simple_ifc_table(mesh.faces)
    assert ids.dtype == np.int32
    assert ids.tolist() == [0, 0, 1, 2, 3, 4, 5, 6, 7] * 36
    assert json.dumps(table) == json.dumps(rows[:1] + rows[2:])
    assert _stored(mesh)[:2] == (json.dumps(table), ids.tolist())
    assert [json.dumps(f.attrs) for f in mesh.faces] == saved
    table[0]["ifc"]["name"] = "later"
    assert a["ifc"]["name"] == "名"


class DictSubclass(dict):
    pass


@pytest.mark.parametrize("last", [
    _row(True), _row(3.0), _row(-0.), _row(2**63), _row(-(2**63)-1),
    _row(3, "\ud800"), _row(3, name="\udfff"),
    _row(3, name="\ud83d\ude00"), _row(3, token=2),
    {"ifc": {"id": 1, "name": "n"}}, {"ifc": {}}, {},
    {"ifc": dict(_row(1)["ifc"], delivery={"net": 1.1})},
    {"ifc": DictSubclass(_row(2)["ifc"])}, DictSubclass(_row(4)),
    dict(_row(1), color=[0, 1., 1]), {"unused": "a"}, {"ifc": None},
])
def test_unsupported_metadata_anywhere_keeps_full_ordered_write(last, monkeypatch):
    rows = [_row(i % 3) for i in range(278)] + [last]
    mesh = _mesh(rows)
    first, labels = _native.require().igz_tag_indices(mesh.faces, Face)
    assert first == [0, 1, 2]
    assert labels.tolist() == [i % 3 for i in range(278)]
    assert len(igz._simple_ifc_table(mesh.faces)[1]) == 278
    before = _stored(mesh)
    original = igz._attrs_key
    monkeypatch.setattr(igz, "_attrs_key", lambda x: original(x))
    assert _stored(mesh) == before


def test_complex_face_iteration_sees_later_changes():
    m = _mesh([_row(1) for _ in range(270)])

    class Changing(list):
        def __iter__(self):
            m.faces[-1].attrs["ifc"]["id"] = 2
            return super().__iter__()

    m.faces[1].loop = Changing(m.faces[1].loop)
    assert igz._simple_ifc_table(m.faces) is None
    assert m.faces[-1].attrs["ifc"]["id"] == 1
    assert _stored(m)[1] == [0]*269 + [1]


def test_invalid_final_key_still_reports_original_sort_failure():
    m = _mesh([_row(1) for _ in range(270)])
    m.faces[-1].attrs["ifc"][1] = "wrong key"
    with pytest.raises(TypeError):
        _stored(m)


@pytest.mark.parametrize("split", [0, 1, 255, 256, 257, 512])
def test_matches_first_entry_across_a_change_of_attributes(monkeypatch, split):
    rows = [_row(i % 5) for i in range(split)]
    rows += [dict(_row(0), layer="cut"), _row(2), _row(9), {}, _row(2)]
    mesh = _mesh(rows)
    plain = igz._simple_ifc_table(mesh.faces)
    if split >= 256:
        assert len(plain[1]) == split
    else:
        assert plain is None
    before = _stored(mesh)
    original = igz._attrs_key
    monkeypatch.setattr(igz, "_attrs_key", lambda x: original(x))
    assert _stored(mesh) == before


def test_prefix_does_not_snapshot_later_faces_or_alias_earlier_tags():
    m = _mesh([_row(1) for _ in range(261)])
    last = m.faces[-1]

    class EditLater(list):
        def __iter__(self):
            m.faces[0].attrs["ifc"]["id"] = 7
            last.attrs["ifc"]["id"] = 3
            m.faces.append(Face(last.loop))
            return super().__iter__()

    m.faces[259].loop = EditLater(m.faces[259].loop)
    table, indices, _ = _stored(m)
    assert json.loads(table) == [_row(1), _row(3)]
    assert indices == [0] * 260 + [1, -1]
    assert m.faces[0].attrs["ifc"]["id"] == 7
