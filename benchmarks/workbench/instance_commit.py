"""Measure confirmed placement edits on two instances of the bundled Bench."""
import argparse
import hashlib
import json
from pathlib import Path
from urllib.parse import urlencode

from modeling_http import ROOT, measured_server, request_sample


def measure(base, sync, repeats):
    rows = []
    initial = request_sample(base + "/api/session", {"kind": "new"}, "new", rows, sync=sync)
    route = base + "/api/session/" + initial["session"]
    revision = initial.get("revision")

    def command(label, op, **args):
        nonlocal revision
        suffix = "?" + urlencode({"base": revision}) if revision is not None else ""
        result = request_sample(route + "/command" + suffix, {"op": op, **args}, label, rows, sync=sync)
        revision = result.get("revision", revision)
        mesh = result.get("mesh") or {}
        rows[-1].update(placement_only=bool(result.get("placement_only")),
                        triangles=len(mesh.get("triangles", [])), edges=len(mesh.get("edges", [])))
        return result

    near = command("place_near", "component_place", source="builtin", id="banco", point=[2, -4, 0])
    far = command("place_far", "component_place", source="builtin", id="banco", point=[5, -4, 1])
    a, b = near["selected"], far["selected"]
    assert a != b
    geometry = {name: len(far["mesh"][name]) for name in ("triangles", "edges", "groups")}
    for n in range(repeats):
        sign = 1 if n % 2 == 0 else -1
        command("move_near", "move", id=a, delta=[sign * .125, 0, 0])
        command("move_far", "move", id=b, delta=[0, sign * .25, 0])
        command("rotate_near", "rotate", id=a, center=[2, -4, 0],
                axis=[0, 0, 1], angle_deg=sign * 15)
        command("mirror_far", "scale", id=b, center=[5, -4, 1], factor=[-1, 1, 1])
        command("undo_mirror", "undo")
        command("redo_mirror", "redo")
    full = request_sample(route, None, "verify_full", rows, sync=sync)
    assert [o["id"] for o in full["objects"] if o["name"] == "Bench"] == [a, b]
    assert {name: len(full["mesh"][name]) for name in geometry} == geometry
    model = ROOT / "resources/components/banco.igz"
    return {"fixture": "resources/components/banco.igz", "sha256": hashlib.sha256(model.read_bytes()).hexdigest(),
            "protocol": sync, "geometry": geometry, "samples": rows}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--server-source", type=Path)
    parser.add_argument("--sync", type=int, choices=(1, 2), default=2)
    parser.add_argument("--repeats", type=int, default=4)
    args = parser.parse_args()
    with measured_server(args.server_source) as url:
        data = measure(url, args.sync, args.repeats)
        args.output.write_text(json.dumps(data, indent=2), encoding="utf8")
