# SPDX-License-Identifier: GPL-3.0-or-later
"""Produce native CLI and workbench exports for independent CAD readback."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))


def produce(cli, out):
    out.mkdir(parents=True, exist_ok=True)
    for n in (3, 96, 768, 2048):
        for representation in ("analytic_cylinder", "planar") if n in (3, 96) else ("analytic_cylinder",):
            name = "api_" + representation + str(n)
            steps = [{"op": "cylinder", "radius": 1000, "height": 2000, "segments": n,
                      "origin": [2000, 3000, -1000], "as": "body"},
                     {"op": "export_step", "target": {"ref": "body"}, "representation": representation}]
            recipe = {"version": 1, "action": "apply", "unit": "mm", "steps": steps}
            target = out / f"{name}.step"
            args = [cli, "run"]
            if not target.exists():
                args.extend(["--output", str(target)])
            proc = subprocess.run(args, input=json.dumps(recipe).encode(), capture_output=True)
            reply = json.loads(proc.stdout)
            if not reply["ok"]:
                raise RuntimeError((name, reply["error"]))
            step = reply["results"][-1]
            assert target.read_bytes() == step["text"].encode("utf8")
            print(name, step["faces"], step["volume_m3"])

    from scripts import workbench_model_api
    from scripts.formo_workbench import Document
    from core import solids
    from tests.test_solid_tools import _box, BLUE, RED
    doc = Document()
    try:
        wall = _box(0, 0, 0, 10, .2, 3, RED, "wall")
        opening = _box(3, -1, 1, 5, 1, 2, BLUE, "opening")
        cut, = solids.run(solids.SUBTRACT, [opening, wall])[1]
        doc.scene.groups.append(cut)
        reply = workbench_model_api.execute(doc, {"version": 1, "action": "query",
            "steps": [{"op": "export_step", "target": {"id": cut.uid}}]}, allow_edit=False)
        assert reply["ok"], reply.get("error")
        step = reply["results"][0]
        print("api_window", step["faces"], step["volume_m3"])
        file = out / "api_window.step"
        if file.exists():
            assert file.read_bytes() == step["text"].encode()
        else:
            file.write_bytes(step["text"].encode())
    finally:
        doc.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("cli", type=Path)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    produce(args.cli, args.directory)
