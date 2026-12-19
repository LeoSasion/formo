# SPDX-License-Identifier: GPL-3.0-or-later
"""Geometry stays current while collection and its synchronous readers share totals."""
from types import SimpleNamespace

import pytest
from PySide6.QtGui import QVector3D as V

from core import bim
from core.scene import Scene
from scripts import workbench_bim


def column(mesh):
    vertices = [V(x, y, z) for z in (0, 3) for x, y in ((0, 0), (1, 0), (1, 2), (0, 2))]
    return [mesh.add_face([vertices[i] for i in order]) for order in (
        (0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4),
        (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7))]


def sample(opened=False, cls="IfcColumn"):
    scene = Scene()
    faces = column(scene.mesh)
    bim.tag_faces(faces[:-1] if opened else faces, cls, "柱", 1)
    return SimpleNamespace(scene=scene, context_groups=[], bim_memo={},
                           face_ids={f: str(i) for i, f in enumerate(faces)})


def count_calls(monkeypatch, module, name):
    calls = []
    original = getattr(module, name)

    def counted(*args, **kwargs):
        calls.append(1)
        return original(*args, **kwargs)

    monkeypatch.setattr(module, name, counted)
    return calls


@pytest.mark.parametrize("opened", [False, True])
def test_snapshot_and_csv_measure_each_placement_once(monkeypatch, opened):
    d = sample(opened)
    reads = count_calls(monkeypatch, bim, "_measure_shell")
    row, = workbench_bim.snapshot(d)["objects"]
    assert row["volume"] == (None if opened else 6.)
    assert len(reads) == 1
    fields = bim.quantities_csv(d.scene).splitlines()[1].split(",")
    assert fields[1] == '"柱"' and fields[3] == "m3"
    assert len(reads) == 2


@pytest.mark.parametrize("cls", [*bim.IFC_CLASSES, "IfcBuildingElementProxy"])
@pytest.mark.parametrize("opened", [False, True])
def test_precomputed_quantities_match_unsupplied(cls, opened):
    d = sample(opened, cls)
    obj, = bim.collect_objects(d.scene)
    faces = obj["faces"]
    assert bim.class_quantities(cls, faces) == bim.class_quantities(
        cls, iter(faces), _totals=(obj["area"], obj["volume"]))


def test_do_not_assume_caller_owned_objects_are_fresh():
    d = sample()
    obj, = bim.collect_objects(d.scene)
    assert obj["volume"] == 6.
    for v in d.scene.mesh.vertices:
        if v.position.z():
            v.position.setZ(6.)
    assert bim.object_metrado(obj) == (12., "m3")
    row, = workbench_bim.snapshot(d)["objects"]
    assert row["volume"] == 12.


def test_boundary_counts_use_identity_not_equality():
    from core._native import native

    class Ident:
        def __eq__(self, _):
            raise AssertionError("not a geometric comparison")

        __hash__ = None

    a, b, c, d = [Ident() for _ in range(4)]
    assert native.shell_closed([[a, b, c], [c, b, a]])
    assert not native.shell_closed([[a, b, c], [c, b, d]])
    assert native.shell_closed([[a, a]])
    assert not native.shell_closed([[a]])
    assert not native.shell_closed([[a, b, c]] * 3)


def test_first_triangle_is_reference_not_first_face(monkeypatch):
    d = sample()
    faces = d.scene.mesh.faces

    class Empty:
        loop = []
        hole_loops = []

        def triangulate(self):
            return []

    assert bim.face_set_volume([]) is None
    assert bim.face_set_volume([Empty()]) == 0.
    assert bim.face_set_volume([Empty(), *faces]) == 6.
    assert bim.face_set_volume([faces[0]] * 2) == 0.
    assert bim.face_set_volume([faces[0]] * 3) is None

    def unexpected(*args, **kwargs):
        raise AssertionError("open shell must return before triangulation")

    from core import orient
    monkeypatch.setattr(orient, "triangulate_face_indices", unexpected)
    monkeypatch.setattr(Empty, "triangulate", unexpected)
    assert bim.face_set_volume([Empty(), faces[0]]) is None
    assert bim.face_set_volume([faces[0]]) is None


@pytest.mark.parametrize("no_probe", [False, True])
def test_translated_small_shell_and_rounding(monkeypatch, no_probe):
    import numpy as np
    from core import _native

    if no_probe:
        monkeypatch.setattr(_native, "qt_hypot", lambda **_: None)
    d = sample()
    for v in d.scene.mesh.vertices:
        v.position += V(6_000_000, -123_456, 800)
    faces = d.scene.mesh.faces
    assert bim.face_set_volume(reversed(faces)) == 6.
    with pytest.raises(ValueError, match="triangle coordinates"):
        _native.native.shell_volume(np.zeros((3, 3, 2)))

    def rows(values):
        a = np.zeros((len(values) + 1, 3, 3))
        for i, x in enumerate(values):
            a[i + 1] = np.diag([x, 1., 6.])
        return a

    assert _native.native.shell_volume(rows([2**54, 1, -2**54])) == 0.
    assert _native.native.shell_volume(rows([2**54, -2**54, 1])[:, ::-1]) == 1.


def test_one_measurement_uses_gross_areas_even_when_open():
    from core._native import native, qt_hypot
    import numpy as np

    shapes = [([(0., 0., 0.), (4., 0., 0.), (0., 2., 0.)],
               [[(.25, .25, 0.), (.25, .5, 0.), (.5, .5, 0.)]])]
    raw = native.shell_totals(shapes, False)
    assert raw == ([], [[0., 0., 8.]], None)
    if (h := qt_hypot()) is not None:
        assert native.shell_totals(shapes, False, h) == ([4.], [], None)
    with pytest.raises(ValueError, match="projection"):
        native.shell_totals(shapes, True, None, np.zeros((5, 2)))
    with pytest.raises(ValueError):
        native.shell_totals(shapes, True, "invalid")


def test_duplicate_incidence_is_not_deduplicated(monkeypatch):
    import core._native as engine
    d = sample()
    f = d.scene.mesh.faces[1]
    monkeypatch.setattr(engine, "qt_hypot", lambda **_: None)
    assert bim._measure_shell([f, f]) == (2 * f.area(), 0.)
    assert bim._measure_shell([f, f, f]) == (3 * f.area(), None)


@pytest.mark.parametrize("opened", [False, True])
def test_ifc_geometry_and_quantities_reuse_placed_measurements(monkeypatch, opened, tmp_path):
    from formats.ifc import save_ifc

    d = sample(opened)
    reads = count_calls(monkeypatch, bim, "_measure_shell")
    file = tmp_path / "test.ifc"
    assert save_ifc(d.scene, file) == 1
    assert len(reads) == 1
    text = file.read_text(encoding="ascii")
    assert ("IFCFACETEDBREP(" in text) != opened
    assert ("IFCOPENSHELL(" in text) == opened
    assert ("IFCQUANTITYVOLUME('GrossVolume'" in text) != opened


@pytest.mark.parametrize("closed", [True, False])
def test_step_first_point_spelling_and_hole_references(closed):
    from core._native import native

    outer = [(-0., .0078125, 1.), (0., .0078125, 1.), (0., 0., 0.), (101., 0., 0.)]
    hole = [(1., 0., .0234375), (1., 1., .0234375), (0., 0., 0.)]
    rows, extents = native.ifc_body([[outer, hole], [outer]], 5, 2, closed)
    assert extents == [101., 1., 1.]
    assert rows[:5] == [
        "#5=IFCCARTESIANPOINT((-0.000000,0.007812,1.000000));",
        "#6=IFCCARTESIANPOINT((0.000000,0.000000,0.000000));",
        "#7=IFCCARTESIANPOINT((101.000000,0.000000,0.000000));",
        "#8=IFCPOLYLOOP((#5,#5,#6,#7));",
        "#9=IFCFACEOUTERBOUND(#8,.T.);"]
    assert rows[5] == "#10=IFCCARTESIANPOINT((1.000000,0.000000,0.023438));"
    assert rows[7] == "#12=IFCPOLYLOOP((#10,#11,#6));"
    assert rows[8] == "#13=IFCFACEBOUND(#12,.T.);"
    assert rows[9] == "#14=IFCFACE((#9,#13));"
    assert rows[10] == "#15=IFCPOLYLOOP((#5,#5,#6,#7));"
    assert rows[-3] == ("#18=IFCCLOSEDSHELL((#14,#17));" if closed
                        else "#18=IFCOPENSHELL((#14,#17));")
    with pytest.raises(ValueError, match="outer loop"):
        native.ifc_body([[]], 1, 1, closed)


@pytest.mark.parametrize("word", ["", "BLDG-0001", "A'B", "\\X2\\", "1\n2", "F" * 512])
def test_step_ascii_strings_retain_escapes(word):
    from formats.ifc import _s

    assert _s(word) == "'" + "".join("''" if c == "'" else c for c in word) + "'"


def test_step_body_measures_positions_before_aliasing_or_rounding():
    from core._native import native

    gap = 2.0 ** -22
    p = (0., 2., -1.)
    rows, spans = native.ifc_body([[[p, p, p], [(gap, 2., -1.)] * 3]], 1, 3, False)
    assert sum("IFCCARTESIANPOINT(" in row for row in rows) == 1
    assert spans == [gap, 0., 0.]


def test_edit_targets_preserve_mesh_order_and_exclude_unpublished_ids(monkeypatch):
    from core.group import Group

    scene = Scene()
    owner = Group()
    scene.groups.append(owner)
    faces = column(owner.mesh)
    bim.tag_faces(faces[::2], "IfcWall", "one", 1)
    bim.tag_faces(faces[1::2], "IfcColumn", "two", 2)
    scene.begin_group_edit(owner)
    current = scene.mesh.faces
    ids = {f: str(i) for i, f in reversed(list(enumerate(current))) if i != 1}
    d = SimpleNamespace(scene=scene, context_groups=[], bim_memo={}, face_ids=ids)

    def repeated_scan(*_):
        raise AssertionError("snapshot must not rescan the mesh for each tag")

    monkeypatch.setattr(workbench_bim, "_object_faces", repeated_scan)
    first, second = workbench_bim.snapshot(d)["objects"]
    assert first["targets"] == ["0", "2", "4"]
    assert second["targets"] == ["3", "5"]
    first["targets"].clear()
    bim.tag_faces([current[4]], "IfcColumn", "two", 2)
    first, second = workbench_bim.snapshot(d)["objects"]
    assert first["targets"] == ["0", "2"]
    assert second["targets"] == ["3", "4", "5"]


def test_snapshot_only_computes_takeoffs_that_change_its_area(monkeypatch):
    calls = count_calls(monkeypatch, bim, "object_metrado")
    for cls in ("IfcColumn", "IfcRailing", "IfcDoor", "IfcReinforcingBar", "IfcSlab"):
        d = sample(cls=cls)
        row, = workbench_bim.snapshot(d)["objects"]
        assert row["area"] == (6. if cls == "IfcSlab" else 22.)
        assert row["volume"] == 6.
    assert len(calls) == 1


def test_snapshot_shares_only_equal_labels_in_one_unit_context(monkeypatch):
    from core import units
    from core.group import Group

    d = sample()
    g = Group()
    column(g.mesh)
    bim.tag_group(g, "IfcColumn", "duplicate")
    d.scene.groups.append(g)
    settings = {"length": "cm", "volume": "auto", "area": "auto"}
    monkeypatch.setattr(units, "model_units_of", lambda scene: settings)
    areas = count_calls(monkeypatch, units, "fmt_area_with")
    volumes = count_calls(monkeypatch, units, "fmt_volume_with")
    rows = workbench_bim.snapshot(d)["objects"]
    assert len(rows) == 2
    assert len(areas) == len(volumes) == 1
    for field in ("area_label", "volume_label"):
        assert rows[0][field] == rows[1][field]
    settings["length"] = "m"
    other = workbench_bim.snapshot(d)["objects"]
    assert len(areas) == len(volumes) == 2
    for field in ("area_label", "volume_label"):
        assert rows[0][field] != other[0][field]


def test_placed_takeoff_keeps_welds_holes_and_independent_attributes():
    from PySide6.QtGui import QMatrix4x4
    from core.mesh import Mesh

    mesh = Mesh()
    faces = column(mesh)
    opening = [V(.2, .5, 3), V(.7, .5, 3), V(.3, 1.5, 3)]
    cap = mesh.add_face(faces[1].vertices, [opening])
    faces.append(cap)
    bim.tag_faces(faces, "IfcColumn", "placed", 1)
    matrix = QMatrix4x4()
    matrix.translate(2., -5., 0.)
    matrix.scale(-.5, 2., 1.)
    placed = bim._moved_faces(faces, matrix)
    assert len(placed) == len(faces)
    for src, dst in zip(faces, placed):
        assert dst.vertices == [matrix.map(v) for v in src.vertices]
        assert dst.attrs == src.attrs and dst.attrs is not src.attrs
        assert dst.attrs["ifc"] is src.attrs["ifc"]
    assert placed[-1].holes == [[matrix.map(v) for v in opening]]
    assert placed[-1].loop[0] is placed[1].loop[0]
    placed[-1].attrs.clear()
    assert "ifc" in cap.attrs
