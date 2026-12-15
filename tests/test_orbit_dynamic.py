# SPDX-License-Identifier: GPL-3.0-or-later
"""The timeline belongs to the workbench, custom clocks and dynamic view tables remain live."""
import pytest

from core.scene_animation import SceneAnimation, Pose, between, video_poses
from scripts import formo_workbench as wb


@pytest.fixture
def route():
    doc = wb.Document()
    doc.scene.animation = SceneAnimation(True, .25, .125)
    for i in range(3):
        view = wb.SavedView(str(i), (float(i), 0., 1.), 10., .2*i, .1, 45., True, False)
        doc.scene.saved_views.append(view)
        doc.view_ids[view] = str(i)
    try:
        yield doc
    finally:
        doc.close()


def test_each_frame_uses_the_current_document_id_table(route):
    class Changes(dict):
        def __getitem__(self, key):
            route.view_ids = {v: f"new-{i}" for i, v in enumerate(route.scene.saved_views)}
            return super().__getitem__(key)

    route.view_ids = Changes(route.view_ids)
    frames = route.animation_plan(dict(fps=24))["frames"]
    assert frames[0]["view"] == "0"
    assert frames[1]["view"] == "new-0"
    assert frames[-1]["view"] == "new-2"


def test_public_negative_pause_is_clamped_before_sampling(route):
    route.scene.animation.pause = -.125
    frames = route.animation_plan(dict(fps=24))["frames"]
    assert frames[0]["camera"]["target"] == (0.,0.,1.)
    assert frames[0]["view"] == "0" and frames[-1]["view"] == "2"
    assert len(frames) == 13


def test_live_pose_protocol_not_bypassed_on_an_exact_pose(monkeypatch):
    a, b = Pose((0.,0.,0.), 1., .1, 0.), Pose((1.,1.,1.), 1., .5, 0.)
    calls = []

    def get(p, field):
        if field == "yaw":
            calls.append(p is a)
            return 0. if p is a else 1.
        return object.__getattribute__(p, field)

    monkeypatch.setattr(Pose, "__getattribute__", get)
    out = between(a, b, .5)
    assert calls == [True, True, False]
    assert vars(out)["yaw"] == .5


def test_a_custom_numeric_target_keeps_frame_order(route):
    seen = []
    class Coord(float):
        def __sub__(self, other):
            seen.append(float(self))
            return float(self) - float(other)

    route.scene.saved_views[1].target = (Coord(1.), 0., 1.)
    frames = route.animation_plan(dict(fps=24))["frames"]
    # camera_home admits only built-in int and float coordinates.
    assert len(frames) == 13
    assert {f["view"] for f in frames} == {"0", "2"}
    assert not seen
    # Streaming callers, in contrast, may supply custom pose terms.
    poses = [Pose.of_view(v) for v in route.scene.saved_views]
    stream = list(video_poses(poses, .25, .125, (i/24 for i in range(10))))
    assert seen == [1.]*5
    assert type(stream[9][0].target[0]) is Coord


def test_interpolation_observes_mutated_pose_attributes_in_a_batch(route, monkeypatch):
    original = Pose.__getattribute__

    def get(p, attr):
        if attr == "yaw":
            return original(p, attr)*2.
        return original(p, attr)

    monkeypatch.setattr(Pose, "__getattribute__", get)
    poses = [Pose.of_view(v) for v in route.scene.saved_views]
    ref = list(video_poses(poses, .25, .125, [6/24]))[0][0]
    rows = route.animation_plan(dict(fps=24))["frames"]
    assert rows[6]["camera"]["yaw"] == vars(ref)["yaw"]
    from core.scene_animation import ease
    assert rows[6]["camera"]["yaw"] == .4 * ease(.5)
