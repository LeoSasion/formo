# SPDX-License-Identifier: GPL-3.0-or-later
"""Ordinary active edges keep their order and the first editable radial face."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native
from core.group import Group
from core.mesh import Edge, Face, Vertex, standard_edge_reads
from scripts import formo_workbench as wb


def _fill(doc):
    mesh = doc.scene.mesh
    for i in range(256):
        x = i * 2.
        mesh.add_face([V(x, -0., 0.), V(x+1, 0., 0.), V(x+1, 1., 0.), V(x, 1., 0.)])
    assert len(mesh.edges) == 1024
    return mesh


@pytest.fixture
def doc():
    d = wb.Document()
    try:
        _fill(d)
        yield d
    finally:
        d.close()


def _packed(edges):
    return [e for e in list.__iter__(edges) if type(e) is _native.require().ActiveEdges]


@pytest.mark.parametrize("grouped", [False, True])
def test_private_reply_and_revision_conflict_are_byte_exact(doc, grouped):
    mesh = doc.scene.mesh
    first, second, third = mesh.faces[:3]
    first.attrs["hidden"] = True
    a, b = mesh.edges[4:6]
    a.faces = [first, third, second, third]
    b.faces = []
    doc.face_ids[third] = '面"\n\ud800'
    doc.edge_ids[a] = '边"\n\udfff'
    if grouped:
        group = Group()
        group.mesh.add_face([V(), V(3., 0., 0.), V(0., 3., 0.)])
        doc.scene.groups = [group]
    plain = doc.snapshot("s")
    ordinary = plain["mesh"]["edges"]
    assert type(ordinary) is list
    assert ordinary[4]["object"] == doc.face_ids[third]
    assert ordinary[5]["object"] is None
    private = doc.snapshot("s", _wire=True)
    edges = private["mesh"]["edges"]
    run, = _packed(edges)
    assert len(edges) == len(ordinary)
    assert doc.loose_sizes[1] == len(mesh.edges)
    expected = wb._compact_json(plain).encode()
    assert wb._snapshot_json(private) == expected
    assert _packed(edges) == [run]
    assert wb._compact_json({"conflict": private}) == wb._compact_json({"conflict": plain})
    assert not _packed(edges) and edges[:] == ordinary
    run.rows()[4]["points"].clear()
    assert run.rows()[4] == ordinary[4]
    assert wb._snapshot_json(private) == expected


@pytest.mark.parametrize("variant", ["loose", "curve", "hidden", "soft", "radial", "restore", "id"])
def test_unrepresentable_edge_preserves_complete_reply(doc, variant):
    mesh = doc.scene.mesh
    last = mesh.edges[-1]
    if variant == "loose":
        mesh.add_edge(V(4., 3., 0.), V(4., 4., 0.))
    elif variant == "curve":
        last.curve = 12
    elif variant == "radial":
        last.faces = tuple(last.faces)
    elif variant == "restore":
        doc.restore_edge_ids[last] = "previous"
    elif variant == "id":
        doc.face_ids[last.faces[0]] = 943
    else:
        setattr(last, variant, True)
    private = doc.snapshot("s", _wire=True)
    assert not _packed(private["mesh"]["edges"])
    ordinary = doc.snapshot("s")
    assert wb._snapshot_json(private) == wb._compact_json(ordinary).encode()


def test_custom_readers_keep_visit_order(doc, monkeypatch):
    edges = doc.scene.mesh.edges
    original = Edge.a
    calls = []

    def read(edge):
        calls.append(edge)
        if len(calls) == 5:
            raise RuntimeError("read endpoint")
        return original.__get__(edge)

    monkeypatch.setattr(Edge, "a", property(read))
    with pytest.raises(RuntimeError, match="read endpoint"):
        doc.snapshot("s", _wire=True)
    assert calls == edges[:5]


@pytest.mark.parametrize("cls", [Vertex, Face, Edge])
def test_guard_never_probes_custom_hash(cls, monkeypatch):
    class Reader:
        def __get__(self, entity, owner):
            raise RuntimeError("descriptor")

    monkeypatch.setattr(cls, "__hash__", Reader())
    assert not standard_edge_reads()


def test_document_reader_failure_preserves_order():
    calls = []

    class Observed(wb.Document):
        def __getattribute__(self, key):
            if key == "restore_edge_ids":
                calls.append(key)
                if len(calls) == 3:
                    raise LookupError("seam lookup")
            return super().__getattribute__(key)

    d = Observed()
    try:
        _fill(d)
        calls.clear()
        with pytest.raises(LookupError, match="seam lookup"):
            d.snapshot("s", _wire=True)
        assert len(calls) == 3
    finally:
        d.close()


def test_declined_batch_reads_the_edge_list_once_per_original_visit(doc, monkeypatch):
    mesh = doc.scene.mesh
    mesh.edges[-1].faces = tuple(mesh.edges[-1].faces)
    doc.snapshot("s")
    original = mesh.edges
    reads = []

    def observe(self):
        if self is mesh:
            reads.append(len(original))
        return vars(self)["edges"]

    monkeypatch.setattr(type(mesh), "edges", property(observe), raising=False)
    plain = doc.snapshot("s")
    before = reads.copy()
    reads.clear()
    private = doc.snapshot("s", _wire=True)
    assert not _packed(private["mesh"]["edges"])
    assert reads == before and before
    assert wb._snapshot_json(private) == wb._compact_json(plain).encode()


def test_missing_slot_still_fails_at_the_bad_edge(doc):
    edge = doc.scene.mesh.edges[-1]
    del edge.v1
    for wire in (False, True):
        with pytest.raises(AttributeError, match="v1"):
            doc.snapshot("s", _wire=wire)
