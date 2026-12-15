# SPDX-License-Identifier: GPL-3.0-or-later
"""Compare fresh-model exporters after substituting only newly generated IDs."""
from __future__ import annotations

import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

CASES = ["regular", "mixed", "one", "round", "unique", "empty"]


def output(binary, name, *options):
    return subprocess.run([binary, name, *options], check=True, timeout=180, capture_output=True).stdout


def check(data, path):
    from scripts.formo_workbench import Document
    from core.orient import is_closed
    obj = json.loads(data)
    source = obj["scene"]
    uids = [g["uid"] for g in source["groups"]]
    namespace = source["ifc_namespace"]
    assert len(set([namespace, *uids])) == len(uids) + 1
    ids = {v.encode(): f"{i:032x}".encode() for i, v in enumerate([namespace, *uids])}
    assert all(re.fullmatch(b"[a-f0-9]{32}", k) for k in ids)
    normalized = re.sub(rb'(?<=")[a-f0-9]{32}(?=")', lambda m: ids[m[0]], data)
    assert len(normalized) == len(data)
    if path.exists():
        assert path.read_bytes() == normalized
    else:
        path.write_bytes(normalized)
    # Load each actual output, including the >2 MiB deferred geometry reader.
    doc = Document(path)
    try:
        objects = doc.scene.groups
        assert [g.uid for g in objects] == [ids[k.encode()].decode() for k in uids]
        assert [g.name for g in objects] == [g["name"] for g in source["groups"]]
        assert set(doc.scene.materials).issuperset(m["name"] for m in source["materials"])
        verify = list(range(len(objects))) if len(objects) < 100 else [0, 249, 250, 2500, len(objects)-1]
        for i in verify:
            g, saved = objects[i], source["groups"][i]
            assert (g.material or {}).get("mat") == saved.get("material", {}).get("mat")
            mesh = g.mesh
            proto = source["protos"][saved["proto"]]
            assert len(mesh.edges) == len(proto["edges"]) and len(mesh.faces) == len(proto["faces"])
            assert is_closed(mesh) == (len(proto["faces"]) > 1)
            if "ext" in saved:
                assert g.ext == saved["ext"]
                n = saved["ext"]["formo.cylinder.v1"]["segments"]
                assert sum(e.soft for e in mesh.edges) == n
                assert sum(e.curve is not None for e in mesh.edges) == 2*n
        return normalized, {"bytes": len(data), "groups": len(objects), "inspected_meshes": len(verify),
                            "sha256_normalized": sha256(normalized).hexdigest()}
    finally:
        doc.close()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("lab", type=Path)
    parser.add_argument("versions", nargs="+", type=Path)
    parser.add_argument("--verify-only", action="store_true")
    args = parser.parse_args()
    args.lab.mkdir(parents=True, exist_ok=True)
    for i, name in enumerate(CASES):
        baseline = None
        for version in args.versions:
            reduced, proof = check(output(version, name, "emit"), args.lab / f"{version.stem}-{name}.fm")
            if baseline is None:
                baseline = reduced
            assert baseline == reduced, (name, version.stem)
            print(json.dumps({"fixture": name, "version": version.stem, **proof}), flush=True)
        if args.verify_only:
            continue
        # Isolated processes. Warm up per executable and alternate the order by case.
        for version in (args.versions if i % 2 == 0 else reversed(args.versions)):
            case = json.loads(output(version, name))
            assert case["values"]["bytes"] == len(baseline) and len(case["samples"]) == 9
            print(json.dumps({"version": version.stem, **case}, separators=(",", ":")), flush=True)


if __name__ == "__main__":
    main()
