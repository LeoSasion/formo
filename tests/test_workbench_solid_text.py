from base64 import b64decode

import pytest
from PySide6.QtGui import QVector3D

from core.scene import Scene
from formats import igz
from scripts import workbench_solid_text
from scripts.formo_workbench import DEMO, Document
from tools.place_group import PlaceGroupTool


def test_workbench_solid_text_places_on_face_and_keeps_editable_igz(tmp_path):
    source = tmp_path / "Courtyard Pavilion copy.igz"
    source.write_bytes(DEMO.read_bytes())
    doc = Document(source)
    fonts = workbench_solid_text.options(doc, None, desktop=False)["fonts"]
    font = next(family for family in fonts if family.startswith("Source Han Sans"))
    args = {"text": "庭院", "font": font, "bold": True, "italic": False,
            "height": "250 mm", "depth": "30 mm"}
    history = doc.history.state
    with pytest.raises(ValueError, match="height"):
        workbench_solid_text.preview(doc, {**args, "height": "invalid"}, desktop=False)
    with pytest.raises(ValueError, match="available font"):
        workbench_solid_text.preview(doc, {**args, "font": "Unavailable Test Font"}, desktop=False)
    draft = workbench_solid_text.preview(doc, args, desktop=False)
    assert len(draft["edges"]) > 50 and b64decode(draft["png"]).startswith(b"\x89PNG\r\n\x1a\n")
    assert doc.history.state == history and len(doc.scene.groups) == 4

    anchor = PlaceGroupTool._back_center(doc.pending_text[3]._group)
    position = [1.0, 2.0, 3.0]
    doc.command({"op": "solid_text_place", "token": draft["token"], "point": position, "normal": [1, 0, 0]})
    group = doc.scene.groups[-1]
    assert group.xform.map(anchor).toTuple() == pytest.approx(position)
    assert group.xform.mapVector(QVector3D(0, -1, 0)).toTuple() == pytest.approx([1, 0, 0])
    assert [letter.name for letter in group.children] == ["庭", "院"]
    assert doc.scene.selection == {group} and workbench_solid_text.can_edit(group)
    with pytest.raises(ValueError, match="preview again"):
        doc.command({"op": "solid_text_place", "token": draft["token"], "point": position})
    doc.command({"op": "undo"})
    assert doc.history.state == history and len(doc.scene.groups) == 4
    doc.command({"op": "redo"})
    assert doc.scene.groups[-1] is group

    doc.command({"op": "outliner_pick_group", "id": group.children[0].uid})
    assert doc.scene.edit_group is group
    edit = workbench_solid_text.preview(doc, {
        **args, "id": group.uid, "text": "庭院入口", "italic": True, "depth": "0",
    }, desktop=False)
    doc.command({"op": "solid_text_edit", "token": edit["token"]})
    assert doc.scene.edit_group is None and doc.scene.selection == {group}
    assert group.text3d["thickness"] == 0 and group.text3d["italic"]
    assert [letter.name for letter in group.children] == ["庭", "院", "入", "口"]
    doc.command({"op": "undo"})
    assert [letter.name for letter in group.children] == ["庭", "院"]
    doc.command({"op": "redo"})
    saved = tmp_path / "Pavilion with 3D text.igz"
    saved.write_bytes(doc.recovery_download())
    qt_scene = Scene()
    igz.load_into(qt_scene, saved)
    reopened = qt_scene.groups_by_uid()[group.uid]
    assert reopened.text3d["text"] == "庭院入口" and workbench_solid_text.can_edit(reopened)
    assert len(qt_scene.groups) == 5

    group.children[0].mesh.faces[0].attrs["mat"] = "Hand-painted letter"
    assert not workbench_solid_text.can_edit(group)
    with pytest.raises(ValueError, match="edited by hand"):
        workbench_solid_text.options(doc, group.uid, desktop=False)
