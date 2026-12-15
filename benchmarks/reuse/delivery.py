# SPDX-License-Identifier: GPL-3.0-or-later
"""Time a workbench IFC snapshot, including collection, checks, digest and labels."""
from __future__ import annotations

import argparse
import cProfile
import hashlib
import json
from pathlib import Path
import pstats
from samples import sample


def setup(kind, n):
    from PySide6.QtGui import QMatrix4x4, QVector3D as V
    from core import bim
    from core.group import Group
    from scripts.formo_workbench import Document

    doc = Document()
    scene = doc.scene
    scene.document_id = "2" * 32
    scene.ifc_namespace = "3" * 32
    scene.ifc_project.update(name="文档", project_type="Architecture",
                             delivery_version=1 if "legacy" in kind else 2)
    rings = [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)]
    step = 1.0 if "touch" in kind else 1.25
    for i in range(n * n):
        x, y = i % n * step, i // n * step
        if "cross" in kind and i % 7 == 1 and i % n:
            x -= .375
        if "equal" in kind and i == 1:
            x = 0.
        name = f"室 {i:05d}"
        cls = bim.IFC_CLASSES[i % len(bim.IFC_CLASSES)] if "mixed" in kind else "IfcSpace"
        if "columns" in kind:
            cls = "IfcColumn"
        uid = f"{i+1:032x}"
        if "placed" in kind:
            group = Group(name=name, uid=uid)
            group.xform = QMatrix4x4()
            group.xform.translate(x, y, 0.)
            if i % 5 == 3:
                group.xform.rotate(-5., 0., 0., 1.)
            scene.groups.append(group)
            x = y = 0.
            mesh = group.mesh
        else:
            mesh = scene.loose_mesh
        corners = [V(x + u, y + v, z) for z in (0., 3.) for u, v in ((0, 0), (1, 0), (1, 1), (0, 1))]
        hole = [[V(x + u, y + v, 3.) for u, v in ((.25, .25), (.25, .75), (.75, .75), (.75, .25))]]
        faces = []
        for k, ring in enumerate(rings):
            if k == 5 and "open" in kind and i % 11 == 2:
                continue
            holes = hole if k == 1 and "hole" in kind and i == 0 else None
            faces.append(mesh.add_face([corners[j] for j in ring], holes))
        if "placed" in kind:
            bim.tag_group(group, cls, name)
        else:
            bim.tag_faces(faces, cls, name, i + 1)
            for face in faces:
                face.attrs["ifc"]["uid"] = uid
    return doc


def benchmark(case, args):
    from core import bim, delivery_workflow
    from scripts import workbench_delivery as delivery

    kind, width = case.split("-")
    doc = setup(kind, int(width))
    revision = doc.revision

    def check(_):
        return delivery.snapshot(doc)

    def verify(data):
        assert data["revision"] == doc.revision == revision
        assert len(data["objects"]) == int(width) ** 2
        assert len(data["nonce"]) == 32 and data["today"]
        payload = {k: v for k, v in data.items() if k not in ("nonce", "today")}
        digest = hashlib.sha256(json.dumps(payload, separators=(",", ":"), ensure_ascii=False).encode()).hexdigest()
        assert data["report"]["model_fingerprint"]
        return dict(items=len(data["objects"]), digest=digest, fingerprint=data["report"]["model_fingerprint"])

    try:
        if args.profile:
            check(None)
            pr = cProfile.Profile()
            values = verify(pr.runcall(check, None))
            keys = ("_measure_shell", "collect_objects", "bounds", "_plain_spaces", "class_quantities",
                    "_room_pairs", "_duplicate_signature", "geometry_checks", "model_fingerprint")
            calls = dict.fromkeys(keys, 0)
            for (path, _, name), (_, n, *_) in pstats.Stats(pr).stats.items():
                if name in calls and Path(path).name in ("bim.py", "delivery_workflow.py"):
                    calls[name] += n
            print(json.dumps(dict(case=case, version=args.label, calls=calls, values=values)))
        else:
            values = sample(case, check, verify, version=args.label)
            assert "error" not in values, values
        objects = bim.collect_objects(doc.scene)
        results = delivery_workflow.geometry_checks(doc.scene, objects)
        if "equal" in kind:
            assert results["duplicates"]
        if "open" in kind or "hole" in kind:
            assert results["space_closed"]
        if "cross" in kind or "equal" in kind:
            assert results["space_overlap"]
        elif "touch" in kind or kind == "rooms":
            assert not any(results.values()), results
    finally:
        doc.close()


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--source", type=Path)
    p.add_argument("--label", default="current")
    p.add_argument("--profile", action="store_true")
    p.add_argument("--cases", nargs="+", default=["rooms-26", "placed-21", "mixed-17", "columns-20",
                                                  "touch-12", "crossopen-8", "hole-3", "equal-3",
                                                  "legacy-4", "rooms-1"])
    args = p.parse_args()
    if args.source:
        import core
        import scripts
        core.__path__ = [str(args.source / "core"), *core.__path__]
        scripts.__path__ = [str(args.source / "scripts"), *scripts.__path__]
        from core import delivery_workflow
        from scripts import workbench_delivery
        for m in (delivery_workflow, workbench_delivery):
            assert args.source.resolve() in Path(m.__file__).resolve().parents
    for case in args.cases:
        benchmark(case, args)


if __name__ == "__main__":
    main()
