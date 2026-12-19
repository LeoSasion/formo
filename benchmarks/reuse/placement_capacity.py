# SPDX-License-Identifier: GPL-3.0-or-later
"""Real guest budget probe. Supply a new local path for the initial model."""
import argparse
import json
import subprocess
from pathlib import Path

from agent import CLI, ENV, WASM, encode, recipe
from instances import TOOL


def call(options, body):
    p = subprocess.run([CLI, "run", *options], env=ENV, input=encode(body), capture_output=True, timeout=30)
    result = json.loads(p.stdout)
    assert p.returncode == (0 if result["ok"] else 1)
    return result


def probe(source):
    assert not source.exists(), "Choose a fresh output path"
    result = call(["--output", source], recipe([
        {"op": "cylinder", "segments": 768, "radius": 200, "height": 3000, "as": "p"},
        {"op": "make_component", "target": {"ref": "p"}},
    ], "apply"))
    uid, = result["events"][0]["changes"]["created"]
    options = ["--open", source, "--plugin", WASM, "--command", TOOL]
    before = source.read_bytes()
    proof = []

    def check(n, args, **label):
        r = call(options, {"action": "apply", "arguments": dict(source_id=uid, **args)})
        assert r["ok"] == (n <= (8192 if "grid" in label else 512))
        if r["ok"]:
            ids = r["events"][0]["changes"]["created"]
            assert len(set(ids)) == len(ids) == n == r["results"][0]["count"]
        else:
            assert not r.get("events") and not r.get("results")
            assert r["error"]["code"] in {"limit", "plugin_budget"}
        assert source.read_bytes() == before
        proof.append(dict(n=n, **label, ok=r["ok"], error=r.get("error")))

    for n in (1, 128, 256, 512, 1024, 2048, 4096, 5000, 8192):
        origins = [[i % 25 * 4000, i // 25 % 20 * 4000, i // 500 * 3000] for i in range(1, n + 1)]
        for coords in (origins, [[1.5 + x, -0.0037 + y, z + 2.1] for x, y, z in origins]):
            check(n, dict(origins_mm=coords, compact=True), fractional=coords is not origins)
    for n, counts in [(1, [1, 1, 1]), (512, [8, 8, 8]), (5000, [25, 20, 10]),
                      (8192, [32, 32, 8]), (8193, [8193, 1, 1])]:
        grid = dict(counts=counts, origin=[4000, 0, 0], spacing=[4000, -4000, 3000])
        check(n, dict(grid_mm=grid), grid=counts)
    return proof


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("source", type=Path)
    print(json.dumps(probe(parser.parse_args().source), indent=2))
