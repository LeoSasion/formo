"""Path handles change georeferenced markup only and keep one history step."""
import pytest
from PySide6.QtGui import QVector3D

from core.history import MoveGeoPathNodeCommand
from georef.geopath import GeoPath
from scripts import workbench_site
from scripts.formo_workbench import Document


@pytest.mark.parametrize("z", [0, 7])
def test_workbench_geopath_node_move_and_history_skip_profiles(z):
    doc = Document()
    try:
        profile = GeoPath([QVector3D(), QVector3D(10, 0, 0)], terrain_uid="terrain")
        doc.scene.geo_paths.append(profile)
        points = [{"mode": "local", "values": xyz} for xyz in [[0, 0, 0], [1, 1, z], [3, 4, 0]]]
        doc.command({"op": "site_path", "points": points, "closed": True})
        before = workbench_site.overlays(doc.scene)["paths"]
        assert len(before) == 1
        doc.command({"op": "site_path_move", "path": 0, "node": 1, "xy": [1, 1]})
        assert len(doc.history.undo_stack) == 1
        doc.command({"op": "site_path_move", "path": 0, "node": 1, "xy": [4, 2]})
        assert isinstance(doc.history.undo_stack[-1], MoveGeoPathNodeCommand)
        assert len(doc.history.undo_stack) == 2
        assert profile.points[1].toTuple() == (10, 0, 0)
        assert not doc.scene.mesh.edges
        after = workbench_site.overlays(doc.scene)["paths"]
        assert after[0]["points"][1] == (4, 2, z)
        doc.command({"op": "undo"})
        assert workbench_site.overlays(doc.scene)["paths"] == before
        doc.command({"op": "redo"})
        assert workbench_site.overlays(doc.scene)["paths"] == after
    finally:
        doc.close()


@pytest.mark.parametrize("path,node,xy", [
    (-1, 0, [1, 2]), (0, -1, [1, 2]), (False, 0, [1, 2]),
    (0, 1, [0, 0]), (0, 1, [0, float("nan")]),
])
def test_invalid_path_drag_keeps_the_original_node(path, node, xy):
    doc = Document()
    try:
        old = GeoPath([QVector3D(), QVector3D(3, 1, 0)])
        doc.scene.geo_paths.append(old)
        with pytest.raises(ValueError):
            doc.command({"op": "site_path_move", "path": path, "node": node, "xy": xy})
        assert old.points[1].toTuple() == (3, 1, 0)
        assert not doc.history.undo_stack
    finally:
        doc.close()
