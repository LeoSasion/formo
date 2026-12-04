"""Profile just the authoritative snapshot after moving all 68 ordinary groups."""
import argparse
import cProfile
import hashlib
import inspect
import json
from pathlib import Path
import pstats
import tempfile
from types import ModuleType

from modeling_http import ROOT, fixture


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--server-source", type=Path, default=ROOT / "scripts/formo_workbench.py")
    cli.add_argument("--output", required=True, type=Path)
    args = cli.parse_args()
    source = args.server_source.read_bytes()
    wb = ModuleType("profiled_workbench")
    wb.__file__ = str(ROOT / "scripts/formo_workbench.py")
    exec(compile(source, wb.__file__, "exec"), wb.__dict__)
    wb._native.require()
    with tempfile.TemporaryDirectory() as directory:
        model = Path(directory) / "Many walls.igz"
        model.write_bytes(fixture(64))
        doc = wb.Document(model, model.name)
        opened = doc.snapshot("profile")
        groups = [o["id"] for o in opened["objects"] if o["kind"] == "group" and o["editable"]]
        doc.command({"op": "scene_add", "name": "Bench", "camera": opened["views"][0]["camera"]})
        options = {"metadata_only": True} if "metadata_only" in inspect.signature(doc.snapshot).parameters else {}
        doc.snapshot("profile", **options)
        doc.command({"op": "move", "ids": groups, "delta": [0, 0, 0.1]})
        prof = cProfile.Profile()
        state = prof.runcall(doc.snapshot, "profile")
    stats = pstats.Stats(prof).strip_dirs()
    functions = [{"function": "{}:{}({})".format(*key), "calls": count, "self_ms": own * 1000,
                  "inclusive_ms": total * 1000}
                 for key, (_, count, own, total, _) in stats.stats.items()]
    primitives = [state["mesh"][key] for key in ("triangles", "edges")]
    canonical = json.dumps(primitives, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()
    result = {"server_sha256": hashlib.sha256(source).hexdigest(), "groups": len(groups),
              "triangles": len(primitives[0]), "edges": len(primitives[1]),
              "primitive_sha256": hashlib.sha256(canonical).hexdigest(),
              "profile_ms": stats.total_tt * 1000, "total_calls": stats.total_calls,
              "top_functions": sorted(functions, key=lambda row: -row["inclusive_ms"])[:50]}
    args.output.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
