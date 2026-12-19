# SPDX-License-Identifier: GPL-3.0-or-later
"""A profile and its CSV can share sampling, but never mutable replies."""
import math

from PySide6.QtGui import QMatrix4x4, QVector3D

from core.terrain_mesh import terrain_group
from georef.geopath import GeoPath
from scripts import workbench_terrain as terrain
from scripts.formo_workbench import Document


def setup():
    doc = Document()
    group = terrain_group([QVector3D(0., 0., 0.), QVector3D(50., 0., 10.), QVector3D(0., 50., 20.)],
                          [(0, 1, 2)])
    group.ext = {terrain.KEY: {"coordinates": "utm", "datum_alt": 125.}}
    doc.scene.groups.append(group)
    path = GeoPath([QVector3D(-0., .5, 0.), QVector3D(20., 0., 0.)],
                   uid="path", name="Long", terrain_uid=group.uid)
    doc.scene.geo_paths.append(path)
    return doc, group, path


def test_repeated_queries_and_csv_are_fresh_replies(monkeypatch):
    doc, group, path = setup()
    try:
        readings = []
        original = terrain.sample_survey_profile

        def read(pts, sampler):
            readings.append((len(pts), sampler.datum.alt))
            return original(pts, sampler)

        monkeypatch.setattr(terrain, "sample_survey_profile", read)
        first = terrain.profile(doc, path.uid)
        assert first["complete"]
        assert math.copysign(1., first["samples"][0]["point"][0]) < 0.
        first["samples"][0]["point"][2] = 1.e6
        first["samples"][1].clear()
        first["samples"].clear()
        path.name = "Other"
        second = terrain.profile(doc, path.uid)
        filename, csv = terrain.csv(doc, path.uid)
        assert len(second["samples"]) > 1
        assert second["samples"][0]["point"][2] < 1.
        assert filename == "Other.csv" and b"-0.000" in csv
        assert readings == [(2, 125.)]
        path.points[0].setX(0.)
        third = terrain.profile(doc, path.uid)
        assert math.copysign(1., third["samples"][0]["point"][0]) > 0.
        assert readings == [(2, 125.)] * 2
        path.points[-1].setX(30.)
        assert terrain.profile(doc, path.uid)["length"] > second["length"]
        group.ext[terrain.KEY]["datum_alt"] = 99.
        doc.scene.version += 1
        assert terrain.profile(doc, path.uid)["samples"][0]["elevation"] < 100.
        assert readings[-1] == (2, 99.)
    finally:
        doc.close()


def test_terrain_moves_and_hidden_faces_invalidate_cached_profile():
    doc, group, path = setup()
    try:
        first = terrain.profile(doc, path.uid)
        group.xform = QMatrix4x4()
        group.xform.translate(0., 0., 32.)
        doc.scene.version += 1
        moved = terrain.profile(doc, path.uid)
        assert moved["samples"][0]["elevation"] == first["samples"][0]["elevation"] + 32.
        group.hidden = True
        doc.scene.version += 1
        hidden = terrain.profile(doc, path.uid)
        assert not hidden["complete"] and all(s["point"] is None for s in hidden["samples"])
    finally:
        doc.close()


def test_validating_a_profile_reading_it_and_exporting_csv_only_sample_once(monkeypatch):
    doc, group, path = setup()
    try:
        doc.scene.geo_paths.clear()
        calls = []
        original = terrain.sample_survey_profile

        def measured(pts, sampler):
            calls.append(len(pts))
            return original(pts, sampler)

        monkeypatch.setattr(terrain, "sample_survey_profile", measured)
        doc.command({"op": "terrain_profile_add", "terrain_id": group.uid,
                     "points": [list(p.toTuple()) for p in path.points]})
        new, = doc.scene.geo_paths
        first = terrain.profile(doc, new.uid)
        report = terrain.csv(doc, new.uid)
        assert calls == [2]
        doc.command({"op": "undo"})
        assert not doc.scene.geo_paths
        doc.command({"op": "redo"})
        assert terrain.profile(doc, new.uid) == first
        assert terrain.csv(doc, new.uid) == report
        assert calls == [2, 2]
        doc.command({"op": "terrain_settings", "terrain_id": group.uid, "spacing": 2.})
        assert terrain.profile(doc, new.uid) == first
        assert calls == [2, 2, 2]
    finally:
        doc.close()
