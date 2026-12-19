# SPDX-License-Identifier: GPL-3.0-or-later
"""Keep host-provided lookups, numeric types and copied lens shapes in frame order."""
import pytest

from core.scene_animation import SceneAnimation, ease
from scripts import formo_workbench as wb


@pytest.fixture
def path():
    doc = wb.Document()
    doc.scene.animation = SceneAnimation(True, .25, .125)
    for i in range(3):
        v = wb.SavedView(str(i), (10*i, i, 0.), i+1., .05*i, .8, 45., True, False,
                         lens={"sensor": [36., 24.], "shift_x": .1*i})
        doc.scene.saved_views.append(v)
        doc.view_ids[v] = str(i)
    try:
        yield doc
    finally:
        doc.close()


def test_driver_looks_up_the_view_after_each_glide(path):
    seen = []

    class Options(dict):
        def __getitem__(self, key):
            if key == "view":
                seen.append(key)
                self["camera"]["target"][0] = len(seen)
            return super().__getitem__(key)

    camera = wb.saved_view_pose(path.scene.saved_views[0])
    rows = path.animation_plan(Options(fps=24, view="1", camera=camera))["frames"]
    assert len(rows) == 7 and seen == ["view"]*8
    assert rows[0]["camera"]["target"] == [2, 0, 0.]
    assert rows[-1]["camera"]["target"] == (10, 1, 0.)
    for i in range(1, 6):
        x = i+1
        assert rows[i]["camera"]["target"][0] == x + (10-x) * ease((i/24)/.25)


def test_omitted_view_is_only_queried_when_its_frame_is_shown(path):
    _, middle, _ = path.scene.saved_views
    del path.view_ids[middle]
    path.scene.animation = SceneAnimation(True, 0., 0.)
    frame, = path.animation_plan(dict(fps=25, loop=True))["frames"]
    assert frame["view"] == "0"
    path.scene.animation = SceneAnimation(True, .25, .125)
    with pytest.raises(KeyError) as error:
        path.animation_plan(dict(fps=24))
    assert error.value.args == (middle,)


def test_wide_targets_use_python_difference_and_retain_lens_identity(path):
    first, second, _ = path.scene.saved_views
    first.target = (1, 0., -0.)
    second.target = (2**53+1, 1, 0.)
    path.scene.animation = SceneAnimation(True, .25, .25)
    rows = path.animation_plan(dict(fps=24))["frames"]
    u = ease(.5)
    assert rows[9]["camera"]["target"][0] == 1 + (second.target[0]-1)*u
    assert rows[12]["camera"]["target"][0] == 2**53+1
    assert type(rows[12]["camera"]["target"][0]) is int
    assert rows[0]["camera"]["sensor"] is rows[9]["camera"]["sensor"]
    assert rows[0]["camera"]["sensor"] is not rows[12]["camera"]["sensor"]
    assert rows[1]["camera"] is not rows[0]["camera"]
