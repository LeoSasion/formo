# SPDX-License-Identifier: GPL-3.0-or-later
"""Dense tagged cylinders must keep every wall, including after another push."""
from collections import Counter

import pytest
from PySide6.QtGui import QVector3D as V

from core._native import native
from core.orient import is_closed
from scripts import formo_workbench as wb


def _circle(doc, n, normal=(0, 0, 1), rim=(1, 0, 0), center=(0, 0, 0)):
    doc.command(dict(op="circle", center=list(center), normal=list(normal),
                     rim=[x + y for x, y in zip(center, rim)], sides=n))
    face, = doc.scene.mesh.faces
    return face


def _push(doc, face, distance, keep=False):
    doc.snapshot("dense", prototypes=True)
    mesh = doc.scene.mesh
    before = mesh.capture_state()
    count = len(doc.history.undo_stack)
    doc.command(dict(op="push_pull", id=doc.face_ids[face], height=distance, keep_base=keep))
    assert len(doc.history.undo_stack) == count + 1 and not doc.history.redo_stack
    after = mesh.capture_state()
    assert after != before
    doc.command(dict(op="undo"))
    assert mesh.capture_state() == before
    doc.command(dict(op="redo"))
    assert mesh.capture_state() == after


def _check(mesh, n, axis, height):
    assert (len(mesh.vertices), len(mesh.edges), len(mesh.faces)) == (2*n, 3*n, n+2)
    assert is_closed(mesh)
    assert Counter(len(f.loop) for f in mesh.faces) == {4: n, n: 2}
    assert all(not f.hole_loops for f in mesh.faces)
    bottom, top = sorted((f for f in mesh.faces if len(f.loop) == n),
                         key=lambda f: V.dotProduct(axis, f.loop[0].position))
    assert V.dotProduct(bottom.normal(), axis) < -.999
    assert V.dotProduct(top.normal(), axis) > .999
    for cap in (bottom, top):
        for a, b in zip(cap.loop, cap.loop[1:] + cap.loop[:1]):
            edge = mesh.find_edge(a, b)
            assert edge.curve is not None and not edge.soft and not edge.hidden
            assert cap in edge.faces
    groups = Counter(e.curve for e in mesh.edges)
    assert groups.pop(None) == n and sorted(groups.values()) == [n, n]
    for e in mesh.edges:
        assert len(e.faces) == 2 and e.faces[0] is not e.faces[1]
        assert e.soft == (e.curve is None)
        if e.soft:
            assert all(len(f.loop) == 4 for f in e.faces)
            delta = e.v1.position - e.v0.position
            assert abs(V.dotProduct(axis, delta)) == pytest.approx(height, abs=3e-5)
            assert V.crossProduct(axis, delta).length() < 3e-5
    return top


@pytest.mark.parametrize("n", [512, 570, 574, 600, 628, 629, 768, 1024])
def test_stitch_keeps_curve_outline_and_softens_every_side_seam(n):
    doc = wb.Document()
    try:
        face = _circle(doc, n)
        _push(doc, face, .35)
        _check(doc.scene.mesh, n, V(0, 0, 1), .35)
    finally:
        doc.close()


@pytest.mark.parametrize("normal,rim,h,keep,origin", [
    ((0, 0, 1), (1, 0, 0), .35, False, (0, 0, 0)),
    ((0, 0, 1), (1, 0, 0), -.35, False, (0, 0, 0)),
    ((0, 0, 1), (.2, .7, 0), .35, True, (23, -7, 3)),
    ((1, 0, 0), (0, 1, 0), .35, False, (0, 0, 0)),
    ((0, 1, 0), (0, 0, 1), .35, False, (0, 0, 0)),
    ((1, 2, 3), (2, -1, 0), .35, False, (0, 0, 0)),
])
def test_extend_shrink_reopen_and_push_again(tmp_path, normal, rim, h, keep, origin):
    path = tmp_path / "cylinder.igz"
    n = 768
    doc = wb.Document()
    try:
        face = _circle(doc, n, normal, rim, origin)
        axis = face.normal().normalized() * (1 if h > 0 else -1)
        _push(doc, face, h, keep)
        top = _check(doc.scene.mesh, n, axis, .35)
        _push(doc, top, .25)
        top = _check(doc.scene.mesh, n, axis, .60)
        _push(doc, top, -.1)
        _check(doc.scene.mesh, n, axis, .5)
        path.write_bytes(doc.recovery_download())
    finally:
        doc.close()
    doc = wb.Document(path, path.name)
    try:
        top = _check(doc.scene.mesh, n, axis, .5)
        _push(doc, top, .25)
        _check(doc.scene.mesh, n, axis, .75)
    finally:
        doc.close()


def test_proof_rejects_partial_tags_reused_edges_and_substitutions(monkeypatch):
    query = native.pushpull_cylinder_risers
    seen = []

    def inspect(mesh, new_faces, base, commands, cap_cmd):
        args = mesh, new_faces, base, commands, cap_cmd
        good = query(*args)
        assert len(good) == 768 and not any(e.soft for e in good)
        assert not query(mesh, new_faces - {cap_cmd.face}, base, commands, cap_cmd)
        assert not query(mesh, new_faces, base, commands, None)
        rim = mesh.find_edge(base.loop[0], base.loop[1])
        for obj, key, value in [
            (rim, "curve", None),
            (rim, "curve", rim.curve + 17),
            (commands[0], "_owned", False),
            (commands[-1], "face", commands[-2].face),
            (commands[-1], "vertices", [V(1, 1, 0)] + commands[-1].vertices[1:]),
            (base, "hole_loops", [base.loop[:3]]),
            (good[0], "faces", [base, cap_cmd.face]),
            (good[0], "faces", good[0].faces + [base]),
            (good[0], "v0", good[1].v0),
            (mesh, "vertices", mesh.vertices[:-1] + [mesh.vertices[0]]),
            (mesh, "edges", mesh.edges + [good[0]]),
        ]:
            with monkeypatch.context() as patch:
                patch.setattr(obj, key, value)
                assert not query(*args), key
        assert not any(e.soft for e in good)
        seen.append(len(good))
        return good

    monkeypatch.setattr(native, "pushpull_cylinder_risers", inspect)
    doc = wb.Document()
    try:
        _push(doc, _circle(doc, 768), .5)
        assert seen == [768]
        mesh = doc.scene.mesh
        top = _check(mesh, 768, V(0, 0, 1), .5)
        check = native.pushpull_cylinder_levels
        assert check(mesh, top, (0, 0, 1)) == pytest.approx((.5, 0.))
        assert check(mesh, top, (1, 0, 0)) is None
        edge = mesh.find_edge(top.loop[0], top.loop[1])
        edge.curve = None
        assert check(mesh, top, (0, 0, 1)) is None
    finally:
        doc.close()


def test_do_not_soften_real_corners():
    doc = wb.Document()
    try:
        _push(doc, _circle(doc, 6), .35)
        mesh = doc.scene.mesh
        assert is_closed(mesh) and len(mesh.faces) == 8
        assert not any(e.soft for e in mesh.edges)
    finally:
        doc.close()
