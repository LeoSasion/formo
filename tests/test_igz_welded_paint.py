# SPDX-License-Identifier: GPL-3.0-or-later
"""Sparse FM edge paint must follow the vertices the loader actually welded."""

import json
import zipfile

import numpy as np
import pytest

from core import edge_style, lazy_mesh
from core.materials import Material
from core.mesh import DeferredMesh
from core.scene import Scene
from formats import igz
from scripts import workbench_mesh_attributes as attributes

INK = {"mat": "Ink", "color": [0.0, 1.0, 0.0]}


def drawing(case, count):
    x = 10000.0002 if case == "rounded" else 10000.25
    edges = [
        {"a": [x, 0, 0], "b": [10001, 0, 0], "material": INK},
        {"a": [10000.004, 0, 0], "b": [10001, 0, 0]},
    ]
    if case == "neighbor":
        edges = [
            {"a": [0.000049, 0, 0], "b": [0, 1, 0]},
            {"a": [0.000051, 0, 0], "b": [0, 2, 0], "material": INK},
            {"a": [0.001, 0, 0], "b": [0, 2, 0]},
        ]
    edges.extend({"a": [i, 3, 0], "b": [i, 4, 0]} for i in range(count))
    return {"igz_format": 2, "scene": {"edges": edges, "faces": []}}


def write(path, data, large):
    with zipfile.ZipFile(path, "x") as archive:
        archive.writestr("document.json", json.dumps(data).encode() + b" " * ((2 << 20) if large else 0))
    return path


def report(scene, slot):
    mesh = scene.mesh
    expected = {"edges": [{"edge": slot, "material": "Ink"}], "faces": []}
    materials = {"Ink": Material("Ink", color=tuple(INK["color"]))}
    assert attributes.read(mesh, set(), materials) == expected
    assert attributes.read(mesh, set(), materials, ([slot], [])) == expected
    assert attributes.read(mesh, set(), materials, ([slot + 1], [])) == {"edges": [], "faces": []}
    stream = edge_style.edge_vertices(mesh, scene)
    assert np.all(stream[slot * 2 : slot * 2 + 2, 3:6] == INK["color"])
    assert np.all(stream[slot * 2 + 2 : slot * 2 + 4, 3:6] == -1.0)
    return stream


@pytest.mark.parametrize("large", [False, True])
@pytest.mark.parametrize("bulk", [False, True])
@pytest.mark.parametrize("case", ["exact", "rounded", "neighbor"])
def test_direct_json_and_binary_resave_follow_actual_weld(tmp_path, monkeypatch, large, bulk, case):
    source = write(tmp_path / "source.fm", drawing(case, 1250 if bulk else 0), large)
    original = source.read_bytes()
    slot = int(case == "neighbor")
    direct, built = Scene(), Scene()
    for scene in (direct, built):
        igz.load_into(scene, source)
        assert type(scene.mesh) is DeferredMesh
    assert built.mesh.edges[slot].material == INK
    if case == "neighbor":
        assert built.mesh.edges[0].v0 is built.mesh.edges[1].v0
    before = built.mesh.capture_state()
    expected = report(built, slot)

    # Save without asking the viewport to prepare any drawing data first.
    target = tmp_path / "direct.fm"
    igz.save_scene(direct, target, fmt="json")
    compare = tmp_path / "built.fm"
    igz.save_scene(built, compare, fmt="json")
    assert (
        json.loads(target.read_bytes())["scene"]["edges"]
        == json.loads(compare.read_bytes())["scene"]["edges"]
    )
    assert np.array_equal(report(direct, slot), expected)
    assert type(direct.mesh) is DeferredMesh
    assert built.mesh.capture_state() == before
    assert direct.mesh.__dict__["_deferred_source"]["meta"]["edge_materials"] == [
        drawing(case, 0)["scene"]["edges"][slot]
    ]

    if bulk:
        monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
        target = tmp_path / "binary.fm"
        igz.save_scene(direct, target, fmt="auto")
        with zipfile.ZipFile(target) as archive:
            geom = json.loads(archive.read("document.json"))["scene"]["geom"]
        (row,) = geom["edge_materials"]
        assert row["a"] == list(built.mesh.edges[slot].a.toTuple())
        assert row["material"] == INK
    for plan_first in (False, True):
        again = Scene()
        igz.load_into(again, target)
        if plan_first:
            assert lazy_mesh.plan_of(again.mesh) is not None
            assert np.array_equal(report(again, slot), expected)
        assert again.mesh.edges[slot].material == INK
        assert np.array_equal(report(again, slot), expected)
    assert source.read_bytes() == original


@pytest.mark.parametrize("large", [False, True])
@pytest.mark.parametrize("bulk", [False, True])
def test_identical_coordinates_before_and_after_a_cell_is_claimed(tmp_path, large, bulk):
    from core.mesh import edge_materials

    edges = [
        {"a": [x, 0, 0], "b": [0, 2 if i == 3 else i + 1, 0]}
        for i, x in enumerate([0.000049, 0.000051, 0.00014999, 0.000051])
    ]
    edges[1]["material"] = INK
    edges[3]["material"] = {"color": [1.0, 0.0, 0.0]}
    if bulk:
        edges.extend(drawing("exact", 1250)["scene"]["edges"][2:])
    source = write(tmp_path / "occurrences.fm", {"igz_format": 2, "scene": {"edges": edges}}, large)
    scene = Scene()
    igz.load_into(scene, source)
    mesh = scene.mesh
    target = tmp_path / "checked.fm"
    assert list(edge_materials(mesh)) == [INK, edges[3]["material"]]
    igz.save_scene(scene, target, fmt="json")
    assert type(mesh) is DeferredMesh
    saved = json.loads(target.read_bytes())["scene"]["edges"]
    assert saved[1]["a"] != saved[3]["a"]
    for i in (1, 3):
        assert saved[i]["material"] == edges[i]["material"] == mesh.edges[i].material
    assert mesh.edges[0].v0 is mesh.edges[1].v0
    assert mesh.edges[2].v0 is mesh.edges[3].v0
    assert list(edge_materials(mesh)) == [INK, edges[3]["material"]]


@pytest.mark.parametrize("case", ["rounded", "neighbor", "boundary"])
@pytest.mark.parametrize("plan_first", [False, True])
def test_binary_archive_written_with_old_sparse_positions(tmp_path, monkeypatch, case, plan_first):
    data = drawing(case, 1250)
    if case == "boundary":
        # The old double stamp names the right edge already. Casting it
        # to float32 first would match a different edge created later.
        data["scene"]["edges"][:2] = [
            {"a": [0.00013, 0, 0], "b": [0, 2, 0]},
            {"a": [0.00005000000001, 0, 0], "b": [0, 1, 0], "material": INK},
            {"a": [0.00001, 0, 0], "b": [0, 1, 0]},
        ]
    slot = int(case != "rounded")
    src = write(tmp_path / "original.fm", data, False)
    scene = Scene()
    igz.load_into(scene, src)
    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0)
    good = tmp_path / "good.fm"
    igz.save_scene(scene, good, fmt="auto")
    legacy = tmp_path / "old.fm"
    with zipfile.ZipFile(good) as current, zipfile.ZipFile(legacy, "x") as old:
        for name in current.namelist():
            member = current.read(name)
            if name == "document.json":
                body = json.loads(member)
                stamp = data["scene"]["edges"][slot]
                # Keep the old raw positions, in reverse order, beside the
                # welded binary positions just as in the old archive.
                body["scene"]["geom"]["edge_materials"] = [dict(stamp, a=stamp["b"], b=stamp["a"])]
                member = json.dumps(body).encode()
            old.writestr(name, member)
    scene = Scene()
    igz.load_into(scene, legacy)
    if plan_first:
        report(scene, slot)
        assert type(scene.mesh) is DeferredMesh
    assert scene.mesh.edges[slot].material == INK
    report(scene, slot)


def test_binary_recovery_needs_an_unambiguous_connected_pair():
    xyz = np.array([[0.00004, 0.0, 0.0], [0.00016, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 2.0, 0.0]])
    edges = np.array([[0, 2], [1, 2]], dtype=np.int64)

    def stamp(x, end=2):
        return {"a": [x, 0.0, 0.0], "b": xyz[end].tolist(), "material": INK}

    ids = np.arange(len(xyz), dtype=np.int64)
    assert lazy_mesh.binary_paint_rows(xyz, edges, ids, [stamp(0.0001), stamp(0.000049, 3)]) == []
    assert lazy_mesh.binary_paint_rows(xyz, edges, ids, [stamp(0.000049)]) == [
        (0, xyz[0].tolist(), xyz[2].tolist())
    ]


@pytest.mark.parametrize("dtype", [np.int32, np.int64])
def test_binary_recovery_cannot_bind_to_a_face_side_missing_from_explicit_edges(dtype):
    xyz = np.array([[0.000049, 0.0, 0.0], [0.0, 2.0, 0.0], [2.0, 0.0, 0.0]])
    stamp = {"a": [0.000051, 0, 0], "b": [0, 2, 0], "material": INK}
    edges = np.array([[1, 2]], dtype=dtype)
    plan = lazy_mesh.plan(
        xyz,
        edges,
        None,
        None,
        None,
        [],
        np.arange(3, dtype=dtype),
        np.array([3], dtype=dtype),
        np.array([1], dtype=dtype),
        painted=[stamp],
    )
    assert len(plan.edges) == 3
    assert plan.edge_paint([stamp]) == [stamp]
    assert "paint_endpoints" not in plan.extra


def test_indexed_component_copy_keeps_its_own_paint():
    from core.mesh import Mesh
    from scripts.workbench_model_api import _private_mesh

    pos = np.array([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]])
    edges = np.array([[0, 1], [1, 2]], dtype=np.int64)
    mesh = Mesh()
    source = {
        "pos": pos,
        "edges": edges,
        "rings": np.empty(0, np.int64),
        "sizes": np.empty(0, np.int64),
        "counts": np.empty(0, np.int64),
        "face_attr": np.empty(0, np.int64),
        "flags": np.zeros(2, np.uint8),
        "curves": None,
        "layers": None,
        "meta": {},
        "sequential": True,
    }
    attributes.install(source, {"edges": [{"edge": 1, "material": "Ink"}]}, lambda name: dict(INK))

    def build(target):
        igz._load_mesh_json(target, igz._payload_from_arrays(source))

    assert DeferredMesh.defer(mesh, build, 0, source)
    clone = _private_mesh(mesh)
    assert lazy_mesh.plan_of(clone).edges.tolist() == edges.tolist()
    assert clone.edges[1].material == mesh.edges[1].material == INK
    clone.edges[1].material["color"][0] = 1.0
    assert mesh.edges[1].material == INK


@pytest.mark.parametrize("large", [False, True])
def test_empty_duplicate_paint_keeps_the_prior_welded_color(tmp_path, large):
    first = drawing("rounded", 0)["scene"]["edges"][0]
    other = {"a": first["b"], "b": first["a"], "material": {}}
    source = write(tmp_path / "empty.fm", {"igz_format": 2, "scene": {"edges": [first, other]}}, large)
    scene = Scene()
    igz.load_into(scene, source)
    assert igz._mesh_json(scene.mesh)["edges"][0]["material"] == INK
    (painted,) = scene.mesh.edges
    assert painted.material == INK
