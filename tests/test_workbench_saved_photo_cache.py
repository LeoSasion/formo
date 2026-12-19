# SPDX-License-Identifier: GPL-3.0-or-later
"""Workbench photo poses must reflect the live controls even without a document edit."""
from copy import deepcopy

import pytest

from core.photo_match import PhotoMatch
from scripts import formo_workbench as wb
from scripts import workbench_photo


@pytest.fixture
def album():
    d = wb.Document()
    try:
        for i in range(2):
            pm = PhotoMatch(str(i) + ".png", 1920, 1080)
            view = wb.SavedView(str(i), (0., 0., 0.), 12., 1., .2, 46., True, photo=pm)
            d.scene.saved_views.append(view)
        yield d
    finally:
        d.close()


def views(album):
    return album.snapshot("s", metadata_only=True)["views"]


def test_equal_calibrations_share_only_the_fit(album, monkeypatch):
    calls = []
    fit = workbench_photo.camera_state

    def count(pm):
        calls.append(pm)
        return fit(pm)

    monkeypatch.setattr(workbench_photo, "camera_state", count)
    first = views(album)
    assert len(calls) == 1
    a, b = first
    assert a["photo"]["name"] != b["photo"]["name"]
    assert a["camera"] == b["camera"]
    target = b["camera"]["target"][:]
    a["camera"]["target"][1] += 10.
    a["camera"]["yaw"] += 7.
    assert b["camera"]["target"] == target
    assert views(album)[0]["camera"] == b["camera"]
    assert len(calls) == 1
    pm = album.scene.saved_views[0].photo
    pm.photo_opacity = .31
    pm.photo_front = False
    assert views(album)[0]["photo"]["opacity"] == .31
    assert len(calls) == 1
    pm.scale_length *= 2.
    assert views(album)[0]["camera"] != b["camera"]
    assert len(calls) == 2
    album.scene.saved_views.clear()
    assert views(album) == []
    assert not album._photo_states


def test_mutation_under_same_identity_matches_an_uncached_fit(album):
    view = album.scene.saved_views[0]
    pm = view.photo
    old = views(album)[0]["camera"]
    pm.origin[0] += .12
    moved = views(album)[0]["camera"]
    assert moved != old and moved == wb.saved_view_pose(view)
    pm.use_exif_focal = True
    pm.exif_focal_35 = 53.
    assert views(album)[0]["camera"] == wb.saved_view_pose(view)
    pm.width_px += 144
    assert views(album)[0]["camera"] == wb.saved_view_pose(view)
    pm.x_lines[0][0][:] = pm.x_lines[0][1]
    assert views(album)[0]["camera"] == wb.saved_view_pose(view)
    view.distance += 3.
    assert views(album)[0]["camera"] == wb.saved_view_pose(view)


def test_no_aliasing_at_binary64_or_special_number_boundaries(album):
    pm = album.scene.saved_views[0].photo
    pm.origin[0] = -0.
    other = deepcopy(pm)
    other.origin[0] = 0.
    assert workbench_photo.calibration_key(pm) != workbench_photo.calibration_key(other)

    class Coordinate(float):
        pass

    pm.origin[0] = Coordinate(0.)
    assert workbench_photo.calibration_key(pm) is None
    assert views(album)[0]["camera"] == wb.saved_view_pose(album.scene.saved_views[0])
