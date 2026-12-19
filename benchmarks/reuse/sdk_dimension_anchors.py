# SPDX-License-Identifier: GPL-3.0-or-later
"""Whole live transactions with shared, occurrence-specific vertex holds."""
from pathlib import Path
import sys

from PySide6.QtGui import QVector3D as V
from samples import sample

from core.dimension import Dimension, VertexAnchor
from core.scene import Scene
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply
from tests.test_formo_model_component_height import resize
from tests.test_formo_model_component_topology import change, definition
from tests.test_formo_model_edit_topology import graph, split
from tests.test_formo_model_height import BOX


def setup(doc, count, labels):
    target = {"ref": "b"}
    grid = {"counts": [count - 1, 1, 1], "origin": [2000, 0, 0], "spacing": [2000, 0, 0]}
    result = apply(doc, [BOX, {"op": "make_component", "target": target},
                         {"op": "place_instances", "target": target, "grid": grid}])
    assert result["ok"] and len(doc.scene.groups) == count
    owner = doc.scene.groups[0]
    mesh = owner.mesh
    bottom, top = mesh.vertex_at(V()), mesh.vertex_at(V(0, 0, 2))
    # Hold known vertices directly. Interactive pick cost is outside this test.
    for i in range(count - labels, count):
        d = Dimension(V(2*i, 0, 0), V(2*i, 0, 2), V(0, -1, 0))
        d._scene = doc.scene
        for key, vertex in (("a", bottom), ("b", top)):
            d._hold(key, VertexAnchor(vertex, mesh, [doc.scene.groups[i]]))
        doc.scene.dimensions.append(d)
    return {"id": owner.uid}


def check(scene, count, labels, z, n):
    assert len(scene.dimensions) == labels and len(scene.groups) == count
    mesh = scene.groups[0].mesh
    assert all(g.mesh is mesh for g in scene.groups) and len(mesh.vertices) == n
    for i, d in enumerate(scene.dimensions, count - labels):
        g = scene.groups[i]
        assert d.a == V(2*i, 0, 0) and d.b == V(2*i, 0, z)
        for anchor in (d.anchor_a, d.anchor_b):
            assert anchor.chain == (g,) and anchor.mesh is mesh and mesh.registers(anchor.vertex)
    return {"placements": count, "dimensions": labels, "height_m": z, "vertices": n}


def measure(path, count, labels):
    doc = Document()
    try:
        target = setup(doc, count, labels)
        handle, _ = graph(doc, target)
        depth = len(doc.history.undo_stack)
        tag = f"live.{count}.{labels}"

        def replay(action):
            reply = apply(doc, [], action=action)
            assert reply["ok"] and len(reply["events"]) == 1
            return reply

        def fresh():
            if len(doc.history.undo_stack) != depth:
                replay("undo")
            check(doc.scene, count, labels, 2, 8)

        for case, step, z, n in [
                ("height", resize(target, count), 3.25, 8),
                ("split", change(target, split(0), handle, definition(count)), 2, 9)]:
            def verify(reply):
                assert reply["ok"] and len(reply["events"]) == 1
                assert len(reply["events"][0]["changes"]["updated"]) == count
                assert len(doc.history.undo_stack) == depth+1
                return check(doc.scene, count, labels, z, n)

            value = sample(tag+"."+case, lambda _: apply(doc, [step]), verify, fresh)
            assert "error" not in value

        def cycle(_):
            replay("undo")
            return replay("redo")

        value = sample(tag+".undo_redo", cycle, verify)
        assert "error" not in value
        # Use a new file for each trial, never replace an existing result.
        def save_open(out):
            igz.save_scene(doc.scene, out)
            back = Scene()
            igz.load_into(back, out)
            return back

        files = (path / f"{tag}.{i}.fm" for i in range(1000))

        def next_file():
            f = next(files)
            if f.exists():
                raise FileExistsError(f)
            return f

        value = sample(tag+".save_open", save_open,
                       lambda back: check(back, count, labels, 2, 9), next_file)
        assert "error" not in value
    finally:
        doc.close()


if __name__ == "__main__":
    folder = Path(sys.argv[1])
    folder.mkdir(parents=True, exist_ok=False)
    for size, dims in [(32, 2), (5000, 128)]:
        measure(folder, size, dims)
