# SPDX-License-Identifier: GPL-3.0-or-later
"""Deferred STL output must remain identical to the editable IGZ walk."""
import struct

import numpy as np
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native
from core.group import Group
from core.mesh import DeferredMesh
from core.scene import Scene
from formats import igz, stl
from scripts import formo_workbench as wb


def _parts(tmp_path, monkeypatch, binary):
    if _native.qt_hypot() is None:
        pytest.skip("need the platform length kernel")
    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0 if binary else 100_000)
    monkeypatch.setattr(igz, "_BULK_MIN", 1)
    s = Scene()
    for i in range(4):
        g = Group(name=f"wall {i}")
        g.mesh.add_face([V(i, 0, 0), V(i, 4, 0), V(i+1, 4, 0), V(i+1, 0, 0)])
        s.groups.append(g)
    path = tmp_path / "walls.fm"
    igz.save_scene(s, path)
    return wb.Document(path, path.name)


@pytest.mark.parametrize("binary", [False, True])
def test_rejected_parent_does_not_emit_children_twice(tmp_path, monkeypatch, binary):
    doc = _parts(tmp_path, monkeypatch, binary)
    try:
        doc.snapshot("test")
        s = doc.scene
        g = s.groups[0]
        assert type(g.mesh) is DeferredMesh
        plan = vars(g.mesh)["_deferred_plan"]
        plan.pos[1, 1] = 4. + 2.**-45
        child = Group(name="pin")
        child.mesh.add_face([V(8, 0, 0), V(9, 0, 0), V(8, 1, 0)])
        g.children.append(child)
        out = tmp_path / "walls.stl"
        stl.save_stl(s, out)
        written = out.read_bytes()
        assert struct.unpack_from("<I", written, 80)[0] == 9
        s.entity_visible = s.entity_visible
        stl.save_stl(s, out)
        assert out.read_bytes() == written
    finally:
        doc.close()


def test_binary_build_callback_before_the_first_reply(tmp_path, monkeypatch):
    doc = _parts(tmp_path, monkeypatch, True)
    try:
        mesh = doc.scene.groups[0].mesh
        data = vars(mesh)
        build = data["_deferred_build_from_plan"]
        calls = []

        def custom(m, plan):
            build(m, plan)
            calls.append(m)
            m.faces.clear()

        data["_deferred_build_from_plan"] = custom
        doc.snapshot("test")
        p = tmp_path / "changed.stl"
        stl.save_stl(doc.scene, p)
        assert calls == [mesh]
        assert struct.unpack_from("<I", p.read_bytes(), 80)[0] == 6
    finally:
        doc.close()


def _change(m, field):
    data = vars(m)
    plan, src = data["_deferred_plan"], data["_deferred_source"]
    if field == "corners":
        plan.corners[1] = len(plan.pos)
    elif field == "negative":
        plan.corners[2] = -1
    elif field == "order":
        plan.corners[:] = np.roll(plan.corners, 1)
    elif field == "strides":
        plan.pos = plan.pos[::-1]
    elif field == "position":
        plan.pos = plan.pos.astype("f4")
    elif field == "rings":
        plan.ring_counts[0] = 2
    elif field == "indices":
        plan.edges = plan.edges.astype("f8")
    elif field == "offset":
        plan.ef_start = plan.ef_start[:1]
    elif field == "incidence":
        plan.ef_face[0] = 3
    elif field == "attribute":
        src["face_attr"] = np.full_like(src["face_attr"], 7)
    elif field == "mask":
        src["face_attr"] = src["face_attr"][:0]
    elif field == "style":
        src["meta"]["face_attrs"] = [None]
        src["face_attr"] = np.zeros_like(src["face_attr"])
    else:
        raise AssertionError(field)


@pytest.mark.parametrize("binary", [False, True])
@pytest.mark.parametrize("field", ["corners", "negative", "order", "strides", "position",
                                   "rings", "indices", "offset", "incidence", "attribute",
                                   "mask", "style"])
def test_an_edited_array_uses_the_same_rows_or_error(tmp_path, monkeypatch, binary, field):
    def attempt(live):
        doc = _parts(tmp_path, monkeypatch, binary)
        try:
            doc.snapshot("test")
            s = doc.scene
            m = s.groups[0].mesh
            assert type(m) is DeferredMesh
            _change(m, field)
            if live:
                s.entity_visible = s.entity_visible
            out = tmp_path / "same.stl"
            out.write_bytes(b"preserved")
            error = None
            try:
                stl.save_stl(s, out)
            except (TypeError, ValueError, IndexError, AttributeError) as exc:
                error = type(exc), str(exc)
            return error, out.read_bytes()
        finally:
            doc.close()

    assert attempt(False) == attempt(True)

@pytest.mark.parametrize("kind", ["metadata", "edges", "vertices", "source", "sequential",
                                  "face_attr", "offsets"])
def test_a_live_builder_is_not_sampled_twice_or_skipped(tmp_path, monkeypatch, kind):
    def snapshot(live):
        doc = _parts(tmp_path, monkeypatch, False)
        try:
            doc.snapshot("test")
            s = doc.scene
            mesh = s.groups[-1].mesh
            data = vars(mesh)
            plan, src = data["_deferred_plan"], data["_deferred_source"]
            seen = []

            def tick():
                seen.append("read")
                s.groups[0].mesh.faces[0].loop[0].position.setZ(1.25 * len(seen))

            class List(list):
                def __bool__(self):
                    tick()
                    return bool(len(self))

                def extend(self, it):
                    tick()
                    return super().extend(it)

                def append(self, x):
                    tick()
                    super().append(x)

            class Array(np.ndarray):
                def tolist(self):
                    tick()
                    return super().tolist()

                def __len__(self):
                    tick()
                    return super().__len__()

            if kind == "metadata":
                src["meta"]["face_attrs"] = List()
            elif kind in ("edges", "vertices"):
                data[kind] = List()
            elif kind == "sequential":
                src["sequential"] = List()
            elif kind == "source":
                src["sequential"] = False
                src["edges"] = src["edges"].view(Array)
            elif kind == "face_attr":
                src["face_attr"] = src["face_attr"].view(Array)
            else:
                plan.ef_start = plan.ef_start.view(Array)
            if live:
                s.entity_visible = s.entity_visible
            out = tmp_path / "model.stl"
            stl.save_stl(s, out)
            assert seen
            return len(seen), out.read_bytes()
        finally:
            doc.close()

    assert snapshot(False) == snapshot(True)
