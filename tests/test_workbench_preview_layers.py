# SPDX-License-Identifier: GPL-3.0-or-later
"""The paper preview belongs to a single response, including for imported patterns."""
from core import hatches, layers
from core.scene import Scene
from scripts import workbench_drafting as drafting


def build(*patterns):
    scene = Scene()
    for i, pattern in enumerate(patterns):
        ly = layers.Layer(str(i))
        ly.hatch = pattern
        scene.layers.append(ly)
    return scene


def previews(scene):
    return [row["drafting"]["hatch_preview"] for row in drafting.layer_snapshots(scene)][1:]


def test_repeated_layers_share_clipping_but_own_their_preview_lists(monkeypatch):
    scene = build("diagonal", "grid", "diagonal", "grid", "grid")
    count = []
    clip = hatches.hatch_lines

    def spy(key, rings, form):
        count.append(key)
        return clip(key, rings, form)

    monkeypatch.setattr(hatches, "hatch_lines", spy)
    a, b, c, d, e = previews(scene)
    assert count == ["diagonal", "grid"]
    assert a == c and b == d == e and a != b
    b.clear()
    assert d and e and len(previews(scene)[1]) == len(d)
    scene.layers[3].hatch_angle = 47.
    scene.layers[4].hatch_scale = 1.5
    a, b, c, d, e = previews(scene)
    assert a != c and b != d and b == e


def test_library_and_piece_placement_changes_immediately_reach_the_preview():
    key = hatches.IMPORTED + "EXAMPLE"
    scene = build(key, key, "grid", "grid")
    scene.hatch_patterns.update(hatches.parse_pat("*EXAMPLE,test\n0,0,0,0,1.5\n"))
    a, b, c, d = previews(scene)
    assert a == b and a and c == d and c
    scene.hatch_patterns["EXAMPLE"]["families"][0][4] = 2.25
    scene.layers[4].hatch_offset = (35., 70.)
    aa, bb, cc, dd = previews(scene)
    assert aa == bb and aa != a and c == cc and d != dd
    aa.clear()
    assert bb


def test_distinct_bricks_equal_the_individual_layer_results():
    scene = build("brick", "brick", "brick", "solid", None)
    scene.layers[1].brick = (210., 105., 55., 12.)
    scene.layers[2].brick = (240., 115., 75., 10.)
    forms = layers.cut_hatch_forms(scene)
    expected = [drafting.layer_snapshot(ly, forms) for ly in scene.layers]
    assert drafting.layer_snapshots(scene) == expected
    assert previews(scene)[0] != previews(scene)[1]
    assert previews(scene)[-2:] == [[], []]
