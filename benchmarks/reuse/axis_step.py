# SPDX-License-Identifier: GPL-3.0-or-later
"""Check the analytic axis, actual facet planes and tilted holes in independent OCCT."""
import argparse
from hashlib import sha256
from importlib import metadata
import json
import math
from pathlib import Path
import subprocess

from step_readback import examine
from samples import sample

DIR = Path(__file__).resolve().parents[2]
TILTS = [("x", 0, (0, 0, 1)), ("x", 90, (0, -1, 0)), ("x", 180, (0, 0, -1)),
         ("x", 270, (0, 1, 0)), ("y", 90, (1, 0, 0)), ("y", -90, (-1, 0, 0))]
N = 96


def export(cli, path, steps):
    body = {"version": 1, "action": "apply", "unit": "mm", "steps": steps}
    proc = subprocess.run([cli, "run", "--output", path], input=json.dumps(body).encode(),
                          capture_output=True, check=True, timeout=90)
    reply = json.loads(proc.stdout)
    data = path.read_bytes()
    assert reply["ok"] and reply["results"][-1]["text"].encode() == data
    return sha256(data).hexdigest()


def cases():
    t = {"ref": "c"}
    for axis, angle, up in TILTS:
        for sign in [1, -1]:
            steps = [{"op": "cylinder", "as": "c", "radius": 500, "height": 2000,
                      "segments": N, "origin": [2000, 3000, 4000]},
                     {"op": "rotate", "target": t, "axis": axis, "degrees": angle}]
            if sign < 0:
                steps.append({"op": "mirror", "axis": "x", "target": t})
            direction = [sign*up[0], up[1], up[2]]
            center = [v + d*1000 for v, d in zip([2000, 3000, 4000], direction, strict=True)]
            bounds = [c + s * (1000 if d else 500) for s in [-1, 1]
                      for c, d in zip(center, direction, strict=True)]
            for mode in ["analytic_cylinder", "planar"]:
                name = f"{axis}_{angle}_{sign}_{mode}"
                if mode == "planar":
                    volume = 500**2 * 2000 * N/2 * math.sin(math.tau/N)
                    surfaces = {"GeomAbs_Plane": N+2}
                else:
                    volume = math.pi * 500**2 * 2000
                    surfaces = {"GeomAbs_Plane": 2, "GeomAbs_Cylinder": 1}
                last = {"op": "export_step", "target": t, "representation": mode}
                yield name, steps + [last], center, bounds, volume, surfaces
    steps = json.loads((DIR / "examples/model/turn-axes.json").read_bytes())["steps"]
    for label, y in [("panel", 0), ("opposite", 5000)]:
        last = {"op": "export_step", "target": {"ref": label}, "representation": "planar"}
        yield label, steps + [last], [2000, y-125, 1500], [0, y-250, 0, 4000, y, 3000], 2.5e9, {
            "GeomAbs_Plane": 10}


def main():
    p = argparse.ArgumentParser()
    p.add_argument("cli", type=Path)
    p.add_argument("out", type=Path)
    args = p.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)

    def test(label, steps, center, bounds, volume, surfaces):
        path = args.out / (label + ".step")
        checksum = export(args.cli, path, steps)

        def verify(value):
            assert value["valid"] and value["solids"] == 1, (label, value)
            assert value["surfaces"] == surfaces, (label, value)
            err = abs(value["volume_mm3"]-volume)/volume
            position = math.dist(center, value["center_mm"])
            extent = math.dist(bounds, value["bounds_mm"])
            assert err < 1e-7 and position < 1e-5 and extent < 1e-5, (label, value, err, position, extent)
            return {**value, "volume_relative_error": err, "center_error_mm": position,
                    "bounds_error_mm": extent}

        value = sample(label, lambda _: examine(path, bounds=True), verify, sha256=checksum,
                       reader=metadata.version("cadquery-ocp-novtk"), bytes=path.stat().st_size)
        assert value.get("valid"), (label, value)

    for case in cases():
        test(*case)


if __name__ == "__main__":
    main()
