import pytest

from scripts import workbench_console
from scripts.formo_workbench import Document, WorkbenchServer


def test_console_keeps_inspection_and_failed_edits_out_of_history():
    doc = Document()
    doc.history.set_limit(1)
    doc.command({"op": "line", "start": [0, 0, 0], "end": [1, 0, 0]})
    saved = doc.history.state
    doc.command({"op": "undo"})
    assert workbench_console.run(doc, "len(mesh.edges)")["output"] == "0\n"
    assert workbench_console.run(doc, "counter = 12")["refresh"] is False
    assert workbench_console.run(doc, "counter")["output"] == "12\n"
    failed = workbench_console.run(doc, "mesh.add_edge(QVector3D(), QVector3D(3,0,0)); raise ValueError('test')")
    assert failed["rolled_back"] and failed["refresh"] and "ValueError: test" in failed["error"]
    assert not doc.scene.mesh.edges and not doc.history.undo_stack
    doc.command({"op": "redo"})
    assert doc.history.state == saved and len(doc.scene.mesh.edges) == 1


def test_console_uses_current_scene_and_one_history_entry():
    doc = Document()
    result = workbench_console.run(doc, "groups.append(Group(name='Console group'))")
    assert result["refresh"] and not result["rolled_back"] and len(doc.history.undo_stack) == 1
    assert doc.scene.groups[-1].name == "Console group"
    doc.command({"op": "undo"})
    assert not doc.scene.groups
    doc.command({"op": "redo"})
    assert doc.scene.groups[-1].name == "Console group"


def test_existing_properties_are_undoable_and_failure_preserves_redo():
    doc = Document()
    def run(source):
        return workbench_console.run(doc, source)

    run("g = Group(name='A'); groups.append(g); g.ext = {'tag': {'number': 1}}")
    g, layer = doc.scene.groups[0], doc.scene.layers[0]
    saved = doc.history.state
    revision = doc.revision
    assert run("g.name = 'B'; layers[0].locked = True; g.ext['tag']['number'] = 2")["refresh"]
    edited = doc.history.state
    assert edited != saved and doc.revision != revision
    assert g.name == "B" and layer.locked and g.ext["tag"]["number"] == 2
    doc.command({"op": "undo"})
    assert doc.history.state == saved and doc.scene.groups[0] is g
    assert g.name == "A" and not layer.locked and g.ext["tag"]["number"] == 1
    result = run("g.name = 'C'; g.ext['tag']['number'] = 3; layers[0].locked = True; raise ValueError('bad')")
    assert result["rolled_back"] and "ValueError: bad" in result["error"]
    assert doc.history.state == saved and g.name == "A" and not layer.locked
    assert g.ext["tag"]["number"] == 1
    doc.command({"op": "redo"})
    assert doc.history.state == edited and g.name == "B" and layer.locked
    assert g.ext["tag"]["number"] == 2


def test_console_reverts_shared_mesh_and_nested_paint_without_replacing_objects():
    from PySide6.QtGui import QVector3D as V
    from core.group import Group

    doc = Document()
    group = Group()
    doc.scene.groups.extend([group, Group(group.mesh)])
    face = doc.scene.mesh.add_face([V(), V(1, 0, 0), V(0, 1, 0)])
    face.attrs["texture"] = {"path": "old"}
    source = ("groups[0].mesh.add_edge(QVector3D(), QVector3D(1,0,0)); "
              "mesh.faces[0].attrs['texture']['path'] = 'new'")
    assert workbench_console.run(doc, source + "; raise ValueError()")["rolled_back"]
    assert not group.mesh.edges and face.attrs["texture"]["path"] == "old"
    assert workbench_console.run(doc, source)["refresh"]
    assert len(group.mesh.edges) == 1 and face.attrs["texture"]["path"] == "new"
    doc.command({"op": "undo"})
    assert not group.mesh.edges and face.attrs["texture"]["path"] == "old"
    doc.command({"op": "redo"})
    assert doc.scene.groups[1].mesh is group.mesh and len(group.mesh.edges) == 1
    assert face.attrs["texture"]["path"] == "new"


def test_console_tracks_existing_sheet_items_in_place():
    from core.composition import Composicion, MarcoVista

    doc = Document()
    frame = MarcoVista(x_mm=10)
    sheet = Composicion(name="Plan", frames=[frame])
    doc.scene.compositions.append(sheet)
    source = "s = scene.compositions[0]; s.name = 'Detail'; s.frames[0].x_mm = 30"
    assert workbench_console.run(doc, source + "; raise ValueError()")["rolled_back"]
    assert sheet.name == "Plan" and frame.x_mm == 10
    assert workbench_console.run(doc, source)["refresh"]
    doc.command({"op": "undo"})
    assert sheet.name == "Plan" and sheet.frames[0] is frame and frame.x_mm == 10
    doc.command({"op": "redo"})
    assert sheet.name == "Detail" and frame.x_mm == 30


def test_console_geodata_rollback_and_history_preserve_record_identity():
    from PySide6.QtGui import QVector3D
    from georef.geopath import GeoPath
    from georef.points import GeoPoint

    doc = Document()
    point = GeoPoint(QVector3D(1, 2, 3), "A")
    path = GeoPath([QVector3D(), QVector3D(3, 4, 7)])
    doc.scene.geo_points.append(point)
    doc.scene.geo_paths.append(path)
    before = point.to_dict(), path.to_dict()
    source = ("scene.geo_points[0].position.setX(8); scene.geo_points[0].name = 'B'; "
              "scene.geo_paths[0].points[1].setZ(10)")
    assert workbench_console.run(doc, source + "; raise ValueError()")["rolled_back"]
    assert (point.to_dict(), path.to_dict()) == before
    assert not doc.history.undo_stack
    path._surface_tris = []
    assert workbench_console.run(doc, source)["refresh"]
    assert path._surface_tris is None
    assert point.name == "B" and point.position.x() == 8 and path.points[1].z() == 10
    doc.command({"op": "undo"})
    assert (point.to_dict(), path.to_dict()) == before
    doc.command({"op": "redo"})
    assert doc.scene.geo_points[0] is point and doc.scene.geo_paths[0] is path
    assert point.name == "B" and point.position.x() == 8 and path.points[1].z() == 10


def test_console_resolves_viewport_selection_and_clears_stale_targets():
    doc = Document()
    doc.command({"op": "line", "start": [0, 0, 0], "end": [1, 0, 0]})
    doc.snapshot("session")
    edge, key = next(iter(doc.edge_ids.items()))
    revision = doc.revision
    result = workbench_console.run(doc, "len(selection)", ids=[key])
    assert result["output"] == "1\n" and not result["refresh"]
    assert doc.scene.selection == {edge}
    with pytest.raises(ValueError):
        workbench_console.run(doc, "scene.units = 'cm'", ids=["missing"])
    assert workbench_console.run(doc, "len(selection)", ids=[])["output"] == "0\n"
    assert not doc.scene.selection and doc.revision == revision


def test_web_service_has_no_console_capability(tmp_path, monkeypatch):
    monkeypatch.setenv("FORMO_WORKBENCH_DESKTOP_TOKEN", "t" * 48)
    with WorkbenchServer(0, tmp_path) as web, WorkbenchServer(0, None) as desktop:
        assert not web.desktop_token
        assert len(desktop.desktop_token) == 48
