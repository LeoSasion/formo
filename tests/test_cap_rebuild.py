# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Deterministic plane rebuild (core.cap_rebuild) — the root-fix "path C".

Given a plane of a solid, recompute its faces from the plane's edges: run the
arrangement, classify each minimal region inside/outside the solid by winding
against outward-oriented wall edges, and union the inside ones. These tests pin
the two things the plain arrangement could not do alone — reject phantom regions
on the *outside* of the solid, and survive concave footprints — plus holes and
the multi-region union.
"""
from __future__ import annotations

from PySide6.QtGui import QVector3D

from core.cap_rebuild import rebuild_plane
from core.mesh import Mesh
from core.orient import orient_outward
from core.scene import Scene
from core.history import History
from tools.pushpull import PushPullTool
from core.topology import classify_push_edge, refine_loop_with_points


def test_plane_crease_mask_matches_inclusive_segment_limits():
    from core import _native
    from core.arrangement import _TOL

    tol = _TOL / 2
    keep = [((1.0, 0.0), (0.0, 0.0))]
    edges = [
        ((0.2, 0.0), (0.6, 0.0)),
        ((0.6, 0.0), (0.2, 0.0)),
        ((0.1, tol), (0.9, tol)),
        ((0.1, 2 * tol), (0.9, 2 * tol)),
        ((-0.1, 0.0), (0.5, 0.0)),
        ((0.5, -1.0), (0.5, 1.0)),
    ]
    mask = _native.require().plane_crease_mask
    assert mask(edges, keep, tol) == [True, True, True, False, False, False]
    assert mask(edges, [], tol) == [False] * len(edges)
    assert mask(edges, [((2.0, 1.0), (2.0, 1.0))], tol) == [True] * len(edges)


def V(x, y, z=0.0):
    return QVector3D(float(x), float(y), float(z))


def test_coplanar_batch_keeps_qt_thresholds_and_winding_order():
    from math import sqrt
    from core.cap_rebuild import RebuildCache, _ON_PLANE

    class Probe:
        def __init__(self, normal, center):
            self._normal, self._center = normal, center

        def normal(self):
            return self._normal

        def centroid(self):
            return self._center

    origin, normal = V(0, 0), V(0, 0, 1)
    faces = []
    for cosine in (0.0, 0.99899998, 0.999, 0.99900002, 1.0, -1.0):
        for z in (0.0, _ON_PLANE * 0.9999999, _ON_PLANE, _ON_PLANE * 1.0000001):
            faces.append(Probe(V(sqrt(1 - cosine * cosine), 0, cosine), V(0, 0, z)))

    expected = []
    for f in faces:
        dot = QVector3D.dotProduct(f.normal().normalized(), normal)
        distance = QVector3D.dotProduct(f.centroid() - origin, normal)
        if abs(dot) > 0.999 and abs(distance) < _ON_PLANE:
            expected.append((f, dot > 0))
    cache = RebuildCache()
    assert cache.coplanar(faces, origin, normal) == expected
    assert cache.coplanar(faces, origin, normal) == expected


def _loop_area(loop):
    n = QVector3D(0, 0, 0)
    m = len(loop)
    for i in range(m):
        a, b = loop[i], loop[(i + 1) % m]
        n += QVector3D(
            (a.y() - b.y()) * (a.z() + b.z()),
            (a.z() - b.z()) * (a.x() + b.x()),
            (a.x() - b.x()) * (a.y() + b.y()),
        )
    return 0.5 * n.length()


def _areas(faces):
    """Sorted *net* face areas of a rebuild result (outer minus holes).
    Accepts both ``(outer, holes)`` pairs and the rebuild's
    ``(outer, holes, is_partition)`` triples."""
    return sorted(
        round(_loop_area(item[0]) - sum(_loop_area(h) for h in item[1]), 2)
        for item in faces
    )


# ---- prism cap with an extruded box footprint (a closed solid) -------------

def _prism(h=3.0):
    a, b, c = (-0.2, -2.8), (2.7, -7.2), (4.1, -2.7)
    m = Mesh()
    base = [V(*a, 0), V(*b, 0), V(*c, 0)]
    top = [V(*a, h), V(*b, h), V(*c, h)]
    m.add_face(base)
    m.add_face(top)
    for i in range(3):
        j = (i + 1) % 3
        m.add_face([base[i], base[j], top[j], top[i]])
    orient_outward(m)
    return m


def test_plain_prism_cap_is_one_face():
    m = _prism()
    faces = rebuild_plane(m, V(0, 0, 3), V(0, 0, 1))
    assert len(faces) == 1
    # The triangle area (shoelace of the irregular triangle).
    assert _areas(faces) == [round(_areas([(m.faces[1].vertices, [])])[0], 2)]


# ---- concave L footprint with a phantom region in the notch ----------------

def _L_prism():
    L = [(0, 0), (4, 0), (4, 2), (2, 2), (2, 4), (0, 4)]  # concave
    m = Mesh()
    b = [V(*p, 0) for p in L]
    t = [V(*p, 3) for p in L]
    m.add_face([V(*p, 0) for p in L])
    m.add_face([V(*p, 3) for p in L])
    for i in range(len(L)):
        j = (i + 1) % len(L)
        m.add_face([b[i], b[j], t[j], t[i]])
    orient_outward(m)
    return m


def test_concave_L_cap_rejects_notch_phantom():
    m = _L_prism()
    # Add stray edges closing the missing quadrant (the notch) — they enclose a
    # phantom bounded region *outside* the L that the plain arrangement would
    # face. The classifier must drop it.
    m.add_edge(V(2, 4, 3), V(4, 4, 3))
    m.add_edge(V(4, 4, 3), V(4, 2, 3))
    faces = rebuild_plane(m, V(0, 0, 3), V(0, 0, 1))
    assert _areas(faces) == [12.0]   # the L, not the 4-area notch phantom


# ---- a hole in the cap (a window/skylight) survives -------------------------

def test_cap_with_hole_keeps_the_hole():
    # A 6×6 slab with a 2×2 opening, as a closed solid box-with-shaft is overkill;
    # build the cap plane directly with wall edges around outer + hole, oriented.
    m = Mesh()
    outer = [(0, 0), (6, 0), (6, 6), (0, 6)]
    hole = [(2, 2), (4, 2), (4, 4), (2, 4)]
    ob = [V(*p, 0) for p in outer]
    ot = [V(*p, 3) for p in outer]
    hb = [V(*p, 0) for p in hole]
    ht = [V(*p, 3) for p in hole]
    m.add_face([V(*p, 0) for p in outer], [[V(*p, 0) for p in hole]])  # bottom w/ hole
    m.add_face([V(*p, 3) for p in outer], [[V(*p, 3) for p in hole]])  # top w/ hole
    for i in range(4):
        j = (i + 1) % 4
        m.add_face([ob[i], ob[j], ot[j], ot[i]])          # outer walls
        m.add_face([hb[i], hb[j], ht[j], ht[i]])          # shaft walls
    orient_outward(m)
    faces = rebuild_plane(m, V(0, 0, 3), V(0, 0, 1))
    assert len(faces) == 1
    outer_loop, holes, _interior = faces[0]
    assert len(holes) == 1
    assert _areas(faces) == [32.0]   # 36 − 4


# ---- end to end: a real pushed prism cap matches what the engine commits ----

class _StubVP:
    def __init__(self, scene, history):
        self.scene = scene
        self.history = history

    def set_hover(self, *a):
        pass

    def set_suppressed_faces(self, *a):
        pass

    def update(self):
        pass


def _push(scene, hist, face, dist):
    t = PushPullTool()
    t.base_face = face
    t.extrusion = dist
    t._normal = face.normal()
    t._anchor = face.centroid()
    t._attached, t._prism_cap = t._classify_base(scene)
    t._cap_positions = t._cap_loop_positions(face)
    t._commit(_StubVP(scene, hist))


def _fresh_prism_scene():
    tri = [(-0.2, -2.8), (2.7, -7.2), (4.1, -2.7)]
    sc = Scene()
    h = History(sc)
    sc.mesh.add_face([V(*tri[0]), V(*tri[1]), V(*tri[2])])
    _push(sc, h, sc.mesh.faces[0], 3.0)
    return sc, h


def _walls(sc):
    w = [f for f in sc.mesh.faces if abs(f.normal().z()) < 0.1]
    return sorted(w, key=lambda f: (round(f.centroid().x(), 3),
                                    round(f.centroid().y(), 3)))


import itertools

import pytest

_DISTS = [1.5, 1.0, 2.0]


def _ground_truth_cap_areas(perm, normal):
    sc, h = _fresh_prism_scene()
    for k, wi in enumerate(perm):
        _push(sc, h, _walls(sc)[wi], _DISTS[k])
    o = V(0, 0, 3) if normal.z() > 0 else V(0, 0, 0)
    return sorted(
        round(f.area(), 2)
        for f in sc.mesh.faces
        if abs(QVector3D.dotProduct(f.normal().normalized(), normal)) > 0.999
        and abs(QVector3D.dotProduct(f.centroid() - o, normal)) < 1e-3
    )


@pytest.mark.parametrize("perm", list(itertools.permutations(range(3))))
@pytest.mark.parametrize("normal", [V(0, 0, 1), V(0, 0, -1)])
def test_pushed_prism_cap_rebuild_matches_committed_face(perm, normal):
    """For every push order and both caps: rebuilding the affected plane at the
    messy mid-operation state reproduces the area the engine commits — phantom
    dropped, solid kept, adjacent solid pieces unioned."""
    gt_total = sum(_ground_truth_cap_areas(perm, normal))

    # Mid-operation: the first two pushes commit normally, then only the third's
    # extrude commands run, leaving the pre-heal geometry the rebuild must clean.
    sc, h = _fresh_prism_scene()
    _push(sc, h, _walls(sc)[perm[0]], _DISTS[0])
    _push(sc, h, _walls(sc)[perm[1]], _DISTS[1])
    m = sc.mesh
    face = _walls(sc)[perm[2]]
    d = _DISTS[2]
    fn = face.normal()
    allv = [v.position for v in m.vertices]
    base = refine_loop_with_points(face.vertices, allv)
    top = [v + fn * d for v in base]
    count = len(base)
    kinds = [classify_push_edge(face, base[i], base[(i + 1) % count], sc.faces)
             for i in range(count)]
    attached = all(k != "free" for k, _ in kinds)
    t = PushPullTool()
    t.base_face = face
    t.extrusion = d
    t._normal = fn
    for c in t._extrude_commands(face, base, top, [], [], count, attached):
        c.do(sc)

    o = V(0, 0, 3) if normal.z() > 0 else V(0, 0, 0)
    faces = rebuild_plane(m, o, normal)
    assert round(sum(_areas(faces)), 2) == round(gt_total, 2)


# ---- fixpoint / order independence -------------------------------------------

def test_apply_rebuild_noop_on_stable_plane():
    """A plane already in its rebuilt form reports no change — the property
    that terminates the push's rebuild fixpoint loop."""
    from core.cap_rebuild import apply_rebuild
    sc, h = _fresh_prism_scene()
    m = sc.mesh
    wall = _walls(sc)[0]
    n = wall.normal().normalized()
    before = list(m.faces)
    removed, added = set(), set()
    assert apply_rebuild(m, wall.centroid(), n, removed=removed, added=added) is False
    assert m.faces == before
    assert not removed and not added


def test_apply_rebuild_reports_replaced_face_objects():
    from core.cap_rebuild import apply_rebuild

    m = _prism()
    cap = m.faces[1]
    duplicate = m.add_face(reversed(cap.vertices))
    before = set(m.faces)
    removed, added = set(), set()
    assert apply_rebuild(m, cap.centroid(), V(0, 0, 1),
                         removed=removed, added=added) is True
    assert removed == before - set(m.faces) == {cap, duplicate}
    assert added == set(m.faces) - before
    assert len(added) == 1


def test_rebuild_order_independent_on_overhang():
    """The overhang push (cubito flush on an unsplit host) must come out clean
    for *every* seam-plane iteration order — the volumetric (parity ray-cast)
    classification reads the mesh volume, not the half-cleaned plane edges, so
    no order leaves a seam or an internal partition."""
    import itertools
    from PySide6.QtGui import QVector3D
    import core.cap_rebuild as cr
    import tools.pushpull as pp
    from core.scene import Scene
    from core.history import History
    from tools.pushpull import PushPullTool

    def build():
        X0, X1, XC = 0.0, 4.0, 2.0
        Y0, Y1, YC = 0.0, 6.0, 1.5
        ZT, ZC = 3.0, 5.0
        scene = Scene()
        m = scene.mesh
        m.add_face([V(X0,Y0,0), V(X1,Y0,0), V(X1,Y1,0), V(X0,Y1,0)])
        m.add_face([V(X0,Y0,0), V(X1,Y0,0), V(X1,Y0,ZT), V(X0,Y0,ZT)])
        m.add_face([V(X1,Y0,0), V(X1,Y1,0), V(X1,Y1,ZT), V(X1,Y0,ZT)])
        m.add_face([V(X0,Y1,0), V(X1,Y1,0), V(X1,Y1,ZT), V(X0,Y1,ZT)])
        m.add_face([V(X0,Y0,0), V(X0,Y1,0), V(X0,Y1,ZT), V(X0,Y0,ZT)])
        m.add_face([V(XC,Y0,ZT), V(X1,Y0,ZT), V(X1,Y1,ZT), V(X0,Y1,ZT),
                    V(X0,YC,ZT), V(XC,YC,ZT)])
        m.add_face([V(X0,Y0,ZC), V(XC,Y0,ZC), V(XC,YC,ZC), V(X0,YC,ZC)])
        fw = m.add_face([V(X0,Y0,ZT), V(XC,Y0,ZT), V(XC,Y0,ZC), V(X0,Y0,ZC)])
        m.add_face([V(XC,Y0,ZT), V(XC,YC,ZT), V(XC,YC,ZC), V(XC,Y0,ZC)])
        m.add_face([V(X0,YC,ZT), V(XC,YC,ZT), V(XC,YC,ZC), V(X0,YC,ZC)])
        m.add_face([V(X0,Y0,ZT), V(X0,YC,ZT), V(X0,YC,ZC), V(X0,Y0,ZC)])
        return scene, fw

    class _VP:
        def __init__(self, s):
            self.scene = s
            self.history = History(s)
        def update(self): pass
        def set_hover(self, e): pass
        def set_suppressed_faces(self, f): pass

    orig = cr.seam_planes
    try:
        # 4 seam planes → spot-check a spread of orders incl. identity/reverse.
        for perm in [(0,1,2,3), (3,2,1,0), (1,3,0,2), (2,0,3,1)]:
            def reorder(mesh, fresh, _p=perm):
                out = orig(mesh, fresh)
                return [out[i] for i in _p if i < len(out)] + \
                       [o for j, o in enumerate(out) if j >= len(_p)]
            pp.seam_planes = reorder
            scene, fwall = build()
            t = PushPullTool()
            t.base_face = fwall
            t.extrusion = -2.0
            t.dragging = True
            t._anchor = fwall.centroid()
            t._normal = fwall.normal()
            t._attached, t._prism_cap = t._classify_base(scene)
            t._cap_positions = t._cap_loop_positions(fwall)
            t._commit(_VP(scene))
            m = scene.mesh
            seams = [e for e in m.edges if len(e.faces) == 2 and
                     QVector3D.dotProduct(e.faces[0].normal().normalized(),
                                          e.faces[1].normal().normalized()) > 0.999]
            assert seams == [], f"seam left with order {perm}"
    finally:
        pp.seam_planes = orig


def test_kept_shadow_is_scoped_to_the_current_faces_and_live_input(monkeypatch):
    from core import cap_rebuild as cap
    from core.mesh import Face, Vertex

    outer = [V(-4, -4), V(4, -4), V(4, 4), V(-4, 4)]
    inner = [V(-1, -1), V(1, -1), V(1, 1), V(-1, 1)]
    sheet = Face([Vertex(v) for v in outer])
    base = Face([Vertex(v) for v in inner])
    hole = Face([Vertex(v) for v in outer], [[Vertex(v) for v in reversed(inner)]])
    faces = [sheet, base]
    cache = cap.RebuildCache()
    count = []
    original = cap._shadowed_faces

    def record(scope, fresh, memo=None):
        count.append(len(fresh))
        return original(scope, fresh, memo)

    monkeypatch.setattr(cap, "_shadowed_faces", record)
    assert cache.shadowed(faces, {base}) == {base}
    assert cache.shadowed(faces, {base}) == {base}
    assert count == [1]
    assert not cache.shadowed(faces, {base, sheet})
    assert cache.shadowed(faces, {base}) == {base}
    assert not cache.shadowed([hole, base], {base})
    assert cache.shadowed(faces, {base}) == {base}
    faces[0] = hole
    cache.token += 1
    assert not cache.shadowed(faces, {base})
    assert count == [1, 2, 1, 1, 1, 1]


def test_live_set_is_rebuilt_when_a_plane_changes():
    from core.cap_rebuild import RebuildCache
    from core.mesh import Mesh

    m = Mesh()
    old = m.add_face([V(0, 0), V(1, 0), V(1, 1)])
    cache = RebuildCache()
    assert cache.live_faces(m) == {old}
    assert old in cache.components_of(m, [old])
    m.remove_face(old)
    new = m.add_face([V(0, 0), V(1, 0), V(0, 1)])
    cache.token += 1
    assert cache.live_faces(m) == {new}
    assert set(cache.components_of(m, [new, old])) == {new}


def test_plane_edge_scope_threshold_and_expiry():
    from core.cap_rebuild import RebuildCache, _ON_PLANE, _edges_on_plane, _on_plane
    from core.mesh import Edge, Vertex

    o, n = V(0, 0), V(0, 0, 1)
    p = [V(1, 1, z) for z in [0., .01, _ON_PLANE, _ON_PLANE * 1.0000001,
                               -_ON_PLANE, -_ON_PLANE * 1.0000001, float("nan")]]
    edges = [Edge(Vertex(a), Vertex(b)) for a in p for b in p]
    edges.append(edges[0])
    cache = RebuildCache()

    def compare(seq, origin, axis):
        wanted = [e for e in seq if _on_plane(e.a, origin, axis)
                  and _on_plane(e.b, origin, axis)]
        assert _edges_on_plane(seq, origin, axis, cache) == wanted
        assert _edges_on_plane(seq, origin, axis) == wanted

    compare(edges, o, n)
    compare(edges, V(0, 0, .01), n)
    compare(edges[:19], o, n)
    compare(edges, o, n)
    edges[0] = Edge(Vertex(V(1, 0, 1)), Vertex(o))
    cache.token += 1
    compare(edges, o, n)


def test_coplanar_table_is_reused_across_planes_until_scope_changes():
    from core import cap_rebuild as cap
    from core._native import native
    from core.mesh import Face, Vertex

    def square(z):
        return Face([Vertex(V(x, y, z)) for x, y in ((0, 0), (1, 0), (1, 1), (0, 1))])

    with pytest.raises(ValueError, match="normal and centroid counts differ"):
        native.PlaneFaces([(0., 0., 1.)], [])
    cache = cap.RebuildCache()
    planes = [square(0.), square(1.), square(cap._ON_PLANE)]
    identities = []
    for normal in (V(0., 0., 1.), V(0., 0., -1.), V(.01, 0., 1.)):
        for f in planes:
            point = f.centroid()
            fresh = cap._coplanar_faces(planes, point, normal)
            assert cache.coplanar(planes, point, normal) == fresh
            identities.append(cache._plane_faces[-1])
    assert all(x is identities[0] for x in identities)
    n = V(0., 0., 1.)
    cache.coplanar(list(reversed(planes)), V(0., 0.), n)
    assert cache._plane_faces[-1] is not identities[0]
    cache.coplanar(planes, V(0., 0.), n)
    planes[0] = square(2.)
    cache.token += 1
    assert cache.coplanar(planes, V(0., 0.), n) == cap._coplanar_faces(planes, V(0., 0.), n)


def test_rim_table_follows_captured_positions_across_mesh_revisions():
    from core import cap_rebuild as cap

    points = [V(1, 2, z) for z in (0., cap._ON_PLANE, .5, 1.)]
    pairs = [(a, b) for a in points for b in points]
    pairs.append(pairs[0])
    cache = cap.RebuildCache(pairs)
    for z in [0., .5, 1.]:
        origin, n = V(0., 0., z), V(0., 0., 1.)
        want = [(a, b) for a, b in pairs
                if cap._on_plane(a, origin, n) and cap._on_plane(b, origin, n)]
        assert list(cap._rims_on_plane(pairs, origin, n, cache)) == want
        if z == 0.:
            original = cache._rim_table
        assert cache._rim_table is original
        assert list(cap._rims_on_plane(reversed(pairs), origin, n, cache)) == want[::-1]
        assert cache._rim_table is original
        cache.token += 1


def test_covering_and_strict_coplanarity_resolve_thresholds_with_qt(monkeypatch):
    from core import cap_rebuild as cap
    from core.mesh import Face, Vertex

    def square(z):
        return Face([Vertex(V(x, y, z)) for x, y in ((-1, -1), (1, -1), (1, 1), (-1, 1))])

    monkeypatch.setattr(cap, "_ON_PLANE", .125)
    fresh = square(0.)
    for z, covered, strict in [(0., True, True), (.125, True, False),
                               (-.125, True, False), (.126, False, False)]:
        sheet = square(z)
        faces = [fresh, sheet]
        cache = cap.RebuildCache()
        rows = cache.coplanar(faces, fresh.centroid(), fresh.normal())
        assert (sheet in dict(rows)) == strict
        assert bool(cache.shadowed(faces, {fresh})) == covered


def test_seams_and_plane_filters_share_the_live_face_normals(monkeypatch):
    from core import cap_rebuild as cap
    from core.mesh import Face, Mesh

    mesh = Mesh()
    def square(x):
        return mesh.add_face([V(x, 0.), V(x + 1., 0.), V(x + 1., 1.), V(x, 1.)])

    faces = [square(0.), square(1.), square(2.)]
    cache = cap.RebuildCache()
    called = []
    original = Face.normal

    def observe(face):
        called.append(face)
        return original(face)

    monkeypatch.setattr(Face, "normal", observe)
    plane, = cap.seam_planes(mesh, faces, cache)
    assert cap.seam_planes(mesh, faces, cache) == [plane]
    assert len(cache.coplanar(mesh.faces, *plane)) == 3
    assert len(called) == 3 and set(called) == set(faces)
    added = square(3.)
    cache.token += 1
    assert cap.seam_planes(mesh, [added], cache)
    assert added in called


def test_new_facet_softening_shares_normals_only_for_this_pass(monkeypatch):
    from types import SimpleNamespace

    from core.mesh import Face, Mesh
    from tools.pushpull import PushPullTool

    mesh = Mesh()
    faces = []
    for i, a, b in [(0, 0., 0.), (1, 0., .125), (2, .125, .375)]:
        faces.append(mesh.add_face([V(i, 0, a), V(i + 1, 0, b),
                                    V(i + 1, 1, b), V(i, 1, a)]))
    calls = []
    original = Face.normal

    def read_normal(face):
        calls.append(face)
        return original(face)

    monkeypatch.setattr(Face, "normal", read_normal)
    tool = SimpleNamespace(_CURVE_FACET_COS=PushPullTool._CURVE_FACET_COS)
    PushPullTool._soften_curve_facets(tool, mesh, set())
    assert len(calls) == 3 and set(calls) == set(faces)
    assert sum(e.soft for e in mesh.edges) == 2
    for v in mesh.vertices:
        v.position.setZ(0.)
    for e in mesh.edges:
        e.soft = False
    PushPullTool._soften_curve_facets(tool, mesh, set())
    assert len(calls) == 6 and not any(e.soft for e in mesh.edges)
