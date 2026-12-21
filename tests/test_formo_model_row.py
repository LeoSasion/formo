# SPDX-License-Identifier: GPL-3.0-or-later
"""Join two independently painted walls in one stroke on a divided sheet."""
import math

import pytest

from tests.test_formo_model_api import binaries, execute_cli, recipe
from tests.test_formo_model_attribute_plugin import ATTRS, SETUP
from tests.test_formo_model_attributes import read
from tests.test_formo_model_edit_topology import matches, resolve
from tests.test_formo_model_files import native_query
from tests.test_formo_model_local_pull import measure, pulling, ray, sight
from tests.test_formo_model_panel_pull import CENTER, PAINT
from tests.test_formo_model_terrace import (
    RIGHT, adjacent, attach_paint_and_dimension, common_walls, compare_routes, height,
)

PICKS = ([625, 1500], CENTER, RIGHT)


def seed_row(cli, folder, left, right):
    seed = adjacent()
    seed["attributes"]["faces"].insert(1, dict(PAINT, face=3))
    ref = {"ref": "grid"}
    path = folder / "分区.fm"
    made = execute_cli([cli, "run", "--output", path],
                       recipe("apply", [*SETUP[:4], seed, sight(ref, *PICKS)]))
    target = {"id": made["results"][-1]["targets"][0]["path"][0]}
    refs = []
    for i, x, delta in [(0, 1.25, left), (2, 2.5, right)]:
        casts, = native_query(cli, path, [sight(target, *PICKS)])
        command = pulling(target, casts["targets"][0], casts["items"][i]["face"], delta)
        raised, color, label = [folder / f"{i}-{name}.fm" for name in ("抬高", "涂装", "尺寸")]
        op = execute_cli([cli, "run", "--open", path, "--output", raised],
                         recipe("apply", [command, read(target)]))
        paint, dim, (f, a, b, foot, tip) = attach_paint_and_dimension(
            target, op["results"][-1], paint_ledge=True, x=x)
        changed = execute_cli([cli, "run", "--open", raised, "--output", color],
                              recipe("apply", [paint, read(target)]))
        h = changed["results"][-1]["instances"][0]["handle"]
        dim["binding"]["expected"] = h
        execute_cli([cli, "run", "--open", color, "--output", label], recipe("apply", [dim]))
        path = label
        refs.append(resolve(target, h, ("face", f), ("edge", a), ("edge", b),
                            ("vertex", foot), ("vertex", tip)))
    return target, path, [read(target), sight(target, *PICKS), measure(target),
                          {"op": "list_dimensions", "limit": 4}, *refs]


def check_row(rows, levels, split):
    table, hits, inspection, dims, *refs = rows
    assert len(dims["items"]) == 2
    mesh, = table["definitions"]
    attrs, = table["attributes"]
    edges = {a["edge"]: a for a in attrs["edges"]}
    faces = {a["face"]: a for a in attrs["faces"]}
    assert [height(r["point"]) for r in hits["items"]] == pytest.approx(levels, abs=.001)
    same = sum(a == b for a, b in zip(levels, levels[1:]))
    assert [len(mesh[k]) for k in ("points", "edges", "faces")] == [
        28 - 2*same, 48 - 3*same, 23 - same]
    length = math.sqrt(1.25)
    a, b, c = [z/1000 for z in levels]
    area = 23.75*length + 2*(a+b)*(1.25+length) + 2*c*(2.5+length)
    area -= length*(min(a, b)+min(b, c))
    assert inspection["topology"]["area_m2"] == pytest.approx(area, abs=.00005)
    for j, x in enumerate((1.25, 2.5)):
        wall, *rest = matches(refs[j])
        expected = "ambiguous" if split[j] else "unique"
        assert [m[0] for m in (wall, *rest[:2])] == [expected]*3
        assert all(m[0] == "unique" for m in rest[2:])
        bands = sorted((max(height(mesh["points"][v]) for v in ring), f)
                       for f, ring in common_walls(mesh, x))
        assert len(bands) == 1 + int(levels[j] != levels[j+1])
        assert set(wall[1]) == {f for _, f in bands[:1+int(split[j])]}
        for f in wall[1]:
            assert faces[f] == dict(PAINT, face=f)
        for _, ids in rest[:2]:
            for e in ids:
                assert edges[e] == dict(ATTRS["edges"][0], edge=e)


@pytest.mark.parametrize("levels,adjust", [
    ([300., 200., 400.], 30.), ([300., 350., 400.], -15.),
    ([300., 450., 400.], -15.), ([300., 300., 300.], 80.), ([300., 300., 300.], -70.),
])
def test_join_from_the_middle_and_reopen_both_flanks(tmp_path, levels, adjust):
    cli, _ = binaries()
    left, center, right = levels
    target, source, view = seed_row(cli, tmp_path, left, right)
    before = native_query(cli, source, view)
    anchors = [item["anchors_m"] for item in before[3]["items"]]
    heights = [left, 0., right]
    for i, delta in enumerate([center, adjust]):
        hit = before[1]["items"][1]
        h, = before[1]["targets"]
        op = pulling(target, h, hit["face"], delta)
        params = dict(handle=h, ray_mm=ray(CENTER), distance_mm=delta)
        direct, saved = [tmp_path / f"{i}-{s}.fm" for s in ("命令", "插件")]
        result = execute_cli([cli, "run", "--open", source, "--output", direct], recipe("apply", [op]))
        after = native_query(cli, direct, view)
        heights[1] += delta
        check_row(after, heights, [z > heights[1] for z in (left, right)])
        assert [item["anchors_m"] for item in after[3]["items"]] == anchors
        compare_routes(source, direct, saved, view, before, after, op, params,
                       result, -700., permissions=True)
        source, before = saved, after
