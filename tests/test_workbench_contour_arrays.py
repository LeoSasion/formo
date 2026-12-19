# SPDX-License-Identifier: GPL-3.0-or-later
"""Surface extraction and contours in model coordinates, without a viewport."""
import numpy as np
import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core.group import Group
from core.mesh import Face, Vertex
from core.scene import Scene
from formats.meshexport import export_triangle_batches, export_triangles
from scripts import workbench_terrain as terrain


def surface():
    def ring(points):
        return [Vertex(V(*p)) for p in points]

    outer = ring([(0, 0, 0), (1, 0, .25), (2, 0, .5), (3, 2, 1.25),
                  (1, 3, 1), (0, 2, .5)])
    hole = ring([(.25, .5, .1875), (.5, 1, .375), (1, .5, .375)])
    holed = Face(outer, [hole])
    tri = Face(hole)
    thin = [Face(ring([(0, 0, 0), (1, 0, 0), (0, k, 0)]))
            for k in (0., 1.99e-9, 2.e-9, 2.01e-9)]
    return [holed, tri, holed, *thin]


def by_face(faces, matrix):
    return np.asarray([[(p if matrix is None else matrix.map(p)).toTuple() for p in tri]
                       for face in faces for tri in export_triangles(face)],
                      np.float64).reshape(-1, 3, 3)


@pytest.mark.parametrize("scale", [None, 1e-3, -1.25, 1e4])
def test_batches_preserve_order_threshold_and_custom_geometry(scale):
    matrix = None
    if scale is not None:
        matrix = QMatrix4x4()
        matrix.translate(512.125, -49., 30.)
        matrix.rotate(25., 1., 2., 3.)
        matrix.scale(scale, .5, 2.)
    faces = surface()

    class Other:
        __hash__ = None

        def triangulate(self):
            return [(V(1., 1., 0.), V(0., 0., 0.), V(-1., 0., 3.))]

    faces.insert(4, Other())
    faces.append(faces[0])
    result = np.concatenate(list(export_triangle_batches(iter(faces), matrix)), dtype=np.float64)
    assert result.tobytes() == by_face(faces, matrix).tobytes()


def test_parent_placement_hidden_children_and_interior_faces():
    scene = Scene()
    root, part, hidden = Group(), Group(), Group()
    scene.groups.append(root)
    root.xform = QMatrix4x4()
    root.xform.translate(4., -6., 2.)
    part.xform = QMatrix4x4()
    part.xform.rotate(15., 2., 3., 4.)
    root.children.extend([part, hidden])
    part.mesh.faces.extend(surface())
    part.mesh.faces[1].interior = True
    hidden.mesh.faces.extend(surface())
    hidden.hidden = True
    expected = by_face([f for f in part.mesh.faces if not f.interior], root.xform * part.xform)
    for group in (root, part):
        values = terrain._visible_triangles(scene, group)
        assert values.flags.c_contiguous and values.dtype == np.float64
        assert values.tobytes() == expected.tobytes()
    root.hidden = True
    for group in (root, part, hidden):
        assert terrain._visible_triangles(scene, group).shape == (0, 3, 3)


def test_surface_visibility_is_scoped_to_an_unchanged_pass():
    from core.layers import Layer

    scene = Scene()
    shown, hidden = Layer("Land"), Layer("Off")
    shown.locked = True
    hidden.visible = False
    scene.layers.extend([shown, hidden])
    faces = []
    for tag in ("Land", "Off", None, "", "Unknown", ["Off"]):
        for hide in (True, False, False):
            face = surface()[1]
            face.attrs.update(layer=tag, hidden=hide)
            faces.append(face)

    def verify():
        assert list(scene.visible_faces(iter(faces))) == [f for f in faces if scene.entity_visible(f)]

    verify()
    shown.visible, hidden.visible = False, True
    verify()
    group = Group()
    group.layer = "Land"
    scene._edit_stack.append({"group": group})
    scene.mesh.faces.append(faces[7])
    assert not scene.entity_visible(faces[7]) and scene.entity_visible(faces[8])
    verify()
    scene._edit_stack.clear()
    scene.entity_visible = lambda f: f is faces[1]
    verify()


def test_triangle_soup_cutoff_and_repeated_boundary_rows():
    from core._native import native

    _, tri, _, *thin = surface()
    rows = [tri] * 4095 + thin + [tri]
    batches = list(export_triangle_batches(iter(rows)))
    assert len(batches) == 2
    xyz = np.concatenate(batches, dtype=np.float64)
    assert xyz.tobytes() == by_face(rows, None).tobytes()
    empty = np.empty(0, np.int32)
    assert native.export_triangle_positions([], empty, 1e-9).shape == (0, 3, 3)
    for bad in [[0], [-1, 0, 0], [0, 1, 0]]:
        with pytest.raises(ValueError, match="triangle"):
            native.export_triangle_positions([(0., 0., 0.)], np.asarray(bad, np.int32), 1e-9)


def test_default_layer_visibility_used_for_bare_faces():
    from core.layers import DEFAULT_LAYER

    scene = Scene()
    layer = scene.layer(DEFAULT_LAYER)
    bare, tagged, *_ = surface()
    tagged.attrs["layer"] = DEFAULT_LAYER
    for shown in (True, False, True):
        layer.visible = shown
        assert list(scene.visible_faces([bare, tagged, bare])) == (
            [bare, tagged, bare] if shown else [])


def test_new_batch_rereads_shared_positions():
    face = surface()[1]
    before = face.loop[0].position.x()

    def frames():
        yield from [face] * 4096
        face.loop[0].position.setX(before + 7.)
        yield face

    first, second = export_triangle_batches(frames())
    assert first[-1, 0, 0] == before
    assert second[0, 0, 0] == before + 7.


def test_interior_filter_also_precedes_custom_visibility():
    scene = Scene()
    a, b, *_ = surface()
    b.interior = True
    assert list(scene.visible_faces([a, b])) == [a, b]
    assert list(scene.visible_faces([a, b], include_interior=False)) == [a]
    seen = []
    scene.entity_visible = lambda f: seen.append(f) or True
    assert list(scene.visible_faces([a, b], include_interior=False)) == seen == [a]


def test_sorted_heights_match_full_plane_scans():
    from core._native import native

    rng = np.random.default_rng(46018)
    xyz = rng.uniform(-4., 4., size=(4119, 3, 3))
    xyz[0, 1, 0] = np.nan
    xyz[1, 2, 1] = np.inf
    xyz[2, 2, 2] = np.nan
    xyz[3, 2, 2] = np.inf
    xyz[4:10, 1, 2] = 1e-9
    xyz[10:20, 0, 2] = np.nextafter(1e-9, np.inf)
    xyz[20:30, 0, 2] = np.nextafter(1e-9, -np.inf)
    levels = np.array([-5., -3., -.25, -0., 0., 0., 1e-9, 1., 2., 5.])
    rows = native.clip_section_heights(xyz, levels)
    for (chords, idx), level in zip(rows, levels, strict=True):
        _, (points, src) = native.clip_section_triangles(xyz, [0., 0., 1., level], True)
        assert np.array_equal(idx, src)
        assert np.array_equal(chords, points, equal_nan=True)
        good = np.isfinite(points)
        assert chords[good].tobytes() == points[good].tobytes()
    assert not native.clip_section_heights(xyz, levels[:0])
    for values in ([2., 1.], [0., np.inf], [np.nan], [0.] * 2002):
        with pytest.raises(ValueError, match="sorted finite heights"):
            native.clip_section_heights(xyz, np.array(values))
    with pytest.raises(ValueError):
        native.clip_section_heights(xyz[:, :2], levels)
    with pytest.raises(ValueError):
        native.clip_section_heights(xyz, levels[::2])


def test_duplicate_heights_keep_their_individual_ink_and_drop_zero_length(monkeypatch):
    from types import SimpleNamespace

    scene = Scene()
    group = Group()
    group.ext = {terrain.KEY: {"spacing": 1., "datum_alt": float(2**54)}}
    scene.groups.append(group)
    xyz = np.asarray([[(0, 0, -8), (1, 0, 8), (0, 1, 8)],
                      [(0, 0, 0), (1, 0, 1), (0, 1, 1)]], np.float64)
    monkeypatch.setattr(terrain, "_surface_data", lambda doc, target: (xyz, None))
    lines = terrain.contours(SimpleNamespace(scene=scene, terrain_cache=(scene.version, {})))
    assert len(lines) == 12
    assert all(line["points"][0] != line["points"][1] for line in lines)
    major, minor = [156, 147, 133], [187, 178, 165]
    assert sum(line["ink"] == major for line in lines) == 2
    assert [line["ink"] for line in lines if line["points"][0][2] == 0.] == [
        minor, minor, major, minor]


def test_contour_cache_owns_only_packed_coordinates(monkeypatch):
    from types import SimpleNamespace
    import copy

    scene = Scene()
    g = Group()
    g.ext = {terrain.KEY: {"spacing": .25}}
    g.mesh.add_face([V(0., 0., 0.), V(1., 0., 1.), V(0., 1., 1.)])
    scene.groups.append(g)
    doc = SimpleNamespace(scene=scene, terrain_cache=(None, {}))
    visits = []
    original = terrain._contour_levels

    def trace(xyz, spacing, altitude):
        visits.append((len(xyz), spacing, altitude))
        yield from original(xyz, spacing, altitude)

    monkeypatch.setattr(terrain, "_contour_levels", trace)
    initial = terrain.contours(doc)
    expected = copy.deepcopy(initial)
    initial[0]["points"][0][0] = 17.
    initial[0]["ink"][2] = -1
    initial.clear()
    assert terrain.contours(doc) == expected
    assert visits == [(1, .25, 0.)]
    g.ext[terrain.KEY]["datum_alt"] = .125
    assert terrain.contours(doc) != expected
    g.ext[terrain.KEY]["spacing"] = .5
    assert len(terrain.contours(doc)) == 2
    assert visits[-2:] == [(1, .25, .125), (1, .5, .125)]
    g.xform = QMatrix4x4()
    g.xform.translate(0., 0., 1.)
    scene.version += 1
    moved = terrain.contours(doc)
    assert min(row["points"][0][2] for row in moved) > 1.
    assert len(visits) == 4
    # More output than fits is served completely without retaining a prefix.
    monkeypatch.setattr(terrain, "_CONTOUR_BYTES", 1)
    scene.version += 1
    assert terrain.contours(doc) == moved
    assert terrain.contours(doc) == moved
    assert len(visits) == 6


def test_nonzero_native_chords_keep_original_rows():
    from core._native import native

    xyz = np.array([[[0., 0., 0.], [1., 0., 1.], [0., 1., 1.]],
                    [[0., 0., -1.], [1., 0., 1.], [0., 1., 1.]]])
    levels = np.array([0., 0., 0.5])
    rows = native.clip_section_heights(xyz, levels, nonzero=True)
    assert [r.tolist() for _, r in rows] == [[1], [1], [0, 1]]
    for height, (points, ids) in zip(levels, rows, strict=True):
        _, (ref, indices) = native.clip_section_triangles(xyz, [0., 0., 1., height], True)
        good = np.any(ref[:, 0] != ref[:, 1], axis=1)
        assert points.tobytes() == ref[good].tobytes()
        assert ids.tolist() == indices[good].tolist()


def test_quad_blocks_match_individual_concave_sliver_twisted_and_reversed_faces():
    from core._native import native, qt_hypot

    hypot = qt_hypot()
    if hypot is None:
        pytest.skip("this platform supplies Qt projections for all quads")
    rows = []
    for z in (0., .25, -1.):
        for end in ((.125, .125, z), (3., 0., z), (.75, -.1, z), (2., 2., z)):
            for span in (1.e-9, 1., -3.):
                ring = [Vertex(V(*v)) for v in ((0., 0., 0.), (2., 0., 0.), end, (0., span, 0.))]
                rows.extend([Face(ring), Face(ring[::-1])])
    faces = rows * 60
    expected = by_face(faces, None)
    received = np.concatenate(list(export_triangle_batches(faces)), dtype=np.float64)
    assert received.tobytes() == expected.tobytes()
    empty = np.empty(0, dtype=np.int32)
    assert native.export_quad_positions([], empty, 1e-9, hypot).shape == (0, 3, 3)
    with pytest.raises((TypeError, ValueError)):
        native.export_quad_positions([[[0., 0., 0.]]], empty, 1e-9, hypot)
    for n in (3, 4):
        with pytest.raises(ValueError):
            native.export_quad_positions([], np.zeros(n, dtype=np.int32), 1e-9, hypot)
    with pytest.raises(ValueError):
        native.export_quad_positions([], empty, 1e-9, "unknown")
