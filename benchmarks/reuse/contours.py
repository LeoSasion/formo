# SPDX-License-Identifier: GPL-3.0-or-later
"""Real ordered reconstruction, command and workbench response for each boolean fixture."""
from hashlib import sha256
import gc
import json
import os
from pathlib import Path
import sys

from samples import memory, sample

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "benchmarks" / "sculta"))
import compare
from core import solids
from formats import fuse


def digest(rows):
    return sha256(json.dumps(rows, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


def ordered(group):
    mesh = group.mesh
    positions = {v: i for i, v in enumerate(mesh.vertices)}
    topology = [[v.position.toTuple() for v in mesh.vertices],
                [[positions[e.v0], positions[e.v1], e.soft, e.hidden, e.layer] for e in mesh.edges],
                [[[[positions[v] for v in ring] for ring in [face.loop, *face.hole_loops]],
                  face.attrs] for face in mesh.faces]]
    return dict(compare.digest(group), order=digest(topology))


def command(case, wire, count):
    # compare.command measures the document change and optionally the full
    # encoded reply. History, persistence and checks are outside the timer.
    before = memory()
    _, warm = compare.command(case, "formo", wire, wire)
    if wire:
        saved = warm.pop("roundtrip")
        assert saved["uid"] and saved["resources"] and saved["sibling"]
        assert saved["shape"]["geometry_and_attrs"] == warm["geometry_and_attrs"], case
    values = {k: v for k, v in warm.items() if k != "wire_bytes"}
    trials = []
    for _ in range(count):
        gc.collect()
        ns, current = compare.command(case, "formo", wire, False)
        n = current.pop("wire_bytes", None)
        row = {"ns": ns, "stable": current == values}
        if n is not None:
            row["bytes"] = n
        if not row["stable"]:
            row["values"] = current
        trials.append(row)
    print(json.dumps({"case": case + (".wire" if wire else ".command"), "calls": 1,
                      "values": values, "samples": trials, "before": before, "after": memory()},
                     separators=(",", ":")), flush=True)


def fusion_input(result, sources):
    by_face = {}
    tagged = []
    for pts, attrs, f in solids._loops_from(result, sources):
        if f not in by_face:
            by_face[f] = dict(attrs, _solid_src=f)
        tagged.append((pts, by_face[f]))
    return tagged


def rings(merged):
    def points(ring):
        return [p.toTuple() for p in ring]

    values = [(points(row), [points(hole) for hole in holes], attrs,
               [points(loop) for loop in originals]) for row, holes, attrs, originals in merged]
    return {"regions": len(values), "holes": sum(len(v[1]) for v in values), "order": digest(values)}


def main():
    count = int(os.environ.get("FORMO_AUDIT_RUNS", 9))
    for case in compare.CASES:
        pair = compare.groups(case)
        try:
            sources, meshes = compare.convert(pair, compare.project(pair), "formo")
            result = compare.kernel(meshes, "formo")
            compare.rebuild(pair, result, sources)
        except solids.SolidError as err:
            rejected = {"rejected": case, "stage": compare.reason(err)}
            for wire in (False, True):
                try:
                    compare.command(case, "formo", wire, False)
                except (ValueError, solids.SolidError) as exc:
                    rejected["wire" if wire else "command"] = compare.reason(exc)
                else:
                    raise AssertionError(case)
            print(json.dumps(rejected), flush=True)
            continue
        loops = fusion_input(result, sources)
        sample(case + ".fuse", lambda _: fuse.fuse_coplanar_loops(loops), rings)
        sample(case + ".rebuild", lambda _: compare.rebuild(pair, result, sources), ordered)
        for wire in (False, True):
            command(case, wire, count)


if __name__ == "__main__":
    main()
