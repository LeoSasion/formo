# SPDX-License-Identifier: GPL-3.0-or-later
"""Existing snapshot checks. Report three scopes separately, never as speedups."""
from __future__ import annotations

import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess

from fm import CASES
from samples import sample

QUERY = {"action": "query", "version": 1, "steps": [{"op": "list", "limit": 1}, {"op": "materials"}]}


def describe(result):
    assert result["ok"], result.get("error")
    objects, materials = result["results"]
    return dict(objects=objects["total"], materials=materials["total"],
                first=objects["items"][0]["id"] if objects["items"] else None)


def query_routes(name, path, cli, expected, **metadata):
    from scripts.formo_workbench import Document
    from scripts import workbench_model_api

    def cold(_):
        proc = subprocess.run([cli, "run", "--open", path],
                              input=json.dumps(QUERY).encode(), capture_output=True, timeout=120, check=True)
        return json.loads(proc.stdout)

    def workbench(_):
        doc = Document(path)
        try:
            return doc, workbench_model_api.execute(doc, QUERY, allow_edit=False)
        except Exception:
            doc.close()
            raise

    def verify_live(pair):
        doc, reply = pair
        try:
            return describe(reply)
        finally:
            doc.close()

    for route, run, check in [("cli", cold, describe), ("live", workbench, verify_live)]:
        result = sample(f"{name}.{route}", run, check, **metadata)
        assert result == expected, (name, route, result, expected)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("cases", type=Path)
    parser.add_argument("cli", type=Path)
    parser.add_argument("example", type=Path)
    parser.add_argument("--prefix", default="fm0")
    parser.add_argument("--verify-only", action="store_true")
    args = parser.parse_args()

    for name in CASES:
        path = args.cases / f"{args.prefix}-{name}.fm"
        data = path.read_bytes()
        scene = json.loads(data)["scene"]
        expected = dict(objects=len(scene["groups"]), materials=len(scene["materials"]),
                        first=scene["groups"][0]["uid"] if scene["groups"] else None)

        kw = {"count": 1} if args.verify_only else {}
        query_routes(name, path, args.cli, expected, **kw, file_sha256=sha256(data).hexdigest())
        if not args.verify_only:
            out = subprocess.run([args.example, path], capture_output=True, timeout=180, check=True)
            for line in out.stdout.splitlines():
                obj = json.loads(line)
                values = obj["values"]
                assert values["exact"] and values["bytes"] == len(data)
                if obj["case"].endswith("file_query"):
                    assert (values["objects"], values["materials"]) == (expected["objects"], expected["materials"])
                print(line.decode("utf8"), flush=True)
        assert path.read_bytes() == data


if __name__ == "__main__":
    main()
