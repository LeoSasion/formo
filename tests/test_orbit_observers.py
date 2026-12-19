# SPDX-License-Identifier: GPL-3.0-or-later
"""Observable Pose construction, endpoint dictionaries, and frame lookup order."""
import pytest

from core.scene_animation import Pose, SceneAnimation
from scripts import formo_workbench as wb


@pytest.fixture
def doc():
    d = wb.Document()
    d.scene.animation = SceneAnimation(True, .25, .125)
    for i in range(3):
        v = wb.SavedView(str(i), (float(i), 0., 1.), 10., .2*i, .1, 45., True, False)
        d.scene.saved_views.append(v)
        d.view_ids[v] = str(i)
    try:
        yield d
    finally:
        d.close()


def test_frame_views_are_looked_up_before_reading_each_pose_state(doc, monkeypatch):
    events = []
    get = Pose.__getattribute__

    class Table(dict):
        def __getitem__(self, key):
            events.append("view")
            return super().__getitem__(key)

    def read(p, key):
        if key == "__dict__":
            events.append("pose")
        return get(p, key)

    doc.view_ids = Table(doc.view_ids)
    monkeypatch.setattr(Pose, "__getattribute__", read)
    frames = doc.animation_plan({"fps": 24})["frames"]
    assert events == ["view", "pose"]*len(frames)


def test_suppressed_view_never_reads_its_pose_dict(doc, monkeypatch):
    doc.scene.animation = SceneAnimation(True, 0., 0.)
    get = Pose.__getattribute__

    def read(p, key):
        if key == "__dict__" and get(p, "yaw") != 0.:
            raise AssertionError("skipped camera was read")
        return get(p, key)

    monkeypatch.setattr(Pose, "__getattribute__", read)
    frame, = doc.animation_plan({"fps": 24})["frames"]
    assert frame["view"] == "0"


def test_a_target_descriptor_is_consulted_for_endpoint_copy(doc, monkeypatch):
    get = Pose.__getattribute__
    target = [8., 9., 10.]

    def read(p, key):
        if key == "target":
            return target
        return get(p, key)

    monkeypatch.setattr(Pose, "__getattribute__", read)
    frames = doc.animation_plan({"fps": 24})["frames"]
    first = frames[0]["camera"]["target"]
    assert first == target and first is not target
    first[0] = 42.
    assert frames[-1]["camera"]["target"] == target


def test_custom_pose_initialization_is_visible_on_transitions(doc, monkeypatch):
    seen = []
    original = Pose.__init__

    def init(p, *args, **kwargs):
        original(p, *args, **kwargs)
        seen.append(p)
        object.__setattr__(p, "number", len(seen))

    monkeypatch.setattr(Pose, "__init__", init)
    frames = doc.animation_plan({"fps": 24})["frames"]
    assert frames[0]["camera"]["number"] == 1
    assert frames[6]["camera"]["number"] > 3
    assert frames[-1]["camera"]["number"] == 3
    assert len(seen) == 13


def test_an_invalid_identifier_precedes_a_failing_pose_read(doc, monkeypatch):
    doc.view_ids.clear()
    get = Pose.__getattribute__

    def read(p, key):
        if key == "__dict__":
            raise RuntimeError("later")
        return get(p, key)

    monkeypatch.setattr(Pose, "__getattribute__", read)
    with pytest.raises(KeyError):
        doc.animation_plan({"fps": 30})
