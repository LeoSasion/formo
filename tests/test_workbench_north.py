"""North uses the same scene value and undo command as Qt in both clients."""
import pytest
from PySide6.QtGui import QVector3D

from core.history import SetNorthCommand
from core.sun import scene_north_deg
from georef.datum import SceneDatum
from scripts.formo_workbench import Document


@pytest.mark.parametrize("located", [False, True])
def test_workbench_north_metadata_and_history(located):
    doc = Document()
    try:
        scene = doc.scene
        scene.add_edge(QVector3D(0, 0, 0), QVector3D(3, 0, 0))
        if located:
            scene.georef = SceneDatum(-15.46, -72.95, alt=12, north=30)
        old = scene_north_deg(scene)
        saved = doc.snapshot("test")
        assert saved["north_deg"] == old
        doc.command({"op": "set_north", "degrees": 350})
        assert isinstance(doc.history.undo_stack[-1], SetNorthCommand)
        assert doc.snapshot("test", metadata_only=True)["north_deg"] == -10
        assert doc.snapshot("test")["mesh"]["edges"] == saved["mesh"]["edges"]
        doc.command({"op": "set_north", "degrees": -10})
        assert len(doc.history.undo_stack) == 1
        doc.command({"op": "undo"})
        assert doc.snapshot("test")["north_deg"] == old
        doc.command({"op": "redo"})
        assert doc.snapshot("test")["north_deg"] == -10
        if located:
            assert scene.georef.alt == 12
            assert scene.georef.north == -10
    finally:
        doc.close()


@pytest.mark.parametrize("degrees", [None, True, "12", [90, 45], float("inf"), float("nan")])
def test_workbench_rejects_invalid_north_without_changing_history(degrees):
    doc = Document()
    try:
        with pytest.raises(ValueError):
            doc.command({"op": "set_north", "degrees": degrees})
        assert not doc.history.undo_stack
    finally:
        doc.close()
