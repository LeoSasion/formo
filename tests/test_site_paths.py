# SPDX-License-Identifier: GPL-3.0-or-later
"""Survey commands use the same positions and validation as the coordinate tool."""
import math

import pytest

from georef.datum import SceneDatum
from scripts import workbench_site as site
from scripts.formo_workbench import Document


def local(*values):
    return {"mode": "local", "values": list(values)}


@pytest.mark.parametrize("ref", [(31.2304, 121.4737), (-33.14, 150.88), (0., 0.)])
def test_survey_submit_uses_the_same_projection_without_per_point_datum(ref, monkeypatch):
    doc = Document()
    try:
        scene = doc.scene
        datum = scene.georef = SceneDatum(*ref, alt=23.4, north=71.)
        specs = [
            local(-0., 12., 5.),
            {"mode": "wgs84", "values": list(ref), "altitude": 10},
            {"mode": "utm", "zone": datum.zone, "northern": datum.northern,
             "values": [datum._east0 + 1, datum._north0 + 2]},
            {"mode": "utm", "zone": datum.zone + 1, "northern": datum.northern,
             "values": [datum._east0 + 1, datum._north0 + 2], "altitude": 20.},
        ]
        expected = [site.convert(scene, row)["local"] for row in specs]
        monkeypatch.setattr(site, "_reference", lambda *a: pytest.fail("computed unused preview metadata"))
        doc.command({"op": "site_path", "points": specs, "closed": True})
        path, = scene.geo_paths
        assert [p.toTuple() for p in path.points] == expected
        assert math.copysign(1., path.points[0].x()) < 0
        doc.command({"op": "undo"})
        assert not scene.geo_paths
        doc.command({"op": "redo"})
        assert scene.geo_paths == [path]
        doc.command({"op": "site_point", "position": specs[1]})
        assert scene.geo_points[0].position.toTuple() == expected[1]
    finally:
        doc.close()


@pytest.mark.parametrize("tail, message", [
    (local(0, None, 1), "Y must be"),
    (local(0, 0, 1), "Set a project location"),
    ({"mode": "wgs84", "values": [0, 181]}, "Longitude must be"),
    ({"mode": "utm", "values": [1, 0], "zone": True, "northern": False}, "Choose a UTM zone"),
])
def test_a_missing_datum_does_not_mask_invalid_later_rows(tail, message):
    doc = Document()
    try:
        first = {"mode": "wgs84", "values": [31., 121.]}
        with pytest.raises(ValueError, match=message):
            doc.command({"op": "site_path", "points": [first, local(1, 1, 1), tail]})
        assert not doc.scene.geo_paths and not doc.history.undo_stack
    finally:
        doc.close()


def test_path_checks_rounded_three_dimensional_points_before_commit_and_drag():
    doc = Document()
    try:
        pts = [local(0., 1., 2.), local(0., 1., 3.), local(-0., 1. + 2.**-30, 2.)]
        with pytest.raises(ValueError, match="distinct"):
            doc.command({"op": "site_path", "points": pts, "closed": True})
        assert not doc.scene.geo_paths
        pts = pts * 333 + [local(1., 2., 2.)]
        doc.command({"op": "site_path", "points": pts, "closed": True})
        with pytest.raises(ValueError, match="distinct"):
            doc.command({"op": "site_path_move", "path": 0, "node": 999, "xy": [0., 1.]})
        assert doc.scene.geo_paths[0].points[-1].toTuple() == (1., 2., 2.)
        assert len(doc.history.undo_stack) == 1
    finally:
        doc.close()
