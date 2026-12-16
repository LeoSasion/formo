# SPDX-License-Identifier: GPL-3.0-or-later
"""Recipe plugins, optionally with an extension and a tool. Measure one host at a time."""
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess

from agent import CLI, DIMS, ENV, GUEST, WASM, encode, encode_sorted, report
from discovery import call
from samples import sample


def main():
    paths = [WASM, ENV["FORMO_INSPECTOR_WASM"], ENV["FORMO_LEVELS_WASM"]]
    if ENV.get("FORMO_AUDIT_ALL_PLUGINS") == "1":
        paths.extend([ENV["FORMO_SOLIDS_WASM"], ENV["FORMO_WALL_TOOL_WASM"]])
    flags = [part for path in paths for part in ("--plugin", path)]
    packet = call(GUEST, {"action": "preview", "arguments": DIMS})
    data = {Path(f).name: {"bytes": Path(f).stat().st_size, "sha256": sha256(Path(f).read_bytes()).hexdigest()}
            for f in paths}
    print(json.dumps({"modules": data, "cli": sha256(Path(CLI).read_bytes()).hexdigest()}), flush=True)

    def query(proc):
        proc.stdin.write(packet)
        proc.stdin.flush()
        return json.loads(proc.stdout.readline())["result"]["structuredContent"]

    def check(reply):
        assert reply["ok"] and not reply["events"]
        assert reply["results"][-1]["geometry"]["faces"] == 6
        return {"digest": sha256(encode_sorted(reply["results"])).hexdigest()}

    def open_host():
        return subprocess.Popen([CLI, "mcp", *flags], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=ENV)

    def close(proc):
        proc.stdin.close()
        assert proc.wait(timeout=20) == 0
        proc.stdout.close()

    def first(_):
        proc = open_host()
        return query(proc), proc

    def verify_first(pair):
        reply, proc = pair
        try:
            report(proc, "mcp", "first")
            return check(reply)
        finally:
            close(proc)

    def schema(_):
        return json.loads(subprocess.check_output([CLI, "schema", *flags, "--command", GUEST], env=ENV))

    def verify_schema(description):
        assert description["name"] == GUEST
        return {"digest": sha256(encode_sorted(description)).hexdigest()}

    label = os.environ["FORMO_AUDIT_LABEL"]
    a = sample("mcp.first", first, verify_first, version=label)
    proc = open_host()
    try:
        b = sample("mcp.warm", lambda _: query(proc), check, version=label)
    finally:
        close(proc)
    assert a == b and "error" not in a
    assert "error" not in sample("schema.wall", schema, verify_schema, version=label)


if __name__ == "__main__":
    main()
