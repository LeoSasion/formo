# SPDX-License-Identifier: GPL-3.0-or-later
"""Whole local calls and bound calls for the same explicitly registered guests."""
from __future__ import annotations

import argparse
import json
import os
import subprocess

from agent import CLI, ENV, WASM, DIMS, GUEST, encode, normalize, pipe, recipe, report, server
from instances import digest
from samples import sample


def exercise(name, extra, env=None):
    with pipe(True, env, extra_plugins=extra) as (call, proc):
        rev = call(recipe())["revision"]

        def checked(answer):
            nonlocal rev
            result = normalize(answer)
            changes = answer["events"][0]["changes"]
            undo = call(recipe(action="undo", base=answer["revision"]))
            assert undo["ok"] and undo["events"][0]["changes"]["removed"] == changes["created"]
            rev = undo["revision"]
            return result

        sample(name + ".wall", lambda _: call({"action": "apply", "arguments": DIMS, "base": rev}, GUEST),
               checked)
        if extra:
            inspect_all(name, call, rev)
        report(proc, "host", name)


def inspect_all(name, call, rev):
    # Exactly one component definition and 32 instances, including the owner.
    count = 32
    target = {"ref": "a"}
    steps = [{"op": "rectangle", "as": "a", "name": "墙", "size": [4000, 200]},
             {"op": "extrude", "target": target, "height": 3000},
             {"op": "make_component", "target": target}]
    steps.extend({"op": "instance", "target": target, "origin": [0, i * 1000, 0]} for i in range(1, count))
    created = call(recipe(steps, "apply", rev))
    ids = created["events"][0]["changes"]["created"]
    assert created["ok"] and len(ids) == count and len(set(ids)) == count
    rev = created["revision"]

    direct = {
        "solids": [{"op": op, "target": {"id": i}} for i in ids for op in ("measure", "inspect")],
        "gaps": [{"op": "clearance", "a": {"id": ids[0]}, "b": {"id": i}} for i in ids[1:]],
    }
    guest = {"solids": {"ids": ids, "include_bounds": True}, "gaps": {"reference": ids[0], "others": ids[1:]}}
    for op in ("solids", "gaps"):
        body = recipe(direct[op])
        request = {"action": "query", "arguments": guest[op]}
        expected = call(body)
        assert expected["ok"] and expected["revision"] == rev and not expected["events"]
        rows = expected["results"]
        if op == "solids":
            assert [r["id"] for r in rows[::2]] == ids == [r["id"] for r in rows[1::2]]
            assert all(r["topology"]["watertight"] and
                       abs(r["topology"]["volume_m3"] - 2.4) < 1e-5 for r in rows[1::2])
            assert all(r["geometry"]["faces"] == 6 for r in rows[::2])
        else:
            assert all(r["a"] == ids[0] and r["b"] == uid and abs(r["gap_m"] - (i - 0.2)) < 1e-5
                       for i, (r, uid) in enumerate(zip(rows, ids[1:], strict=True), 1))

        def verified(answer):
            assert answer == expected
            return {"digest": digest(answer["results"], ids), "results": len(rows)}

        sample(f"{name}.{op}.direct", lambda _: call(body), verified)
        sample(f"{name}.{op}.guest", lambda _: call(request, "formo.inspect." + op), verified)
    assert call(recipe())["revision"] == rev
    undo = call(recipe(action="undo", base=rev))
    assert undo["ok"] and undo["events"][0]["changes"]["removed"] == ids


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--both", action="store_true")
    args = parser.parse_args()
    extra = [os.environ["FORMO_INSPECTOR_WASM"]] if args.both else []
    flags = [CLI, "run", "--plugin", WASM, "--command", GUEST]
    for path in extra:
        flags += ["--plugin", path]
    body = encode({"action": "apply", "arguments": DIMS})

    def cold(_):
        return json.loads(subprocess.run(flags, env=ENV, input=body, capture_output=True,
                                         check=True, timeout=30).stdout)

    sample("cold.wall", cold, normalize)
    exercise("mcp", extra)
    with server() as (_, pid, env):
        exercise("bound", extra, env)
        report(pid, "service", "bound")


if __name__ == "__main__":
    main()
