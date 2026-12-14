# SPDX-License-Identifier: GPL-3.0-or-later
"""History coordinates stay private until editable state is requested."""
import gc
import struct
import weakref

import pytest
from PySide6.QtGui import QVector3D as V

from core._native import native
from core.history import History, SnapshotImport, SnapshotMutation
from core.mesh import Vertex
from core.scene import Scene


def _bits(p):
    return struct.pack("=fff", *p.toTuple())


def test_replay_copies_stored_f32_without_borrowing_vertices():
    class Point(Vertex):
        pass

    nan = struct.unpack("=f", struct.pack("=I", 0xffc12345))[0]
    original = [Point(V(-0., 2.**-149, 3.4e38)), Point(V(float("inf"), -float("inf"), nan))]
    ref = weakref.ref(original[0])
    bits = [_bits(v.position) for v in original]
    snapshot = native.PositionSnapshot(original, V)
    original[0].position.setX(1.)
    del original
    gc.collect()
    assert ref() is None
    dest = [Vertex(V()), Vertex(V())]
    saved = snapshot.mapping(dest, V)
    assert list(saved) == dest
    assert [_bits(p) for p in saved.values()] == bits
    saved[dest[0]].setY(42.)
    for _ in range(3):
        previous = [v.position for v in dest]
        snapshot.restore(dest, V)
        assert [_bits(v.position) for v in dest] == bits
        assert all(v.position is not p for v, p in zip(dest, previous))
        dest[1].position.setX(30.)


@pytest.mark.parametrize("method", ["restore", "mapping"])
@pytest.mark.parametrize(("count", "reason"), [(0, "longer"), (2, "shorter")])
def test_length_errors_match_strict_zip(method, count, reason):
    snapshot = native.PositionSnapshot([Vertex(V(1., 2., 3.))], V)
    dest = [Vertex(V()) for _ in range(count)]
    with pytest.raises(ValueError) as error:
        getattr(snapshot, method)(dest, V)
    assert str(error.value) == f"zip() argument 2 is {reason} than argument 1"
    if count and method == "restore":
        assert dest[0].position == V(1., 2., 3.) and dest[1].position == V()


def test_public_history_remains_editable_and_pass_before_observes_a_dict():
    scene = Scene()
    for i in range(257):
        scene.mesh.vertex(V(i, 0, 0))
    v = scene.mesh.vertices[0]
    history = History(scene)
    seen = []

    def move(s, before):
        seen.append(before)
        assert type(before["vpos"]) is dict
        assert before["vpos"][v] == V() and before["vpos"][v] is not v.position
        s.mesh.move_vertex(v, V(-1, 0, 0))

    cmd = SnapshotMutation(move, pass_before=True)
    assert history.execute(cmd)
    assert seen == [cmd.before] and seen[0] is cmd.before
    assert history.undo() and history.redo()
    cmd.before["vpos"][v].setX(42.)
    cmd.after["vpos"][v].setX(-42.)
    assert history.undo() and v.position.x() == 42.
    assert history.redo() and v.position.x() == -42.
    assert len(seen) == 1


@pytest.mark.parametrize(("x", "y", "same"), [
    (-0., 0., True),
    (1. + 3. * 2.**-24, 1. + 2.**-22, True),
    (1. + 3. * 2.**-24, 1. + 2.**-23, False),
    (3. * 2.**-150, 2.**-148, True),
    (2.**-126 - 2.**-150, 2.**-126, True),
    (-1.e308, -float("inf"), True),
    (float("nan"), float("nan"), False),
])
def test_position_equality_matches_separate_qt_values(x, y, same):
    p, q = V(0, 0, x), V(0, 0, y)
    assert (p == q) is same
    left = native.PositionSnapshot([Vertex(p)], V)
    right = native.PositionSnapshot([Vertex(q)], V)
    assert (left == right) is same
    assert left != native.PositionSnapshot([], V)


@pytest.mark.parametrize("extra", [0, 130])
@pytest.mark.parametrize("edit", ["noop", "move", "attrs", "new", "reorder"])
def test_changed_before_and_after_a_script_reads_the_snapshot(edit, extra):
    scene = Scene()
    mesh = scene.mesh
    face = mesh.add_face([V(), V(0, 1, 0), V(1, 1, 0)])
    for i in range(extra):
        mesh.vertex(V(i, 3, 0))

    def mutate(s):
        if edit == "move":
            mesh.vertices[-1].position.setZ(13.)
        elif edit == "attrs":
            face.attrs["name"] = "edited"
        elif edit == "new":
            mesh.vertex(V(0, -1, 0))
        elif edit == "reorder":
            mesh.vertices.reverse()

    cmd = SnapshotImport(mutate)
    history = History(scene)
    assert history.execute(cmd)
    assert cmd.changed == (edit != "noop")
    assert type(cmd._before["vpos"]) is native.PositionSnapshot
    assert type(cmd._after["vpos"]) is native.PositionSnapshot
    assert type(cmd.before["vpos"]) is dict
    assert cmd.changed == (edit != "noop")
    assert cmd.changed == (cmd.before != cmd.after)
    if edit == "noop":
        v = mesh.vertices[0]
        cmd.before["vpos"][v].setZ(15.)
        assert cmd.changed and history.undo() and v.position.z() == 15.
        assert history.redo() and v.position.z() == 0.
