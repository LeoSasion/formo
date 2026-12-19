# SPDX-License-Identifier: GPL-3.0-or-later
"""Headless plans keep their frame ordering, lens data and target types."""
from dataclasses import asdict
import math

import pytest

from core.scene_animation import Pose, SceneAnimation, video_at
from scripts import formo_workbench as wb


@pytest.fixture
def tour():
    doc = wb.Document()
    for i in range(4):
        view = wb.SavedView(str(i), (i, 2., 3.), 7.**i, math.pi * (1 + i),
                            -.1 * i, 45 + i, i % 2 == 0, i != 1,
                            lens={"sensor": [36., 24.], "roll_deg": i + 1})
        doc.scene.saved_views.append(view)
        doc.view_ids[view] = f"view-{i}"
    try:
        yield doc
    finally:
        doc.close()


@pytest.mark.parametrize("fps", [24, 25, 30, 60])
@pytest.mark.parametrize("enabled,transition,pause", [
    (True, .1, .1), (True, .123, 0.), (False, .5, .11), (True, 0., 0.),
])
def test_frames_on_both_sides_of_a_transition(tour, fps, enabled, transition, pause):
    animation = tour.scene.animation = SceneAnimation(enabled, transition, pause)
    step = animation.glide_seconds()
    views = tour.scene.saved_views
    plan = tour.animation_plan(dict(fps=fps, start_view="view-2", loop=True))
    samples = views[2:] + views[:2] + [views[2]]
    poses = [Pose.of_view(v) for v in samples]
    frames = plan["frames"]
    assert len(frames) == round(4 * (step + pause) * fps) + 1
    for i, row in enumerate(frames):
        if i < len(frames) - 1:
            pose, k = video_at(poses, step, pause, i / fps)
        else:
            k = len(poses) - 1 if i else 0
            pose = poses[k]
        assert row["view"] == tour.view_ids[samples[k]]
        assert row["camera"] == {**wb.saved_view_pose(samples[k]), **asdict(pose)}
        assert type(row["camera"]["target"]) is tuple
    if len(frames) > 1:
        frames[0]["camera"]["sensor"][0] = 9
        assert frames[-1]["camera"]["sensor"][0] == 36.


def test_camera_from_the_client_is_a_list_and_is_copied(tour):
    camera = wb.saved_view_pose(tour.scene.saved_views[0])
    plan = tour.animation_plan(dict(view="view-1", camera=camera))
    frames = plan["frames"]
    first = frames[0]["camera"]
    assert first["roll_deg"] == 1 and first["two_point"] is True
    assert type(first["target"]) is list
    first["target"][0] = 1234
    assert camera["target"][0] == 0
    assert frames[-1]["camera"]["target"] == (1, 2., 3.)
    assert frames[-1]["camera"]["roll_deg"] == 2


def test_loop_filters_missing_cameras_and_preserves_limit(tour):
    tour.scene.saved_views[1].distance = -1.
    with pytest.raises(ValueError, match="usable camera"):
        tour.animation_plan({"start_view": "view-1"})
    result = tour.animation_plan({"loop": True})
    assert {f["view"] for f in result["frames"]} == {"view-0", "view-2", "view-3"}
    tour.scene.saved_views *= 5
    tour.scene.animation = SceneAnimation(True, 60., 60.)
    with pytest.raises(ValueError, match="shorter animation"):
        tour.animation_plan({"fps": 60})


def test_a_jump_uses_the_original_lens_and_destination_pose(tour):
    tour.scene.animation.enabled = False
    camera = wb.saved_view_pose(tour.scene.saved_views[0])
    frame, = tour.animation_plan(dict(view="view-2", camera=camera))["frames"]
    assert frame["view"] == "view-2"
    assert frame["camera"]["target"] == (2, 2., 3.)
    assert frame["camera"]["roll_deg"] == 1
