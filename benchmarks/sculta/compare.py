# SPDX-License-Identifier: GPL-3.0-or-later
"""Compare FORMO booleans to isolated Sculta and Rust Manifold adapters.

Each worker owns one headless document at a time. Inputs are fresh per trial.
Time validation/projection, conversion, forced kernel evaluation, reconstruction,
a complete command and a complete command through wire serialization separately.
Raw times are nanoseconds. Never add minima from different trials.
"""
from __future__ import annotations

from collections import Counter
from unittest.mock import patch
from hashlib import sha256
from importlib import metadata
from pathlib import Path
from time import perf_counter_ns as clock
import argparse
import ctypes
import gc
import json
import os
import platform
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

CASES = ("opening", "eight_openings", "touch", "coplanar", "identical", "thin",
         "large_origin", "dense_768", "painted", "existing_holes", "bim_instance", "shared_instance", "open_input",
         "non_manifold", "free_edge", "sliver", "same_depth")
ENGINES = ("formo", "sculta", "mr16", "mr19")
PIN = "bdf85539a2b458ba50e2acd92ec8a15d3bbc048b"


def memory():
    """Process high water, in bytes. Includes interpreter, libraries and fixtures."""
    if sys.platform == "win32":
        counters = (ctypes.c_size_t * 10)()
        size = ctypes.sizeof(counters)
        if not ctypes.windll.psapi.GetProcessMemoryInfo(ctypes.c_void_p(-1), counters, size):
            raise OSError("GetProcessMemoryInfo failed")
        # Two DWORDs precede the first SIZE_T on Windows x64.
        return {"peak_rss": counters[1], "rss": counters[2]}
    import resource
    return {"peak_rss": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss *
            (1 if sys.platform == "darwin" else 1024)}


def groups(case):
    from tests.test_solid_tools import _box, RED, BLUE
    from core.group import Group, _append_mesh
    from core import solids
    from PySide6.QtGui import QMatrix4x4

    depth = .001 if case == "thin" else .2
    x = 1_000_000 if case == "large_origin" else 0
    wall = _box(x, 0, 0, x + 10, depth, 3, RED, "wall")

    def window(a, b, y=-1, z=1):
        return _box(x+a, y, z, x+b, 1, 2, BLUE, "window")

    cutter = window(3, 5)
    if case == "eight_openings":
        cutter = Group(name="eight windows")
        for i in range(8):
            _append_mesh(cutter.mesh, window(i + .2, i + .8).mesh)
    elif case == "touch":
        cutter = window(3, 5, y=depth)
    elif case == "coplanar":
        cutter = window(3, 5, y=0, z=0)
    elif case == "identical":
        cutter = _box(x, 0, 0, x + 10, depth, 3, BLUE, "same")
    elif case == "dense_768":
        # The actual workbench high-segment Push/Pull, including curve IDs and smoothing.
        from tests.test_dense_cylinder import _circle, _push
        from scripts.formo_workbench import Document
        doc = Document()
        try:
            _push(doc, _circle(doc, 768), 2.)
            wall = Group(doc.scene.mesh, name="cylinder")
        finally:
            doc.close()
        cutter = _box(-.2, -.2, -1, .2, .2, 3, BLUE, "core")
    elif case == "painted":
        wall.layer = "Construction"
        for f in wall.mesh.faces:
            f.attrs.update(mat="Brick", opacity=.8, layer="Facade",
                           back={"mat": "Lining", "color": [.1, .4, .9]})
        for f in cutter.mesh.faces:
            f.attrs.update(mat="Reveal", layer="Opening")
        wall.mesh.edges[0].hidden = True
        wall.mesh.edges[1].layer = "Guides"
    elif case == "existing_holes":
        for a in (1, 4):
            wall = solids.run(solids.SUBTRACT, [window(a, a+1, z=0), wall])[1][0]
        cutter = window(7, 8)
    elif case == "bim_instance":
        wall.ifc = {"class": "IfcWall", "name": "South"}
        wall.layer = "Level 1"
        wall.xform = QMatrix4x4()
        wall.xform.translate(0, 0, .25)
        wall.component = True
    elif case == "shared_instance":
        wall.component = True
        wall.material = {"mat": "Slab", "color": [0.5, 0.4, 0.3]}
        wall.xform = QMatrix4x4()
        wall.xform.translate(.25, 0, .125)
    elif case == "open_input":
        wall.mesh.remove_face(wall.mesh.faces[-1])
    elif case in {"non_manifold", "free_edge"}:
        from PySide6.QtGui import QVector3D
        edge = wall.mesh.edges[0]
        if case == "non_manifold":
            wall.mesh.add_face([edge.a, edge.b, QVector3D(2, 1, 4)])
        else:
            wall.mesh.add_edge(QVector3D(-2, 0, 0), QVector3D(-1, 0, 0))
    elif case == "sliver":
        cutter = window(9.9998, 11.)
    elif case == "same_depth":
        cutter = _box(3, 0, 1, 5, depth, 2, BLUE, "coincident fronts")
    return [cutter, wall]


def project(pair):
    from core import solids
    a = solids._need_solid(pair[0], 0)
    b = solids._need_solid(pair[1], len(a[1]))
    return a, b


def convert(pair, operands, engine):
    from core import solids
    sources = solids._Sources()
    meshes = []
    for i, (group, operand, inward) in enumerate(zip(pair, operands, solids._inward(operands))):
        if engine == "formo":
            meshes.append(solids._to_manifold(group, operand, sources, i, inward))
        else:
            import sculta_probe
            mesh, faces, (v, t, f) = operand
            solids._register_sources(group, mesh, faces, sources, i)
            indices = t[:, ::-1].copy() if inward else t
            if engine == "sculta":
                candidate = sculta_probe.Probe(v, indices, f)
            else:
                cls = sculta_probe.Manifold16 if engine == "mr16" else sculta_probe.Manifold19
                try:
                    candidate = cls(v, indices, f, i + 1)
                except ValueError as exc:
                    if str(exc) != "status NotManifold":
                        raise
                    candidate = cls(*solids._conform_t_junctions(v, indices, f), i + 1)
            meshes.append(candidate)
    return sources, meshes


def kernel(meshes, engine, check=True):
    from core import solids
    a, b = meshes
    if engine == "formo":
        if check and (a ^ b).is_empty():
            raise solids.SolidError("no overlap")
        result = b - a
        # manifold3d defers evaluation until the lazy result is observed.
        result.num_tri()
        return result
    return b.subtract(a, check)


def rebuild(pair, result, sources):
    from core import solids
    from core.i18n import tr
    loops = solids._loops_from(result, sources)
    if not loops:
        raise solids.SolidError("empty")
    return solids._group_from_loops(loops, sources, tr(solids.RESULT_NAMES[solids.SUBTRACT]), pair[1].layer)


def prototype(pair, engine):
    sources, operands = convert(pair, project(pair), engine)
    return rebuild(pair, kernel(operands, engine), sources)


def digest(group):
    from core import solids
    from core.orient import is_closed

    def p(v):
        return tuple(0. if x == 0 else x for x in v.toTuple())

    def ring(seq):
        values = [p(v.position) for v in seq]
        i = values.index(min(values))
        return values[i:] + values[:i]

    mesh = group.mesh
    faces = sorted((ring(f.loop), sorted(ring(h) for h in f.hole_loops),
                    json.dumps(f.attrs, sort_keys=True, default=str)) for f in mesh.faces)
    edges = sorted((sorted([p(e.a), p(e.b)]), e.soft, e.hidden, e.layer or "",
                    e.curve is not None) for e in mesh.edges)
    curves = sorted(Counter(e.curve for e in mesh.edges if e.curve is not None).values())
    properties = [faces, edges, curves, group.layer, group.ifc, group.material, group.name]
    closed, volume = solids.solid_report(mesh)
    return {"faces": len(faces), "edges": len(edges), "vertices": len(mesh.vertices),
            "volume": volume, "solid": closed, "closed": is_closed(mesh),
            "holes": sum(len(f.hole_loops) for f in mesh.faces),
            "layer": group.layer, "ifc": group.ifc, "curves": curves,
            "soft": sum(e.soft for e in mesh.edges),
            "paints": dict(Counter(f.attrs.get("mat", "-") for f in mesh.faces)),
            "geometry_and_attrs": sha256(json.dumps(properties, default=str).encode()).hexdigest()}


def resources(scene, case):
    from core.layers import Layer
    from core.materials import Material
    layers = {"painted": ["Construction", "Facade", "Opening", "Guides"],
              "bim_instance": ["Level 1"]}.get(case, [])
    for name in layers:
        scene.layers.append(Layer(name))
    if case == "painted":
        palette = [Material("Brick", (1., 0., 0.), opacity=.8),
                   Material("Reveal", (0., 0., 1.)), Material("Lining", (.1, .4, .9))]
    elif case == "shared_instance":
        palette = [Material("Slab", (.5, .4, .3))]
    else:
        palette = []
    scene.materials.update({m.name: m for m in palette})


def resources_digest(scene):
    return {"layers": [l.name for l in scene.layers],
            "materials": [m.to_dict() for m in scene.materials.values()]}


def command(case, engine, wire, verify):
    from core import solids
    from scripts.formo_workbench import Document, _snapshot_json
    from formats import igz
    pair = groups(case)
    doc = Document()
    try:
        resources(doc.scene, case)
        resources_before = resources_digest(doc.scene)
        doc.scene.groups.extend(pair)
        sibling = None
        if case == "shared_instance":
            from core.group import Group
            sibling = Group(pair[1].mesh, name="Untouched")
            sibling.component = True
            from PySide6.QtGui import QMatrix4x4
            sibling.xform = QMatrix4x4()
            sibling.xform.translate(20, 0, 0)
            doc.scene.groups.append(sibling)
            sibling_hash = digest(sibling)["geometry_and_attrs"]
        original = list(doc.scene.groups)
        doc.snapshot("bench")
        ids = [g.uid for g in pair]
        args = {"op": "solid_operation", "operation": solids.SUBTRACT, "ids": ids}
        def candidate(op, selected):
            assert op == solids.SUBTRACT and selected == pair
            return list(selected), [prototype(selected, engine)]

        # Isolated worker only. Use the real workbench checks, selection and
        # command dispatch for every engine. Install instrumentation before timing.
        with patch.object(solids, "run", solids.run if engine == "formo" else candidate):
            t = clock()
            try:
                doc.command(args)
            except Exception:
                assert doc.scene.groups == original and not doc.history.undo_stack
                assert resources_digest(doc.scene) == resources_before
                raise
            doc.api_generation += 1
            if wire:
                payload = _snapshot_json(doc.snapshot("bench", prototypes=True))
            ns = clock() - t
        group = doc.scene.groups[0]
        final = [group] + original[2:]
        assert doc.scene.groups == final
        if sibling is not None:
            assert sibling.mesh is pair[1].mesh and sibling_hash == digest(sibling)["geometry_and_attrs"]
        record = digest(group)
        assert resources_digest(doc.scene) == resources_before
        if wire:
            record["wire_bytes"] = len(payload)
        assert doc.history.undo() and doc.scene.groups == original
        assert [g.uid for g in doc.scene.groups] == [g.uid for g in original]
        assert resources_digest(doc.scene) == resources_before
        assert doc.history.redo() and doc.scene.groups == final
        assert resources_digest(doc.scene) == resources_before
        assert digest(group)["geometry_and_attrs"] == record["geometry_and_attrs"]
        if verify:
            with tempfile.TemporaryDirectory() as tmp:
                dest = Path(tmp) / "case.fm"
                igz.save_scene(doc.scene, dest)
                other = Document(dest)
                try:
                    first = other.scene.groups[0]
                    assert [g.uid for g in final] == [g.uid for g in other.scene.groups]
                    record["roundtrip"] = {
                        "uid": first.uid == group.uid, "shape": digest(first),
                        "resources": resources_digest(other.scene) == resources_before,
                        "sibling": sibling is None or
                            digest(other.scene.groups[1])["geometry_and_attrs"] == sibling_hash,
                    }
                finally:
                    other.close()
        return ns, record
    finally:
        doc.close()


def reason(error):
    text = str(error)
    if "no overlap" in text.lower() or "do not overlap" in text.lower():
        return "no_overlap"
    if "empty" in text.lower() or "nothing" in text.lower():
        return "empty"
    return type(error).__name__ + ": " + text[:180]


def trial(case, engine, verify=False):
    row = {}
    pair = groups(case)
    started = clock()
    try:
        operands = project(pair)
        after = clock()
        row["project"] = after - started
        row["triangles"] = [len(item[2][1]) for item in operands]
        t = clock()
        sources, meshes = convert(pair, operands, engine)
        row["convert"] = clock() - t
        t = clock()
        raw = kernel(meshes, engine, False)
        row["difference"] = clock() - t
        if engine != "formo":
            audit = json.loads(raw.audit())
            row["source"] = {k: v for k, v in audit.items() if k != "geometry"}
        t = clock()
        result = kernel(meshes, engine)
        row["checked_kernel"] = clock() - t
        t = clock()
        group = rebuild(pair, result, sources)
        row["rebuild"] = clock() - t
        row["shape"] = digest(group)
        if engine != "formo":
            audit = json.loads(result.audit())
            row["source_checked"] = {k: v for k, v in audit.items() if k != "geometry"}
    except AssertionError:
        raise
    except Exception as exc:
        row["error"] = reason(exc)
    for key, wire in (("command", False), ("wire", True)):
        try:
            row[key], result = command(case, engine, wire, verify and wire)
            row[key + "_shape"] = result
        except AssertionError:
            raise
        except Exception as exc:
            row[key + "_error"] = reason(exc)
    return row


def worker(case, engine, n):
    from core import _native, solids
    import manifold3d
    import sculta_probe
    # Both workers have both libraries loaded. No timing while compiling.
    meta = {"case": case, "engine": engine, "core": _native.require().SOURCE_HASH,
            "manifold3d": metadata.version("manifold3d"), "sculta": PIN,
            "platform": platform.platform(), "python": platform.python_version()}
    before = memory()
    warm = trial(case, engine, True)
    rows = []
    for _ in range(n):
        gc.collect()
        rows.append(trial(case, engine))
    print(json.dumps({**meta, "before": before, "after": memory(), "warm": warm, "samples": rows}))


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--worker", choices=ENGINES)
    p.add_argument("--case", choices=CASES)
    p.add_argument("--runs", type=int, default=9)
    p.add_argument("--out", type=Path)
    args = p.parse_args()
    if args.worker:
        worker(args.case, args.worker, args.runs)
        return
    for i, case in enumerate([args.case] if args.case else CASES):
        order = ENGINES[i % len(ENGINES):] + ENGINES[:i % len(ENGINES)]
        for engine in order:
            proc = subprocess.run([sys.executable, "-B", __file__, "--worker", engine,
                                   "--case", case, "--runs", str(args.runs)],
                                  capture_output=True, text=True, check=False, timeout=600)
            if proc.returncode:
                raise RuntimeError(f"{case} {engine} exited {proc.returncode}: {proc.stderr[-600:]}")
            record = json.loads(proc.stdout)
            if args.out:
                args.out.mkdir(parents=True, exist_ok=True)
                (args.out / f"{case}-{engine}.json").write_text(
                    json.dumps(record, ensure_ascii=False, separators=(",", ":")) + "\n", encoding="utf8")
            row = record["samples"][0]
            print(case, engine, row.get("wire_error") or row.get("error") or
                  row["shape"]["geometry_and_attrs"][:8], row.get("wire", "-"), flush=True)


if __name__ == "__main__":
    main()
