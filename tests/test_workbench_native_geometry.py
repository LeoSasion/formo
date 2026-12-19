# SPDX-License-Identifier: GPL-3.0-or-later
"""Contracts shared by the Workbench wire geometry and the native modeling kernels."""
import numpy as np
import pytest
from PySide6.QtGui import QVector3D

from core import _native
from core.mesh import Face, Vertex
from core.orient import _face_shape, triangulate_face_indices
from scripts import formo_workbench as wb


def face(*points):
    return Face([Vertex(QVector3D(*p)) for p in points])


@pytest.mark.parametrize("calibrate", [False, True])
def test_display_filter_uses_f64_3d_area_and_includes_equal_threshold(monkeypatch, calibrate):
    # Three f32 inputs straddling the f64 threshold, including exact equality.
    triangles = [face((0, 0, 0), (2e-9, -13 * 2**-31, 0), (n * 2**-50, 1, 0))
                 for n in (10520232, 10520233, 10520234)]
    # Subtracting in f32 collapses the first triangle. Projecting to XY loses
    # the second one. Both are large enough under the 3D export contract.
    triangles.extend([
        face((1, 0, 0), (1e-9, 1, 0), (-1.1e-9, 1, 0)),
        face((0, 0, 0), (1, 0, 0), (0, 1.5e-9, 1.5e-9)),
    ])
    monkeypatch.setattr(_native, "_hypot", _native._UNSET)
    actual = wb.placement_triangles(triangles, calibrate=calibrate)
    assert [len(actual[f]) for f in triangles] == [0, 1, 1, 1, 1]
    assert list(actual) == triangles


def test_filtered_offsets_keep_empty_faces_and_unfiltered_edit_probes():
    faces = [
        face((0, 0, 0), (1, 0, 0), (2, 0, 0), (0, 1, 0)),
        face((1, 0, 0), (2, 0, 0), (3, 0, 0)),
        face((0, 0, 1), (1, 0, 1), (0, 1, 1)),
        face((1, 1, 1), (1, 1, 1), (1, 1, 1)),
    ]
    shapes = {f: _face_shape(f) for f in faces}
    indices, offsets = wb._placement_indices(shapes, calibrate=True)
    assert indices.dtype == np.uint32
    assert offsets.dtype == np.intp
    assert offsets.tolist() == [0, 1, 1, 2, 2]
    assert indices.tolist() == [[0, 2, 3], [7, 8, 9]]
    _, all_indices, counts, probes = triangulate_face_indices(shapes, probes=True)
    assert counts.tolist() == [2, 1, 1, 1]
    assert len(probes) == len(faces)
    assert all_indices.tolist() == [[0, 1, 2], [0, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]]


def test_empty_display_batch_still_has_an_initial_offset():
    indices, offsets = wb._placement_indices({}, calibrate=False)
    assert indices.shape == (0, 3)
    assert offsets.tolist() == [0]


@pytest.mark.parametrize("seed", [184, 922])
def test_sequential_weld_matches_bulk_first_use_for_mixed_cells(seed):
    from core import lazy_mesh

    rng = np.random.default_rng(seed)
    # Dense cells cross the 1e-4 weld boundary. Interleave isolated cells
    # and repeat some points, including the sign bit of zero.
    points = rng.integers(-3, 4, size=(200, 3)) * 1e-4
    points[::5] += rng.integers(-50, 50, size=(40, 3))
    points = np.vstack(([-0., 0., 0.], points, points[::-1], [0., 0., 0.])).astype(np.float32)
    native = _native.require()
    bulk, ids, source = native.weld_points(points, 1e4, 1e-8)
    ordered, indices, origin = native.weld_points(points, 1e4, 1e-8, sequential=True)
    order = np.argsort(source, kind="stable")
    rank = np.empty_like(order)
    rank[order] = np.arange(len(order))
    np.testing.assert_array_equal(indices, rank[ids])
    np.testing.assert_array_equal(origin, source[order])
    assert ordered.tobytes() == bulk[order].tobytes() == points[origin].tobytes()
    vertices, from_input = lazy_mesh.weld(points, sequential=True)
    assert vertices.dtype == np.float64 and from_input.dtype == np.int64
    assert vertices.tobytes() == ordered.astype(np.float64).tobytes()
    np.testing.assert_array_equal(from_input, indices)


@pytest.mark.parametrize("flag", [1, 0, None, np.int64(1)])
def test_sequential_weld_flag_preserves_python_truthiness(flag):
    from core.lazy_mesh import weld

    rows = [[0., 0., 0.], [3., 0., 0.], [6e-5, 0., 0.]]
    _, ids = weld(rows, sequential=flag)
    assert ids.tolist() == ([0, 1, 0] if flag else [1, 0, 1])


def test_weld_probes_keep_priority_unclaimed_cells_and_exact_half_steps():
    native = _native.require()
    # In the middle cell both neighbours match. Visit the negative one first
    # and do not reserve this cell when a previous neighbour wins.
    rows = np.array([[x, 0., 0.] for x in (7.5e-5, 3., -7.5e-5, 0., 4.9e-5)], dtype=np.float32)
    _, ids, origin = native.weld_points(rows, 1e4, 1e-8, sequential=True)
    assert ids.tolist() == [0, 1, 2, 2, 0]
    assert origin.tolist() == [0, 1, 2]

    # 0.03125 is exactly representable and maps to 312.5, rounded to 312.
    rows = np.array([[.03125] * 3, [3., 0., 0.], [.03116] * 3], dtype=np.float32)
    _, ids, origin = native.weld_points(rows, 1e4, 1e-8, sequential=True)
    assert ids.tolist() == [0, 1, 0]
    assert origin.tolist() == [0, 1]


@pytest.mark.parametrize("calibrate", [False, True])
def test_planarity_uses_every_hole_and_preserves_the_cold_path(monkeypatch, calibrate):
    from core.arrangement import coplanar_plane

    axis = face((0, 0, 0), (1, 0, 0), (0, 1, 0))
    warped = face((0, 0, 0), (6, 0, 0), (6, 3, 0), (0, 3, 0))
    warped.hole_loops = [
        face((1, 1, 0), (1, 2, 0), (2, 2, 0), (2, 1, 0)).loop,
        face((4, 1, 0), (4, 2, 0), (5, 2, 0), (5, 1, 0.001)).loop,
    ]
    tilted = face((0, 0, 0), (1, 0, 1), (0, 1, 1))
    shapes = {f: _face_shape(f) for f in (axis, warped, tilted)}
    flags = np.full(3, 65, np.int8)
    monkeypatch.setattr(_native, "_hypot", _native._UNSET)
    triangulate_face_indices(shapes, calibrate=calibrate, planarity=flags)
    known = _native.qt_hypot(calibrate=False) is not None
    assert flags.tolist() == ([1, 0, 1] if known else [1, -1, -1])

    cases = list(shapes)
    cases.extend(face((0, 0, 0), (1, 0, 0), (0, n, 0), (0, 0, 1e-4))
                 for n in (1 + 2**-17, 1 + 2**-16, 1 - 2**-17, 1 - 2**-16))
    cases.append(face((0, 0, 0), (4096, 3072, 0), (0, 0, 1)))
    expected = {f for f in cases if coplanar_plane(
        p for ring in (f.vertices, *f.holes) for p in ring) is None}
    assert expected.intersection(shapes) == {warped}
    actual = set()
    wb.placement_triangles(cases, calibrate=calibrate, nonplanar=actual)
    assert actual == expected
    assert (_native._hypot is _native._UNSET) == (not calibrate)


def test_planarity_rejects_bad_buffers_before_writing():
    shape = face((0, 0, 0), (1, 0, 0), (0, 1, 0))
    shapes = {shape: _face_shape(shape)}
    flags = np.full(2, 65, np.int8)
    with pytest.raises(ValueError):
        triangulate_face_indices(shapes, planarity=flags)
    assert flags.tolist() == [65, 65]
    flags.setflags(write=False)
    with pytest.raises(ValueError, match="planarity must be writable"):
        triangulate_face_indices(shapes, planarity=flags[:1])
    assert flags.tolist() == [65, 65]


def test_translated_prototypes_keep_frame_scale_and_editability_through_history():
    from PySide6.QtGui import QMatrix4x4
    from core.group import Group, frame_axes, group_frame
    from core.group_scale import group_scale

    doc = wb.Document()
    source = Group(name="Source")
    source.mesh.add_face([QVector3D(*p) for p in [(0, 0, 0), (1, 0, 0), (0, 1, 0)]])
    groups = [source] + [Group(mesh=source.mesh, name=name) for name in
                         ("Moved", "Custom axes", "Mirrored", "Scaled", "Hidden", "Locked")]
    for i, group in enumerate(groups):
        group.component = True
        group.xform = QMatrix4x4()
        group.xform.translate(i * 2, 0, 0)
    groups[2].axes = QMatrix4x4()
    groups[2].axes.rotate(37, 0, 0, 1)
    groups[2].axes.scale(2, 3, 4)
    groups[3].xform.scale(-1, 1, 1)
    groups[4].xform.scale(2, 3, 4)
    groups[5].hidden = True
    groups[6].locked = True
    doc.scene.groups.extend(groups)
    try:
        for command in [None, {"op": "rotate", "id": groups[1].uid, "angle_deg": 90,
                               "axis": [0, 0, 1], "center": [0, 0, 0]},
                        {"op": "undo"}, {"op": "redo"}]:
            if command:
                doc.command(command)
            snapshot = doc.snapshot("component", prototypes=True)
            obj = {row["id"]: row for row in snapshot["objects"]}
            for group in groups:
                row = obj[group.uid]
                axes = [a.toTuple() for a in frame_axes(group_frame(group))[1:]]
                assert wb._compact_json(row["axes"]) == wb._compact_json(axes)
                assert row["scale"] == group_scale(group)
                assert row["editable"] == (doc.scene.entity_visible(group)
                                           and doc.scene.entity_selectable(group))
            expected = {source.uid, groups[2].uid}
            if command is None or command["op"] == "undo":
                expected.add(groups[1].uid)
            assert {p["object"] for p in snapshot["mesh"]["prototype_placements"]} == expected
            assert wb._snapshot_json(snapshot) == wb._compact_json(snapshot).encode()
    finally:
        doc.close()


@pytest.mark.parametrize("size", [0, 1, 255, 256, 10_000])
def test_snapshot_json_matches_standard_bytes_for_edits_and_small_patches(size):
    point = (0.0, -0.0, 1.2e-11)
    other = (1e27, -1e-9, 75.25)
    name = '玻璃 \\ " {mesh} \n\t🌲'
    face_id = "face-0123"
    triangle = {"points": [point, other, point], "object": face_id, "uv": [(2.5, -0.25)] * 3,
                "texture": name, "color": [128, 127, 0, 255],
                "back": {"color": [0, 127, 3, 255], "material_rgba": [0.1, 0.2, 0.3, 0.75]}}
    edge = {"points": [point, other], "object": None, "boundary": True, "soft": False,
            "normals": (point, other), "copy_faces": [face_id], "curve": str(2**64)}
    mesh = {"appearance": {}, "edges": [edge] * (size // 2), "groups": [],
            "triangles": [triangle] * (size - size // 2),
            "face_outlines": [{"object": face_id, "loops": [[point, other, point]]}]}
    state = {"name": name, "mesh": mesh, "revision": "v3", "objects": [{"id": face_id}]}
    assert wb._snapshot_json(state) == wb._compact_json(state).encode()
    assert wb._snapshot_json({"name": name}) == wb._compact_json({"name": name}).encode()
    if size:
        triangle["uv"] = [(float("nan"), 0.)]
        with pytest.raises(ValueError):
            wb._snapshot_json(state)


def test_geometry_encoder_retains_pair_and_checks_outline_numbers():
    from json.encoder import encode_basestring_ascii

    native = _native.require()
    name = 'face-"滑动\\'
    tri = [{"points": [(1e-20, 0., -0.)] * 3, "object": name}]
    edges = [{"id": "edge", "object": name, "hidden": True, "curve": None}]
    outlines = [{"object": name, "loops": [[(1e-20, 0., -0.)] * 3]}]
    args = (tri, edges, encode_basestring_ascii, wb._compact_json)
    pair = native.workbench_geometry_json(*args)
    assert pair == tuple(wb._compact_json(value).encode() for value in [tri, edges])
    triple = native.workbench_geometry_json(*args, outlines=outlines)
    assert triple == (*pair, wb._compact_json(outlines).encode())
    outlines[0]["loops"][0][2] = (0., 1., float("inf"))
    with pytest.raises(ValueError):
        native.workbench_geometry_json(*args, outlines=outlines)


@pytest.mark.parametrize("outlines", [False, True])
def test_object_rows_keep_python_float_spelling(outlines):
    class Number(float):
        def __repr__(self):
            return "not JSON"

        def __float__(self):
            return 42.0

    point = (1.0, -0., 1e-30)
    edge = {"points": [point, point], "object": "glass"}
    mesh = {"triangles": [], "edges": [edge] * 256}
    if outlines:
        mesh["face_outlines"] = []
    row = {"name": "🍃 \\ \" \ud800", "kind": "group", "editable": True,
           "bounds": [[np.float64(-0.), np.float64(1e-7), Number(1.0)], [0., 0., 0.]],
           "axes": [point, point, point]}
    state = {"objects": [row], "mesh": mesh}
    assert wb._snapshot_json(state) == wb._compact_json(state).encode()
    state.pop("objects")
    assert wb._snapshot_json(state) == wb._compact_json(state).encode()


@pytest.mark.parametrize("mode", ["faces_and_edges", "faces", "edges"])
def test_large_json_uses_one_plan_for_bounds_and_editable_topology(monkeypatch, mode):
    from core import lazy_mesh
    from core.mesh import Mesh
    from formats import igz

    monkeypatch.setattr(igz, "_BULK_MIN", 1)
    a, b, c, d = [0, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0]
    hole = [[1, 1, 0], [1, 2, 0], [2, 2, 0], [2, 1, 0]]
    edges = [{"a": a, "b": b, "soft": True, "curve": 1, "layer": "A"},
             {"a": b, "b": a, "hidden": True, "curve": 2, "layer": "层"},
             {"a": a, "b": [6e-5, 0, 0]}, {"a": d, "b": c, "layer": ""}]
    faces = [{"vertices": [a, b, c, d], "holes": [hole], "mat": "paint"},
             {"vertices": [a, d, b], "color": [.2, .3, .4]}]
    raw = {"edges": edges if mode != "faces" else [], "faces": faces if mode != "edges" else []}
    reference = Mesh()
    igz._load_mesh_json(reference, igz._payload_from_arrays(igz._json_arrays(raw)))
    mesh = Mesh()
    igz._load_mesh(mesh, raw)
    assert type(mesh) is wb.DeferredMesh
    wb._prepare_placement_mesh(mesh)
    assert type(mesh) is wb.DeferredMesh and "_deferred_plan" in mesh.__dict__

    def unexpected(*args, **kwargs):
        pytest.fail("bounds and materialisation must reuse the existing topology")

    monkeypatch.setattr(lazy_mesh, "weld", unexpected)
    monkeypatch.setattr(igz, "_payload_from_arrays", unexpected)
    np.testing.assert_array_equal(wb._local_points(mesh), wb._local_points(reference))

    assert _mesh_signature(mesh) == _mesh_signature(reference)


def _mesh_signature(m):
    vertices = {v: i for i, v in enumerate(m.vertices)}
    faces = {f: i for i, f in enumerate(m.faces)}
    return ([v.position.toTuple() for v in m.vertices],
            [(k, vertices[v]) for k, v in m._registry.items()],
            [(vertices[e.v0], vertices[e.v1], e.soft, e.hidden, e.curve, e.layer, e.material,
              [faces[f] for f in e.faces]) for e in m.edges],
            [([[vertices[v] for v in ring] for ring in (f.loop, *f.hole_loops)], f.attrs)
             for f in m.faces], m._mut_serial, m._chunk_dirty)


@pytest.mark.parametrize("packed", [False, True])
def test_binary_placements_share_the_igz_plan_for_bounds_and_editing(monkeypatch, packed):
    from core import lazy_mesh
    from core.mesh import Mesh
    from formats import igz

    source = Mesh()
    v = QVector3D
    slab = source.add_face([v(), v(4, 0, 0), v(4, 4, 0), v(0, 4, 0)],
                           [[v(1, 1, 0), v(1, 2, 0), v(2, 2, 0), v(2, 1, 0)]])
    slab.attrs.update(mat="slab", opacity=.25)
    source.add_face([v(), v(4, 0, 0), v(4, 0, 2)])
    source.edges[0].material = {"mat": "trim", "color": [0., .5, .2]}
    seam = source.add_edge(v(9, 9, 0), v(9, 9, 1))
    seam.soft, seam.hidden, seam.curve, seam.layer = True, True, 12, "构造"
    blobs = {}
    meta = igz._pack_geometry(source, blobs)
    key = meta["member"]
    if packed:
        blobs[key] = b"\0" + blobs[key]
        for layout in meta["arrays"].values():
            layout[2] += 1
    mesh, reference = Mesh(), Mesh()
    for m in (mesh, reference):
        igz._load_geometry(m, meta, blobs)
        assert type(m) is wb.DeferredMesh
    expected = _mesh_signature(reference)
    builder = mesh.__dict__["_deferred_build_from_plan"]
    wb._prepare_placement_mesh(mesh)
    assert mesh.__dict__["_deferred_build_from_plan"] is builder
    assert type(mesh) is wb.DeferredMesh and "_deferred_plan" in mesh.__dict__

    def unexpected(*args, **kwargs):
        pytest.fail("a single binary edit plan must cover bounds and materialisation")

    monkeypatch.setattr(lazy_mesh, "weld", unexpected)
    monkeypatch.setattr(igz, "_build_geometry", unexpected)
    np.testing.assert_array_equal(wb._local_points(mesh), wb._local_points(reference))
    assert _mesh_signature(mesh) == expected


@pytest.mark.parametrize("damaged", [np.nan, np.inf, -np.inf])
def test_nonfinite_binary_points_keep_igz_record_filter(monkeypatch, damaged):
    from core.mesh import Mesh
    from formats import igz

    source = Mesh()
    source.add_edge(QVector3D(), QVector3D(1, 0, 0))
    source.add_edge(QVector3D(4, 0, 0), QVector3D(5, 0, 0))
    blobs = {}
    meta = igz._pack_geometry(source, blobs)
    key = meta["member"]
    blobs[key] = bytearray(blobs[key])
    rows = igz._geometry_arrays(meta, blobs[key])
    rows["pos"][0, 0] = damaged
    monkeypatch.setattr(igz, "_dropped_nonfinite", [0])
    mesh = Mesh()
    igz._load_geometry(mesh, meta, blobs)
    wb._prepare_placement_mesh(mesh)
    assert "_deferred_plan" not in mesh.__dict__
    np.testing.assert_array_equal(wb._local_points(mesh), [[4., 0., 0.], [5., 0., 0.]])
    assert len(mesh.edges) == 1 and igz._dropped_nonfinite == [1]
    assert mesh.edges[0].a == QVector3D(4, 0, 0)
    assert len(mesh.vertices) == 2


def test_dense_placement_bounds_match_first_extrema_on_strided_rows():
    native = _native.require()
    points = np.array([[-0., 0., 1.], [0., -0., 1. + 2**-50],
                       [3., 4., 1. - 2**-50], [np.nan, 1., -1e-310]], np.float64)
    padded = np.zeros(2, dtype=[("xyz", "f8", (3,)), ("flag", "u1")])["xyz"]
    padded[:] = [[1, 2, 3], [4, 5, 6]]
    for rows in (points[:1], points, points[::-1], points[::2], points[:, ::-1],
                 np.asfortranarray(points), np.broadcast_to(points[0], (5, 3)), padded, padded[::-1]):
        got = native.placement_bounds(rows)
        expected = wb.bounds(rows)
        assert isinstance(got, list) and all(isinstance(corner, list) for corner in got)
        np.testing.assert_array_equal(np.asarray(got).view(np.uint64),
                                      np.asarray(expected).view(np.uint64))
    assert native.placement_bounds(points[:0]) is None
    with pytest.raises(ValueError, match="Expected xyz positions"):
        native.placement_bounds(points[:, :2])


def test_snapshot_bounds_use_real_transformed_vertices_and_empty_groups():
    from PySide6.QtGui import QMatrix4x4
    from core.group import Group, placement_points

    doc = wb.Document()
    group = Group(name="Rotated triangle")
    group.mesh.add_face([QVector3D(*v) for v in [(0, 0, 0), (2, 0, 0), (0, 1, 0)]])
    group.xform = QMatrix4x4()
    group.xform.translate(.125, -.25, 1e7)
    group.xform.rotate(37.5, 0, 0, 1)
    group.xform.scale(-.2, 2.3, .8)
    empty = Group(name="Empty")
    doc.scene.groups.extend([group, empty])
    try:
        first, second = doc.snapshot("bounds")["objects"]
        assert wb._compact_json(first["bounds"]) == wb._compact_json(wb.bounds(placement_points(group)))
        assert second["bounds"] is None
    finally:
        doc.close()


@pytest.mark.parametrize("size", [0, 1, 255, 256, 4097])
@pytest.mark.parametrize("outlines", [False, True])
def test_transform_tables_match_the_original_wire_at_cache_boundaries(size, outlines):
    unit = [(1., 0., -0.), (0., 1., 0.), (0., 0., 1.)]
    groups = [f'窗框 \u0000 {i} \\ " \ud800' for i in range(size)]
    objects = [{"id": k, "axes": list(unit)} for k in groups]
    mesh = {"edges": [{"object": "e"}] * 256, "triangles": [],
            "frames": {row["id"]: row["axes"] for row in objects},
            "instance_placements": {k: [1., -0., 2.5e-30, 0.] * 3 + [float(i), 1e20, 0., 1.]
                                    for i, k in enumerate(groups)},
            "prototype_placements": [{"object": k, "prototype": 2, "triangles_at": i, "edges_at": i}
                                      for i, k in enumerate(groups)]}
    if outlines:
        mesh["face_outlines"] = []
    state = {"objects": objects, "mesh": mesh,
             "outliner_groups": [{"id": k, "parent": None, "component": True} for k in groups]}
    assert wb._snapshot_json(state) == wb._compact_json(state).encode()
    if groups:
        obj = groups[-1]
        objects[-1]["axes"][1] = (-0., 0., 1e28)
        mesh["instance_placements"][obj][-2] = np.float64(-0.)
        assert wb._snapshot_json(state) == wb._compact_json(state).encode()
        mesh["frames"][33] = mesh["frames"].pop(obj)
        state.pop("objects")
        assert wb._snapshot_json(state) == wb._compact_json(state).encode()
        mesh["instance_placements"][obj][-1] = float("nan")
        with pytest.raises(ValueError):
            wb._snapshot_json(state)


def test_absent_or_null_optional_tables_keep_stdlib_semantics():
    mesh = {"triangles": [], "edges": [{}] * 256, "frames": None, "instance_placements": None}
    state = {"mesh": mesh, "outliner_groups": None}
    assert wb._snapshot_json(state) == wb._compact_json(state).encode()
