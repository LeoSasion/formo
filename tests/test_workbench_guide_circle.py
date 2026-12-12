"""Model commands used by the Web and desktop circle tool in guide mode."""

import pytest

from scripts.formo_workbench import DEMO, Document


def test_guide_circle_uses_the_work_plane_and_round_trips(tmp_path):
    doc = Document(DEMO)
    before = doc.snapshot("test")["mesh"]
    # A snap off the drawing plane must not increase the radius.
    doc.command(dict(op="guide_circle", center=[5, 1, 1], rim=[8, 8, 5],
                     normal=[0, -1, 0], sides=5))
    after = doc.snapshot("test")["mesh"]
    guide, = after["guides"]
    assert guide["kind"] == "circle"
    assert guide["position"] == (5, 1, 1)
    assert guide["direction"] == (0, -1, 0)
    assert guide["radius"] == pytest.approx(5)
    assert after["triangles"] == before["triangles"]
    assert after["edges"] == before["edges"]
    doc.command({"op": "undo"})
    assert doc.snapshot("test")["mesh"]["guides"] == []
    doc.command({"op": "redo"})
    redone, = doc.snapshot("test")["mesh"]["guides"]

    path = tmp_path / "guide-circle.igz"
    path.write_bytes(doc.recovery_download())
    restored = Document(path, embedded_only=True)
    saved, = restored.snapshot("test")["mesh"]["guides"]
    for key in ("kind", "position", "direction", "radius"):
        assert saved[key] == redone[key] == guide[key]
    restored.command({"op": "erase", "ids": [saved["id"]]})
    assert restored.snapshot("test")["mesh"]["guides"] == []


def test_zero_projected_radius_does_not_add_a_guide_or_history():
    doc = Document()
    with pytest.raises(ValueError, match="radius"):
        doc.command(dict(op="guide_circle", center=[0, 0, 0], rim=[0, 0, 1]))
    assert not doc.history.undo_stack
    assert doc.snapshot("test")["mesh"]["guides"] == []
