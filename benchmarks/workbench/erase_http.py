# SPDX-License-Identifier: GPL-3.0-or-later
"""Loopback v3 deletion, active-layer and save checks. One test server at a time."""
from __future__ import annotations

import argparse
from collections import Counter
from contextlib import contextmanager
import itertools
import json
from pathlib import Path
import tempfile
from urllib.parse import urlencode
from urllib.request import Request, urlopen

from modeling_http import measured_server, request_sample

import formo_core
from PySide6.QtGui import QVector3D as V

from core import layers
from core.scene import Scene
from formats import igz


def square(x, y, size):
    return [V(x, y, 0), V(x + size, y, 0), V(x + size, y + size, 0), V(x, y + size, 0)]


def edge_key(a, b):
    return tuple(sorted((tuple(a), tuple(b))))


def sides(loop):
    return [edge_key(a.toTuple(), b.toTuple()) for a, b in zip(loop, loop[1:] + loop[:1])]


def fixture(name, path):
    scene = Scene()
    scene.layers.append(layers.Layer("East"))
    if name == "grid":
        for y in range(5):
            for x in range(5):
                scene.mesh.add_face(square(x, y, 1))
        keys = sides(square(0, 3, 1))
    else:
        outer = square(0, 0, 4)
        inner = square(1, 1, 1)
        for _ in range(2):
            scene.mesh.add_face(outer, [inner])
        keys = [sides(outer)[0], sides(outer)[1] if name == "outer" else sides(inner)[0]]
    igz.save_scene(scene, path)
    return path.read_bytes(), keys


@contextmanager
def session(origin, data, samples):
    state = request_sample(origin + "/api/session/open?name=erase.igz", data, "open", samples,
                           sync=3, mime="application/octet-stream")
    endpoint = origin + "/api/session/" + state["session"]
    try:
        yield state, endpoint
    finally:
        with urlopen(Request(endpoint, method="DELETE"), timeout=30) as response:
            assert response.status == 200


def outcome(path, name, restored, keys):
    scene = Scene()
    igz.load_into(scene, path)
    mesh = scene.mesh
    assert layers.active_layer(scene) == "East"
    assert all(layers.layer_of(f) == layers.DEFAULT_LAYER for f in mesh.faces)
    for f in mesh.faces:
        for loop in [f.loop, *f.hole_loops]:
            for a, b in zip(loop, loop[1:] + loop[:1]):
                edge = mesh.find_edge(a, b)
                assert edge is not None and f in edge.faces
    assert all(f in mesh.faces for e in mesh.edges for f in e.faces)
    line = edge_key((7, 7, 0), (9, 7, 0))
    edges = {edge_key(e.a.toTuple(), e.b.toTuple()): layers.layer_of(e) for e in mesh.edges}
    assert len(edges) == len(mesh.edges)
    if name == "grid":
        assert edges.pop(line) == "East"
    assert set(edges.values()) == {layers.DEFAULT_LAYER}
    if name == "grid":
        cells = {(x, y) for x in range(5) for y in range(5)}
        keep = cells if restored else cells - {(0, 2), (0, 3), (0, 4), (1, 3)}
        expected = {edge for x, y in cells for edge in sides(square(x, y, 1))}
        assert set(edges) == (expected if restored else expected - set(keys))
        assert len(mesh.faces) == len(keep)
        assert {frozenset(p.toTuple() for p in f.vertices) for f in mesh.faces} == {
            frozenset(p.toTuple() for p in square(x, y, 1)) for x, y in keep}
    else:
        expected = set(sides(square(0, 0, 4)) + sides(square(1, 1, 1)))
        assert set(edges) == (expected if restored else expected - {keys[1]})
        assert len(mesh.faces) == (2 if restored else int(name == "hole"))
        assert all(len(f.hole_loops) == int(restored) for f in mesh.faces)
    return len(mesh.faces), len(mesh.edges)


def exercise(origin, path, name, data, keys, order, samples):
    with session(origin, data, samples) as (initial, endpoint):
        revision = initial["revision"]

        def command(op, **args):
            nonlocal revision
            target = endpoint + "/command?" + urlencode({"base": revision})
            reply = request_sample(target, {"op": op, **args}, op, samples, sync=3)
            revision = reply["revision"]
            return reply

        command("layer_active", layer="East")
        # Drawing a coplanar line heals duplicates before deletion. Keep
        # those inputs intact and only check new-line assignment on the grid.
        if name == "grid":
            command("line", start=[7, 7, 0], end=[9, 7, 0])
        current = request_sample(endpoint, None, "snapshot", samples, sync=3)
        assert current["revision"] == revision
        assert len(current["objects"]) == len(initial["objects"]) == (25 if name == "grid" else 2)
        lookup = {edge_key(*edge["points"]): edge["id"] for edge in current["mesh"]["edges"]}
        ids = [lookup[e] for e in keys]
        if name == "grid":
            face, = [obj["id"] for obj in current["objects"] if obj["bounds"][0] == [0, 3, 0]]
            picked = command("selection_expand", ids=[face], mode="bounds")
            assert sorted(picked["selection"]) == sorted(ids)
            assert picked["selected"] == picked["selection"][0]
            ids = picked["selection"] if order is None else [ids[i] for i in order]
        states = []
        for op in ("delete", "undo", "redo"):
            command(op, **({"ids": ids} if op == "delete" else {}))
            action = "download" if op == "redo" else "recovery"
            target = endpoint + "/" + action + "?" + urlencode({"base": revision})
            with urlopen(Request(target, headers={"X-Formo-Sync": "3"}), timeout=30) as response:
                payload = response.read()
            path.write_bytes(payload)
            states.append(outcome(path, name, op == "undo", keys))
    assert states[0] == states[2]
    # Close the editing session before opening its final download.
    with session(origin, payload, samples) as (saved, _):
        assert len(saved["objects"]) == states[2][0]
        assert len(saved["mesh"]["edges"]) == states[2][1]
    return states


def run():
    samples = []
    summary = {}
    with tempfile.TemporaryDirectory(prefix="formo-history-") as folder:
        file = Path(folder) / "model.igz"
        with measured_server(timings=False) as origin:
            for name in ("grid", "outer", "hole"):
                data, keys = fixture(name, file)
                orders = [None, *itertools.permutations(range(4))] if name == "grid" else [None]
                for order in orders:
                    steps = exercise(origin, file, name, data, keys, order, samples)
                    if name not in summary:
                        summary[name] = {"states": steps, "runs": 0}
                    assert steps == summary[name]["states"]
                    summary[name]["runs"] += 1
    return {"source": formo_core.SOURCE_HASH, "protocol": 3, "results": summary,
            "json_replies": dict(Counter(row["label"] for row in samples)),
            "files_reopened": 3 * sum(item["runs"] for item in summary.values())}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if not __debug__:
        parser.error("Run without -O")
    report = json.dumps(run(), indent=2) + "\n"
    if args.out:
        with args.out.open("xb") as f:
            f.write(report.encode())
    else:
        print(report, end="")
