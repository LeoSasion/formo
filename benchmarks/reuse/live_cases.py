# SPDX-License-Identifier: GPL-3.0-or-later
"""Time first publish, first editable graph and full drawing independently.

A process loads exactly one adapter, either the current module or a named
checkout file in a lab. No engine selection is exposed in FORMO.
"""
from __future__ import annotations

import argparse
from hashlib import sha256
import importlib.util
import json
from pathlib import Path
import sys

from samples import sample

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))


def load_adapter(path):
    if path is None:
        from scripts import workbench_model_api
        return workbench_model_api
    spec = importlib.util.spec_from_file_location("audit_adapter", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def steps(shape):
    if shape.startswith("slab"):
        from profiles import courtyard, grid, outline
        if shape == "slab-small":
            return courtyard()[:3]
        if shape == "slab-grid":
            return grid(8, 4)[:3]
        if shape == "slab-holes":
            data = outline(384)
            data[0]["holes"] = grid(8, 4)[0]["holes"]
            data[0]["vertices"] = [[2*x+9000, 2*y+5000] for x, y in data[0]["vertices"]]
            return data
        if shape == "slab-flat":
            return outline(512)[:1]
        return outline(int(shape.removeprefix("slab")))
    if shape.startswith("cylinder"):
        n = int(shape.removeprefix("cylinder"))
        return [{"op": "cylinder", "segments": n, "origin": [2, -3, 4], "name": "圆柱",
                 "radius": 1, "height": 2}]
    if shape == "mixed":
        return [{"op": "define_material", "name": "砖", "rgb": [0, 155, 207]},
                {"op": "rectangle", "size": [2, 3], "origin": [8, 2, 0]},
                {"op": "rectangle", "size": [4, .2], "as": "wall"},
                {"op": "extrude", "target": {"ref": "wall"}, "height": 3},
                {"op": "paint", "target": {"ref": "wall"}, "material": "砖"},
                {"op": "cylinder", "radius": .0035, "height": .01, "segments": 64, "origin": [-1, 0, 0]},
                {"op": "cylinder", "radius": 30000, "height": .001, "segments": 5}]
    return [{"op": "box", "size": [4, .2, 3], "origin": [i * 5, 0, 0]}
            for i in range(int(shape.removeprefix("boxes")))]


def hash_json(value):
    return sha256(json.dumps(value, sort_keys=True, allow_nan=False, separators=(",", ":")).encode()).hexdigest()


def proof(doc, reply, wire, *, previous=None):
    from formats.igz import _mesh_json
    from core.orient import is_closed
    result = {}
    ids = [g.uid for g in doc.scene.groups]
    assert ids == reply["events"][0]["changes"]["created" if previous is None else "updated"]
    if wire:
        drawing = json.loads(wire)["mesh"]
        for name in ("triangles", "edges"):
            for row in drawing[name]:
                row["object"] = ids.index(row["object"])
            result[name] = len(drawing[name])
        result["drawing"] = hash_json([drawing["triangles"], drawing["edges"]])

    curves = {}
    def curve(key):
        return curves.setdefault(key, len(curves)) if key is not None else None
    graphs = []
    for g in doc.scene.groups:
        m = g.mesh
        indexed = _mesh_json(m)
        vertices = {v: i for i, v in enumerate(m.vertices)}
        faces = {f: i for i, f in enumerate(m.faces)}
        assert indexed == _mesh_json(m)
        assert all(m.vertex_at(v.position) is v for v in m.vertices)
        assert is_closed(m) == (len(m.faces) > 1)
        graphs.append([g.name, g.layer, g.ext, g.xform.data(), g.material,
                       [v.position.toTuple() for v in vertices],
                       [[vertices[e.v0], vertices[e.v1], e.soft, e.hidden, curve(e.curve),
                         [faces[f] for f in e.faces]] for e in m.edges],
                       [[vertices[v] for v in f.loop] for f in faces]])
        if any(f.hole_loops for f in faces):
            graphs[-1].append([[[vertices[v] for v in ring] for ring in f.hole_loops] for f in faces])
    result.update(graph=hash_json(graphs), curves=len(curves), groups=len(graphs))
    old = list(doc.scene.groups)
    current = [g.mesh for g in old]
    assert doc.history.undo()
    if previous is None:
        assert not doc.scene.groups and not doc.scene.materials
    else:
        assert [g.mesh for g in doc.scene.groups] == previous
    assert doc.history.redo() and doc.scene.groups == old
    assert [g.mesh for g in doc.scene.groups] == current
    assert [g.uid for g in doc.scene.groups] == ids
    return result


def measure(api, label, shape, mode, runs):
    from scripts.formo_workbench import Document, _snapshot_json

    def prepare():
        doc = Document()
        doc.snapshot("audit")
        base = api.execute(doc, {"version": 1, "action": "query"}, allow_edit=False)["revision"]
        recipe = {"version": 1, "action": "apply", "steps": steps(shape), "base": base}
        if shape.startswith("slab"):
            recipe["unit"] = "mm"
        return doc, recipe

    def run(data):
        doc, request = data
        try:
            reply = api.execute(doc, request, allow_edit=True)
            assert reply["ok"], reply.get("error")
            wire = None
            if mode == "draw":
                wire = _snapshot_json(doc.snapshot("audit", prototypes=True))
            if mode == "editable":
                for group in doc.scene.groups:
                    assert len(group.mesh.faces)
            return doc, reply, wire
        except Exception:
            doc.close()
            raise

    def verify(value):
        doc, reply, wire = value
        try:
            return proof(doc, reply, wire)
        finally:
            doc.close()

    result = sample(f"{shape}.{mode}", run, verify, prepare, count=runs, version=label)
    assert "graph" in result, result


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--adapter", type=Path)
    p.add_argument("--label", default="current")
    p.add_argument("--verify-only", action="store_true")
    p.add_argument("--reverse", action="store_true")
    p.add_argument("--slabs", action="store_true")
    args = p.parse_args()
    api = load_adapter(args.adapter)
    cases = ["cylinder768", "boxes1", "boxes32", "mixed", "cylinder3", "cylinder96", "cylinder2048"]
    if args.slabs:
        cases = ["slab512", "slab-holes", "slab-flat", "slab256", "slab255", "slab-small", "slab-grid", "cylinder768"]
    for case in reversed(cases) if args.reverse else cases:
        for mode in ("apply", "draw", "editable"):
            measure(api, args.label, case, mode, 1 if args.verify_only else 9)


if __name__ == "__main__":
    main()
