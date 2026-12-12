# SPDX-License-Identifier: GPL-3.0-or-later
"""The shared drafting controls feed the document, renderers and edit history."""
import re
from urllib.error import HTTPError

import pytest

from core.layers import line_styles
from core.scene import Scene
from formats import igz
from scripts.formo_workbench import DEMO
from tests.test_formo_workbench import request_workbench  # noqa: F401


LIN = b"*COURTYARD,Long dash and dot\nA,12,-1.5,0,-1.5\n*COMPLEX,Not supported\nA,.5,-.2,[GAS,STANDARD],-.2\n"
PAT = b"*PAVING,Custom paving\n0,0,0,0,2\n90,0,0,0,3\n"


def test_layer_patterns_render_and_survive_history_and_reopen(request_workbench, tmp_path):
    request = request_workbench
    opened = request("/api/session/open?name=Drafting%20copy.igz", DEMO.read_bytes(),
                     "application/octet-stream")
    route = f"/api/session/{opened['session']}"

    def command(op, **values):
        return request(route + "/command", {"op": op, **values})

    def layer(snapshot):
        return snapshot["layers"][0]["drafting"]

    lin = request(route + "/layer-pattern-import?kind=lin", LIN, "application/octet-stream")
    assert lin["drafting_import"] == {"kind": "lin", "count": 1, "skipped": ["COMPLEX"]}
    lin_style = next(item for item in lin["drafting"]["lines"] if item["key"] == "lin:COURTYARD")
    assert lin_style["pattern"] == [12, 1.5, 0, 1.5]
    assert command("undo")["drafting"] == opened["drafting"]
    assert command("redo")["drafting"] == lin["drafting"]
    pat = request(route + "/layer-pattern-import?kind=pat", PAT, "application/octet-stream")
    assert pat["drafting_import"]["count"] == 1
    assert any(item["key"] == "pat:PAVING" for item in pat["drafting"]["hatches"])

    section = command("section_place", point=[5, 0.6, 1.8], normal=[0, -1, 0])["annotations"]["sections"][0]
    unstyled = command("section_fill", id=section["uid"], pattern="layers")
    assert not any(edge.get("decorative") for edge in unstyled["mesh"]["edges"])
    styled = command("layer_drafting", layer="Layer 0", linetype="lin:COURTYARD",
                     lineweight=0.35, hatch="pat:PAVING", hatch_angle=45, hatch_scale=1.5)
    assert layer(styled)["hatch_preview"]
    assert any(edge.get("decorative") for edge in styled["mesh"]["edges"])
    assert layer(command("undo")) == layer(unstyled)
    assert layer(command("redo")) == layer(styled)

    edited = command("layer_drafting", layer="Layer 0",
                     line_definition={"name": "COURTYARD", "pieces": [3, -1, 0, -1]})
    assert next(item for item in edited["drafting"]["lines"]
                if item["key"] == "lin:COURTYARD")["pattern"] == [3, 1, 0, 1]
    with pytest.raises(HTTPError, match="400"):
        request(route + "/layer-pattern-import?kind=pat", b"invalid", "application/octet-stream")
    assert request(route) == edited
    saved = tmp_path / "Drafting.igz"
    saved.write_bytes(request(route + "/download"))
    reopened = Scene()
    igz.load_into(reopened, saved)
    drawing = reopened.layer("Layer 0")
    assert (drawing.linetype, drawing.lineweight, drawing.hatch, drawing.hatch_angle,
            drawing.hatch_scale) == ("lin:COURTYARD", 0.35, "pat:PAVING", 45, 1.5)
    assert line_styles(reopened, False)["Layer 0"][4] == (3, 1, 0, 1)
    assert "PAVING" in reopened.hatch_patterns

    command("section_enable", id=section["uid"], enabled=False)
    sheet = command("sheet_add")["sheets"][0]["id"]
    view = next(view["id"] for view in opened["views"] if view["name"] == "Elevation")
    command("sheet_place", sheet=sheet, view=view, point=[140, 100], scale=50)
    svg = request(route + f"/sheet-export?sheet={sheet}&format=svg")
    patterns = set(re.findall(rb'stroke-dasharray="([^"]+)"', svg))
    assert patterns, set(re.findall(rb'stroke-width="([^"]+)"', svg))
    assert b'stroke-width="0.35"' in svg


def test_annotation_typography_updates_render_and_round_trips(request_workbench, tmp_path):
    request = request_workbench
    opened = request("/api/session", {})
    route = f"/api/session/{opened['session']}"

    def command(op, **values):
        return request(route + "/command", {"op": op, **values})

    initial = command("dimension_add", a=[1.68, -1.6, 3.22], b=[8.08, -1.6, 3.22], at=[5, -1.6, 4])
    after = command("annotation_style", font_size=18, color=[34, 56, 78], base_step_mm=12.5)
    assert after["annotations"]["style"]["base_step_mm"] == 12.5
    assert after["mesh"]["dimension_ink"] == {"font_size": 18, "color": [34, 56, 78]}
    assert after["mesh"]["dimensions"] == initial["mesh"]["dimensions"]
    assert command("undo")["mesh"]["dimension_ink"] == initial["mesh"]["dimension_ink"]
    assert command("redo")["annotations"]["style"] == after["annotations"]["style"]
    with pytest.raises(HTTPError, match="400"):
        command("annotation_style", font_size=18, color=[-1, 56, 78])
    reopened = request(route + "/open?name=Dimension%20draft.igz", request(route + "/download"),
                       "application/octet-stream")
    assert reopened["annotations"]["style"] == after["annotations"]["style"]

    sheet = command("sheet_add")["sheets"][0]["id"]
    view = next(view["id"] for view in reopened["views"] if view["name"] == "Elevation")
    frame = command("sheet_place", sheet=sheet, view=view, point=[145, 80], scale=50)["sheets"][0]["items"][-1]["id"]
    base = command("sheet_add_dimension", sheet=sheet, item=frame,
                   points=[[40, 95], [80, 95]])["sheets"][0]["items"][-1]
    continuation = command("sheet_add_baseline", sheet=sheet, item=base["id"],
                           point=[100, 95])["sheets"][0]["items"][-1]
    assert continuation["origin"] == base["origin"]
    assert continuation["bounds"][-1] - base["bounds"][-1] == pytest.approx(12.5)
    assert command("undo")["sheets"][0]["items"][-1] == base
    assert command("redo")["sheets"][0]["items"][-1] == continuation
    saved = tmp_path / "Baseline.igz"
    saved.write_bytes(request(route + "/download"))
    target = Scene()
    igz.load_into(target, saved)
    root, carry = target.compositions[0].cotas
    assert carry.sep_mm - root.sep_mm == pytest.approx(12.5)
