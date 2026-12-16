# SPDX-License-Identifier: GPL-3.0-or-later
"""Real workbench saves. Record each scope independently and never add stage times."""
from __future__ import annotations

import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import sys

from read_cases import QUERY, query_routes

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
CASES = ("wall", "courtyard", "shared-columns", "cylinder", "column-grid", "column-grid-plain")


def produce(tag, folder):
    from formats import igz
    from scripts.formo_workbench import Document, checked_views_home
    from scripts.workbench_model_api import execute

    camera = {"target": [3.123456789012345, -2.0, 1.5], "distance": 35.24673, "yaw": 0.21,
              "pitch": 0.54, "fov_deg": 55.0, "perspective": True, "two_point": True,
              "roll_deg": 7.0, "frame_aspect": 16 / 9, "sensor": [23.6, 15.6]}
    home = checked_views_home({"layout": "four", "rows": [0.37, 0.57], "columns": 0.61, "panes": [
        {"locked": True, "camera": {**camera, "perspective": False}}, {"camera": camera}, None, None]})
    doc = Document()
    try:
        path = ROOT / "examples" / "model" / (tag.removesuffix("-plain") + ".json")
        made = execute(doc, {**json.loads(path.read_bytes()), "base": doc.revision}, allow_edit=True)
        assert made["ok"], made.get("error")
        if tag.endswith("-plain"):
            dst = folder / "original-plain.fm"
            if dst.exists():
                data = dst.read_bytes()
            else:
                igz.save_scene(doc.scene, dst, fmt="json")
                data = dst.read_bytes()
        else:
            data = doc.download(camera, home)
        # Fix random identifiers only. Keep the original workbench encodings,
        # field order, dimensions, transforms, complete geometry and curve ids.
        scene = json.loads(data)["scene"]
        ids = [scene["ifc_namespace"], *(g["uid"] for g in scene["groups"])]
        values = {v.encode(): f"{i:032x}".encode() for i, v in enumerate(ids, 1)}
        assert len(values) == len(ids)
        return re.sub(rb'(?<=")[a-f0-9]{32}(?=")', lambda m: values[m[0]], data)
    finally:
        doc.close()


def prepare(folder, example, old):
    folder.mkdir(exist_ok=True, parents=True)
    for tag in CASES:
        data = produce(tag, folder)
        file, reference = folder / (tag + ".fm"), folder / (tag + ".checked.fm")
        if file.exists():
            assert file.read_bytes() == data
        else:
            with file.open("xb") as stream:
                stream.write(data)
        encoded = subprocess.run([example, file, "--emit"], capture_output=True,
                                 check=True, timeout=60).stdout
        assert json.loads(encoded) == json.loads(data)
        if reference.exists():
            assert reference.read_bytes() == encoded
        else:
            with reference.open("xb") as stream:
                stream.write(encoded)
        result = dict(fixture=tag, sha256=sha256(data).hexdigest(), encoded=sha256(encoded).hexdigest(),
                      bytes=len(data), verified=True)
        if old:
            check = subprocess.run([old, "run", "--open", file], input=json.dumps(QUERY).encode(),
                                   capture_output=True, timeout=60)
            assert check.returncode != 0 and b"Unsupported" in check.stderr
            result.update(previous="unsupported_document", exit=check.returncode)
        print(json.dumps(result), flush=True)


def measure(folder, cli, example):
    for tag in CASES:
        path, reference = folder / (tag + ".fm"), folder / (tag + ".checked.fm")
        data, checked = path.read_bytes(), reference.read_bytes()
        decoded = json.loads(data)
        assert json.loads(checked) == decoded
        scene = decoded["scene"]
        expected = dict(objects=len(scene["groups"]), materials=len(scene.get("materials", [])),
                        first=scene["groups"][0]["uid"])
        stamps = dict(file_sha256=sha256(data).hexdigest(), reference_sha256=sha256(checked).hexdigest())
        out = subprocess.run([example, path, "--reference", reference], capture_output=True,
                             timeout=180, check=True)
        timings = list(map(json.loads, out.stdout.splitlines()))
        assert len(timings) == 2
        for row in timings:
            values = row["values"]
            assert values["exact_reference"] and values["bytes"] == len(data)
            assert values["encoded"] == len(checked) and all(r["stable"] for r in row["samples"])
            if row["case"].endswith("file_query"):
                assert (values["objects"], values["materials"]) == (expected["objects"], expected["materials"])
            print(json.dumps({**row, **stamps}, separators=(",", ":")), flush=True)

        query_routes(tag, path, cli, expected, **stamps)
        assert path.read_bytes() == data and reference.read_bytes() == checked


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("lab", type=Path)
    parser.add_argument("cli", type=Path)
    parser.add_argument("example", type=Path)
    parser.add_argument("--prepare", action="store_true")
    parser.add_argument("--previous", type=Path)
    args = parser.parse_args()
    if args.prepare:
        prepare(args.lab, args.example, args.previous)
    else:
        measure(args.lab, args.cli, args.example)


if __name__ == "__main__":
    main()
