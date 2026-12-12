# SPDX-License-Identifier: GPL-3.0-or-later
"""Save and group-edit preferences use the application's actual history and geometry."""
from urllib.error import HTTPError

import pytest

from core import general_settings
from scripts.formo_workbench import Document
from tests.test_component_edit_hide import _three_chairs
from tests.test_workbench_imports import imported  # noqa: F401


PREFS = "/api/import-preferences?general=1&document=1"


@pytest.mark.parametrize("limit_before", [2, 200])
def test_history_cap_counts_the_whole_component_edit_as_one_step(limit_before):
    doc = Document()
    source, first, sibling, _ = _three_chairs()
    doc.scene.groups = source.groups
    doc.history.set_limit(limit_before)
    for name in ("A", "B"):
        doc.command(dict(op="layer_add", name=name))
    saved = doc.history.state
    doc.command(dict(op="enter_group", id=first.uid))
    for y in range(3):
        doc.command(dict(op="line", start=[10, y, 0], end=[11, y, 0]))
        doc.history.set_limit(2)
    edited = doc.history.state
    doc.command(dict(op="leave_group"))
    assert doc.history.state == edited and len(doc.history.undo_stack) == 2
    assert len(sibling.mesh.edges) == 7
    doc.command(dict(op="undo"))
    assert doc.history.state == saved and len(sibling.mesh.edges) == 4
    doc.command(dict(op="undo"))
    assert doc.scene.layer("B") is None and doc.scene.layer("A") is not None
    doc.command(dict(op="redo"))
    doc.command(dict(op="redo"))
    assert doc.history.state == edited and len(sibling.mesh.edges) == 7


def test_workbench_preferences_share_qt_keys_and_cap_live_history(imported):
    api, route, _, document, settings = imported
    draft = api(PREFS)
    draft["save"].update(auto_recovery=False, recovery_minutes=11, backup_previous=False, undo_steps=2)
    for i in range(4):
        api(route + "/command", {"op": "layer_add", "name": f"Layer {i + 1}"})
    latest = document.history.state
    saved = api(PREFS, draft)
    assert saved == draft
    assert document.history.state == latest and len(document.history.undo_stack) == 2
    for key, expected in {"autosave": "0", "autosave_min": 11, "backup": "0", "undo_steps": 2}.items():
        assert general_settings.value(key, settings=settings()) == expected
    for expected in (True, False):
        state = api(route + "/command", {"op": "undo"})
        assert state["can_undo"] == expected
    assert {item["name"] for item in state["layers"]} == {"Layer 0", "Layer 1", "Layer 2"}
    assert api(route + "/command", {"op": "redo"})["can_undo"]

    invalid = {**draft, "save": {**draft["save"], "recovery_minutes": 0}}
    with pytest.raises(HTTPError, match="400"):
        api(PREFS, invalid)
    assert api(PREFS)["save"] == saved["save"]


def test_group_edit_modes_refresh_color_visibility_and_instances_without_history(imported):
    api, route, _, document, settings = imported
    source, first, similar, unrelated = _three_chairs()
    document.scene.groups = source.groups
    document.scene.version += 1
    begin = api(route + "/command", {"op": "enter_group", "id": first.uid})
    assert begin["edit_path"] == [first.name]
    revision = document.revision
    draft = api(PREFS)

    def outside(mode, fade=75, similar=False):
        draft["group_edit"] = {"mode": mode, "fade_strength": fade, "hide_similar": similar}
        assert api(PREFS, draft) == draft
        snapshot = api(route)
        assert snapshot["history_state"] == begin["history_state"]
        assert document.revision == revision
        return [t for t in snapshot["mesh"]["triangles"] if t.get("outside")], [
            e for e in snapshot["mesh"]["edges"] if e.get("outside")]

    original, edges = outside("normal")
    assert len(original) == 4 and edges
    assert all(edge["outside_fade"] == 0 for edge in edges)
    strong, edges = outside("fade", 100)
    assert {tuple(tri["color"]) for tri in strong} == {(235, 235, 235, 255)}
    assert all(edge["outside_fade"] == 255 for edge in edges)
    assert outside("hide") == ([], [])
    outside_others, _ = outside("normal", similar=True)
    assert len(outside_others) == 2
    assert all(p[0] >= 10 for tri in outside_others for p in tri["points"])
    assert settings().value("display/edit_rest_mode") == "normal"
    assert settings().value("display/hide_similar_components") == "1"
    left = api(route + "/command", {"op": "leave_group"})
    assert any(item["id"] == similar.uid for item in left["objects"])
    assert any(item["id"] == unrelated.uid for item in left["objects"])
