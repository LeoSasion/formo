# SPDX-License-Identifier: GPL-3.0-or-later
"""Signed Workbench pushes, sampled lateral limits and ordered wall candidates."""
import pytest

from core.orient import is_closed, signed_volume
from scripts.formo_workbench import Document
from tools.pushpull import PushPullTool


@pytest.fixture
def prism():
    d = Document()
    try:
        d.command(dict(op="circle", center=[0, 0, 0], rim=[1, 0, 0], sides=48))
        d.snapshot("test")
        mesh = d.scene.mesh
        base, = mesh.faces
        area = base.area()
        d.command(dict(op="push_pull", id=d.face_ids[base], height=1.))
        d.snapshot("test")
        cap, = [f for f in mesh.faces if all(v.position.z() == 1. for v in f.loop)]
        yield d, cap, area
    finally:
        d.close()


@pytest.mark.parametrize("height", [.25, -.375])
def test_final_distance_requests_only_reachable_inward_limits(prism, monkeypatch, height):
    d, cap, area = prism
    mesh = d.scene.mesh
    before = mesh.capture_state()
    asked = []
    original = PushPullTool._compute_inward_limit

    def measure(tool, scene):
        result = original(tool, scene)
        asked.append((tool.extrusion, tool._limit_in))
        return result

    monkeypatch.setattr(PushPullTool, "_compute_inward_limit", measure)
    d.command(dict(op="push_pull", id=d.face_ids[cap], height=height))
    assert asked == ([(height, 1.)] if height < 0 else [])
    assert is_closed(mesh)
    assert signed_volume(mesh) == pytest.approx(area * (1 + height), rel=1e-5)
    assert len(mesh.faces) == 50 and len(mesh.edges) == 48 * 3
    after = mesh.capture_state()
    d.command(dict(op="undo"))
    assert mesh.capture_state() == before
    d.command(dict(op="redo"))
    assert mesh.capture_state() == after


def test_base_normal_is_shared_only_within_the_same_classification(prism, monkeypatch):
    from core.mesh import Face
    from core.topology import classify_push_edge

    d, cap, _ = prism
    faces = d.scene.mesh.faces
    base, = [f for f in faces if all(v.position.z() == 0. for v in f.loop)]
    reads = []
    original = Face.normal

    def record(face):
        if face is cap or face is base:
            reads.append(face)
        return original(face)

    monkeypatch.setattr(Face, "normal", record)
    memo = {}
    for f in (cap, base, cap):
        ring = f.vertices
        for a, b in zip(ring, ring[1:] + ring[:1]):
            kind, wall = classify_push_edge(f, a, b, faces, memo)
            assert kind == "perp" and wall is not None
    assert reads == [cap, base, cap]


@pytest.mark.parametrize("count", [0, 1, 63, 64, 65, 512])
@pytest.mark.parametrize("rim", [4, 128])
def test_push_candidates_preserve_the_original_box_order(count, rim):
    import numpy as np
    from core._native import native

    rng = np.random.default_rng(6128)
    lo = rng.uniform(-2., 2., size=(count, 3))
    hi = lo + rng.uniform(0., 4., size=lo.shape)
    empty = rng.random(count) < 0.1
    if count:
        lo[0], hi[0], empty[0] = [0., 0., 0.], [1., 1., 1.], False
    if count > 5:
        lo[1], hi[1], empty[1] = lo[0], hi[0], False
        empty[2] = True
        lo[4, 1] = np.nan
        hi[5, 0] = np.inf
    check = native.PushEdgeBoxes(lo.copy(), hi.copy(), empty.view("u1").copy(), rim)
    queries = rng.uniform(-2., 4., size=(25, 2, 3)).tolist()
    queries.extend([[[0.] * 3, [1.] * 3], [[1.] * 3, [0.] * 3],
                    [[-1., .5, .5], [2., .5, .5]], [[np.nan] * 3, [np.inf] * 3]])
    for a, b in queries:
        both = (lo <= a).all(1) & (a <= hi).all(1) & (lo <= b).all(1) & (b <= hi).all(1)
        assert check.hits(a, b) == np.flatnonzero(both | empty).tolist()
    with pytest.raises(ValueError, match="matching push face boxes"):
        native.PushEdgeBoxes(lo, np.zeros((count, 2)), empty.view("u1"), rim)
    with pytest.raises(ValueError, match="matching push face boxes"):
        native.PushEdgeBoxes(lo, hi, np.zeros(count+1, dtype="u1"), rim)


def test_closed_push_borrows_single_starting_snapshot(prism, monkeypatch):
    d, cap, _ = prism
    mesh = d.scene.mesh
    capture = mesh.capture_state
    snapshots = []

    def counted():
        snapshots.append(capture())
        return snapshots[-1]

    monkeypatch.setattr(mesh, "capture_state", counted)
    d.command(dict(op="push_pull", id=d.face_ids[cap], height=.4))
    before, after = snapshots
    assert before is d.history.undo_stack[-1].before
    assert after is d.history.undo_stack[-1].after
    assert capture() == after
    d.command(dict(op="undo"))
    assert capture() == before
    d.command(dict(op="redo"))
    assert capture() == after and len(snapshots) == 2


def test_guard_can_restore_borrowed_state_after_each_failed_push(prism, monkeypatch):
    d, cap, _ = prism
    mesh = d.scene.mesh
    before = mesh.capture_state()
    n = len(d.history.undo_stack)
    calls = []

    def break_cap(tool, scene, preview):
        assert scene.mesh.capture_state() == before
        calls.append(tool.extrusion)
        mesh.remove_face(cap)

    monkeypatch.setattr(PushPullTool, "_mutate_inner", break_cap)
    with pytest.raises(ValueError, match="break the solid"):
        d.command(dict(op="push_pull", id=d.face_ids[cap], height=.4))
    assert len(calls) == PushPullTool._CLAMP_TRIES + 1
    assert mesh.capture_state() == before
    assert len(d.history.undo_stack) == n


def test_lateral_retreat_and_batch_boundaries(monkeypatch):
    from core import _native
    from core.orient import push_lateral_limit
    from PySide6.QtGui import QVector3D as V

    origin = V(0., 0., 0.)
    direction = V(0., 0., 1.)
    walls = []
    vertical = (V(), V(0., 0., 1.), V(0., 1., 0.))

    def plane(z):
        return (V(0., 0., z), V(1., 0., z), V(0., 1., z))

    seen = []
    actual = _native.native.push_lateral_limit

    def record(samples, axis, triangles, name, **kwargs):
        seen.append(len(triangles))
        return actual(samples, axis, triangles, name, **kwargs)

    monkeypatch.setattr(_native.native, "push_lateral_limit", record)
    assert push_lateral_limit([origin], direction, []) is None
    assert not seen
    walls.extend([vertical] * 255 + [plane(2.)] + [vertical] * 256 + [plane(.75)])
    assert push_lateral_limit([origin], direction, iter(walls)) == .749
    assert seen == [256, 256, 1]
    for h in (_native.qt_hypot(), None):
        monkeypatch.setattr(_native, "qt_hypot", lambda: h)
        assert push_lateral_limit([V(.5, .5, 0)], direction, [plane(1.)]) == .999
        assert push_lateral_limit([V(1.25, 0., 0.)], direction, [plane(1.)]) is None
        assert push_lateral_limit([origin], direction, [plane(.0001)]) is None
        assert push_lateral_limit([origin], direction, [plane(.0005)]) == 0.
        assert push_lateral_limit([origin], direction, [plane(-1.)]) is None
    with pytest.raises(ValueError, match="vector arithmetic"):
        actual([], (0., 0., 1.), [], None)


def test_the_parallel_blocker_center_is_independent_of_rim_size(prism, monkeypatch):
    from core.mesh import Face

    d, cap, _ = prism
    mesh = d.scene.mesh
    base, = [f for f in mesh.faces if all(v.position.z() == 0. for v in f.loop)]
    tool = PushPullTool()
    tool.base_face = cap
    tool._attached = True
    tool._normal = cap.normal()
    tool._anchor = cap.centroid()
    hits = []
    centroid = Face.centroid

    def record(face):
        if face is base:
            hits.append(face)
        return centroid(face)

    monkeypatch.setattr(Face, "centroid", record)
    tool._compute_inward_limit(d.scene)
    assert tool._limit_in == 1.
    assert hits == [base]


def test_limit_reuses_original_lateral_normals(prism, monkeypatch):
    from collections import Counter
    from core.mesh import Face

    d, cap, _ = prism
    walls = {f for f in d.scene.mesh.faces if len(f.loop) == 4}
    tool = PushPullTool()
    tool._normal = cap.normal()
    tool._attached = True
    tool.base_face = cap
    seen = Counter()
    original = Face.normal

    def record(face):
        seen[face] += 1
        return original(face)

    monkeypatch.setattr(Face, "normal", record)
    tool._compute_inward_limit(d.scene)
    assert tool._limit_in == 1.
    assert len(walls) == 48 and all(seen[face] == 1 for face in walls)
    tool._compute_inward_limit(d.scene)
    assert all(seen[face] == 2 for face in walls)


def test_kept_cap_reuses_one_shadow_pass_in_an_unchanged_solid(prism, monkeypatch):
    from core import cap_rebuild as cap

    d, face, _ = prism
    m = d.scene.mesh
    before = m.capture_state()
    calls = []
    real = cap._shadowed_faces

    def record(scope, fresh, cache=None):
        calls.append((cache.token, len(scope), len(fresh)))
        return real(scope, fresh, cache)

    monkeypatch.setattr(cap, "_shadowed_faces", record)
    d.command(dict(op="push_pull", id=d.face_ids[face], height=.35, keep_base=True))
    assert calls == [(0, 99, 49)]
    assert is_closed(m)
    after = m.capture_state()
    d.command(dict(op="undo"))
    assert before == m.capture_state()
    d.command(dict(op="redo"))
    assert after == m.capture_state() and len(calls) == 1
