# SPDX-License-Identifier: GPL-3.0-or-later
"""A shared top edge stays on its original vertices through either departure."""
import pytest

from tests.test_formo_model_api import binaries, execute_cli, recipe
from tests.test_formo_model_attribute_plugin import ATTRS
from tests.test_formo_model_edit_topology import matches, resolve
from tests.test_formo_model_files import native_query
from tests.test_formo_model_local_pull import pulling, ray
from tests.test_formo_model_panel_pull import CENTER, LIFT, PAINT
from tests.test_formo_model_terrace import (
    RIGHT, INK, common_walls, compare_routes, height, seeded,
)


def run_stroke(cli, path, t, view, index, delta, bad):
    start = native_query(cli, path, view)
    handle, = start[3]["targets"]
    picked = start[3]["items"][index]
    step = pulling(t, handle, picked["face"], delta)
    args = dict(handle=handle, ray_mm=ray((CENTER, RIGHT)[index]), distance_mm=delta)
    direct, saved = [path.with_name(f"{tag}-{index}-{delta}.fm") for tag in ("cli", "guest")]
    out = execute_cli([cli, "run", "--open", path, "--output", direct], recipe("apply", [step]))
    after = native_query(cli, direct, view)
    compare_routes(path, direct, saved, view, start, after, step, args, out, bad, permissions=True)
    return saved, after


def level_seam(rows):
    mesh, = rows[0]["definitions"]
    assert [len(mesh[k]) for k in ("points", "edges", "faces")] == [22, 37, 17]
    (wall, ring), = common_walls(mesh)
    tips = [v for v in ring if height(mesh["points"][v]) > 10]
    assert len(tips) == 2
    edge, = [i for i, e in enumerate(mesh["edges"]) if set(e) == set(tips)]
    both = [i for i, (face,) in enumerate(mesh["faces"]) if set(tips) <= set(face)]
    assert sorted(both) == sorted([wall, *(item["face"] for item in rows[3]["items"])])
    assert [height(item["point"]) for item in rows[3]["items"]] == pytest.approx([LIFT]*2, abs=.001)
    return edge, tips


@pytest.mark.parametrize("index", [0, 1])
@pytest.mark.parametrize("delta", [-65, 85])
def test_keep_the_joint_and_authored_finishes_on_stationary_corners(tmp_path, index, delta):
    cli, _ = binaries()
    t, view, seed = seeded(cli, tmp_path, LIFT, paint_ledge=True)
    original = native_query(cli, seed, view)
    label, = original[2]["items"]
    level, equal = run_stroke(cli, seed, t, view, 1, LIFT, LIFT+.08)
    edge, tips = level_seam(equal)
    assert dict(ATTRS["edges"][0], edge=edge) in equal[0]["attributes"][0]["edges"]
    before = equal[0]["definitions"][0]["points"]
    assert matches(equal[1])[2:] == matches(original[1])[2:]
    handle, = equal[3]["targets"]
    view.append(resolve(t, handle, ("edge", edge), *(("vertex", v) for v in tips)))
    _, updated = run_stroke(cli, level, t, view, index, delta, -2*LIFT)
    table, refs, dims, picked, _, seam = updated
    mesh, = table["definitions"]
    assert [len(mesh[k]) for k in ("points", "edges", "faces")] == [24, 40, 18]
    top_edge, *vertices = matches(seam)
    assert top_edge == ("unique", [edge])
    assert dict(ATTRS["edges"][0], edge=edge) in table["attributes"][0]["edges"]
    for (status, targets), old in zip(vertices, tips, strict=True):
        assert status == "unique" and targets[0] in mesh["edges"][edge]
        assert mesh["points"][targets[0]] == before[old]
    assert dims["items"][0]["anchors_m"] == label["anchors_m"]
    levels = [LIFT, LIFT]
    levels[index] += delta
    assert [height(h["point"]) for h in picked["items"]] == pytest.approx(levels, abs=.001)
    attrs = {a["face"]: a for a in table["attributes"][0]["faces"]}
    for tag, hit in zip([PAINT, INK], picked["items"], strict=True):
        f = hit["face"]
        assert attrs[f] == dict(tag, face=f)
    links = matches(refs)
    assert [v[0] for v in links[2:5]] == ["ambiguous" if delta < 0 else "unique"]*3
    walls = sorted((max(height(mesh["points"][i]) for i in ring), f)
                   for f, ring in common_walls(mesh))
    assert len(walls) == 2
    low, high = (f for _, f in walls)
    assert attrs[low] == dict(PAINT, face=low)
    if delta < 0:
        assert set(links[2][1]) == {low, high}
        assert attrs[high] == dict(INK if index == 0 else PAINT, face=high)
    else:
        assert links[2][1] == [low]
        assert attrs[high] == dict(face=high, material=[PAINT, INK][index]["material"])
