# SPDX-License-Identifier: GPL-3.0-or-later
"""Export the same FORMO rings to the read-only Sawhorse / meshbrep probes."""
import argparse
from pathlib import Path
import hashlib
import json
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT), str(ROOT / "benchmarks/sculta")]
from compare import CASES, groups  # noqa: E402
from core.group import world_mesh  # noqa: E402


def item(group):
    mesh = world_mesh(group)
    ids = {v: i for i, v in enumerate(mesh.vertices)}
    return {"name": group.name, "positions": [v.position.toTuple() for v in mesh.vertices],
            "faces": [[[ids[v] for v in ring] for ring in [f.loop, *f.hole_loops]] for f in mesh.faces],
            "lines": [[ids[e.v0], ids[e.v1]] for e in mesh.edges if not e.faces],
            "edge_flags": [[ids[e.v0], ids[e.v1], 3 * int(e.soft) + 4 * int(e.hidden)]
                           for e in mesh.edges if e.soft or e.hidden],
            "face_labels": list(range(len(mesh.faces))), "merge_coplanar": False}


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--lab", required=True, type=Path)
    lab = p.parse_args().lab
    inputs = {}
    for name in CASES:
        tool, wall = groups(name)
        inputs[name] = [item(wall), item(tool)]
    dest = lab / "fixtures" / "formo.json"
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(json.dumps(inputs, ensure_ascii=False, separators=(",", ":")) + "\n",
                    encoding="utf8", newline="\n")
    print(len(inputs), "pairs", hashlib.sha256(dest.read_bytes()).hexdigest())


if __name__ == "__main__":
    main()
