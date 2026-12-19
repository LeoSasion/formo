# SPDX-License-Identifier: GPL-3.0-or-later
"""Independent file-level STEP readback with a validation-only OCCT distribution."""
import argparse
from collections import Counter
from hashlib import sha256
from importlib import metadata
import json
import math
from pathlib import Path
from time import perf_counter_ns

from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_FACE, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS


def parts(shape, kind):
    cursor = TopExp_Explorer(shape, kind)
    while cursor.More():
        yield cursor.Current()
        cursor.Next()


def examine(path, *, bounds=False):
    reader = STEPControl_Reader()
    if reader.ReadFile(str(path)) != IFSelect_RetDone or not reader.TransferRoots():
        return {"valid": False, "failure": "read"}
    shape = reader.OneShape()
    if shape.IsNull():
        return {"valid": False, "failure": "null"}
    valid = BRepCheck_Analyzer(shape).IsValid()
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props)
    surfaces = Counter(BRepAdaptor_Surface(TopoDS.Face(f)).GetType().name
                       for f in parts(shape, TopAbs_FACE))
    result = {"valid": valid, "solids": sum(1 for _ in parts(shape, TopAbs_SOLID)),
              "surfaces": dict(surfaces), "volume_mm3": props.Mass(),
              "center_mm": list(props.CentreOfMass().Coord())}
    if bounds:
        from OCP.Bnd import Bnd_Box
        from OCP.BRepBndLib import BRepBndLib

        box = Bnd_Box()
        BRepBndLib.AddOptimal_s(shape, box, False, False)
        result["bounds_mm"] = [*box.CornerMin().Coord(), *box.CornerMax().Coord()]
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("directory", type=Path)
    parser.add_argument("--runs", type=int, default=9)
    args = parser.parse_args()
    assert args.runs >= 1
    expected = dict.fromkeys(["cylinder96", "cylinder768", "formo768", "sculta_step_analytic"],
                             math.pi * 2e9)
    expected.update(dict.fromkeys(["facets96", "sculta_step_planar"], 2e9 * 48 * math.sin(math.pi / 48)))
    expected.update(window=5.6e9, bore=16e9 - math.pi * 700**2 * 1000,
                    sphere_cap=16e9 + 2/3 * math.pi * 800**3,
                    mixed=16e9 - 48 * math.sin(math.pi / 48) * 700**2 * 1000)
    for n in (3, 96, 768, 2048):
        expected["api_analytic_cylinder"+str(n)] = 2e9 * math.pi
        expected["api_planar"+str(n)] = n * math.sin(2 * math.pi / n) * 1e9
    expected["api_window"] = 28 * 0.20000000298023224 * 1e9  # measured f32 wall thickness (m) → mm³
    files = sorted(args.directory.glob("*.step"))
    if not files:
        raise SystemExit("No STEP files to verify")
    for path in files:
        warm = examine(path)
        rows = []
        for _ in range(args.runs):
            start = perf_counter_ns()
            value = examine(path)
            rows.append({"ns": perf_counter_ns() - start, "stable": warm == value})
        ref = expected.get(path.stem)
        error = abs(warm["volume_mm3"] - ref) / ref if ref and "volume_mm3" in warm else None
        print(json.dumps({"case": path.stem, "calls": 1, "reader": metadata.version("cadquery-ocp-novtk"),
                          "sha256": sha256(path.read_bytes()).hexdigest(), "bytes": path.stat().st_size,
                          "values": warm, "relative_error": error, "samples": rows}))


if __name__ == "__main__":
    main()
