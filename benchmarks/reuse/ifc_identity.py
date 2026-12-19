# SPDX-License-Identifier: GPL-3.0-or-later
"""End-to-end IFC writer, logical object references and live delivery report."""
import argparse
import cProfile
import hashlib
import json
from pathlib import Path
import pstats
import re

from delivery import setup
from samples import sample


def digest(data):
    return hashlib.sha256(json.dumps(data, ensure_ascii=False, separators=(",", ":")).encode()).hexdigest()


def run(args, kind, n):
    from core import bim, delivery_workflow as workflow
    from formats.ifc import save_ifc
    from scripts.workbench_delivery import snapshot

    doc = setup(kind, n)
    scene = doc.scene
    objects = bim.collect_objects(scene)

    def keys(_):
        return [workflow.object_key(scene, o) for o in objects]

    def verify_ids(values):
        assert len(set(values)) == len(values) == n * n
        return {"items": len(values), "digest": digest(values)}

    def report(_):
        return snapshot(doc)

    def verify_report(data):
        assert [e["id"] for e in data["objects"]] == ids
        assert data["report"]["model_fingerprint"]
        return {"items": len(ids), "digest": digest({k: v for k, v in data.items() if k not in ("today", "nonce")})}

    def destination():
        folder = args.output / case / str(next(serial))
        folder.mkdir(parents=True)
        return folder / "sample.ifc"

    def write(path):
        return save_ifc(scene, path), path

    def verify_file(result):
        count, path = result
        assert count == len(ids)
        raw = path.read_bytes()
        roots = re.findall(rb"#\d+=IFC\w+\('([0-3][A-Za-z0-9_$]{21})',", raw)
        assert len(roots) == len(set(roots))
        assert set(s.encode() for s in ids).issubset(roots)
        # Only two wall-clock fields vary. Leave every ID, reference and row intact.
        raw, a = re.subn(rb"(FILE_NAME\('sample.ifc',')\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(')", rb"\1TIME\2", raw)
        raw, b = re.subn(rb"(IFCOWNERHISTORY\([^\r\n]+,)\d+(\);)", rb"\1TIME\2", raw)
        assert (a, b) == (1, 1)
        return {"items": count, "roots": len(roots), "sha256": hashlib.sha256(raw).hexdigest()}

    case = f"{kind}-{n}"
    serial = iter(range(1000))
    try:
        ids = keys(None)
        if args.profile:
            pr = cProfile.Profile()
            result = verify_report(pr.runcall(report, None))
            names = ("object_key", "stable_guid", "object_identity")
            calls = {name: sum(size for (_, _, fn), (_, size, *_) in pstats.Stats(pr).stats.items()
                               if fn == name) for name in names}
            print(json.dumps(dict(case=case, calls=calls, values=result)))
            return
        for name, call, verify in [("keys", keys, verify_ids), ("snapshot", report, verify_report)]:
            value = sample(f"{name}.{case}", call, verify, version=args.label)
            assert "error" not in value
        # Plain IFC export has no professional delivery profile or sign-off.
        scene.ifc_project["delivery_version"] = 1
        value = sample(f"write.{case}", write, verify_file, destination, version=args.label)
        assert "error" not in value
    finally:
        doc.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True, help="Fresh output directory")
    parser.add_argument("--label", required=True)
    parser.add_argument("--source", type=Path)
    parser.add_argument("--profile", action="store_true")
    args = parser.parse_args()
    if args.source:
        import core
        import formats
        import scripts
        for module in (core, formats, scripts):
            module.__path__ = [str(args.source / module.__name__), *module.__path__]
        from core import delivery_workflow, ifc_identity
        from formats import ifc
        from scripts import workbench_delivery
        for module in (delivery_workflow, ifc_identity, ifc, workbench_delivery):
            assert args.source.resolve() in Path(module.__file__).resolve().parents
    for kind, n in [("rooms", 26), ("placed", 21), ("mixed", 10), ("rooms", 1)]:
        run(args, kind, n)
