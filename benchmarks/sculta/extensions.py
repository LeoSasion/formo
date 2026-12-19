# SPDX-License-Identifier: GPL-3.0-or-later
"""Other Sculta entry points. Only generated STEP data and a private loopback process."""
import argparse
from hashlib import sha256
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import socket
import subprocess

from clients import sample, script, process_memory


def extension(binary, folder, *args, stdin=None):
    reply = subprocess.run([binary, *args, "--json"], cwd=folder, capture_output=True,
                           input=stdin, timeout=180)
    if not reply.stdout:
        return {"exit": reply.returncode, "diagnostic": reply.stderr.decode("utf8", "replace").strip()[:256]}
    return {"exit": reply.returncode, **json.loads(reply.stdout)}


def run_http(binary, folder):
    with socket.socket() as reservation:
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]

    def call(code):
        conn = HTTPConnection("127.0.0.1", port, timeout=60)
        try:
            conn.request("POST", "/v1/eval", json.dumps({"code": code, "strict": True}).encode(),
                         {"Content-Type": "application/json"})
            response = conn.getresponse()
            return response.status, json.loads(response.read())
        finally:
            conn.close()

    def check(result):
        status, body = result
        parts = body.get("parts", {})
        return {"status": status, "ok": body["ok"], "parts": len(parts),
                "exact_geometry": all(p["watertight"] and p["faces"] == 6
                                      and abs(p["volume"] - 2.4) < 1e-12 for p in parts.values()),
                "error": body.get("error")}

    with subprocess.Popen([binary, "--bind", f"127.0.0.1:{port}", "--workers", "1"],
                          cwd=folder, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                          stderr=subprocess.PIPE, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)) as proc:
        try:
            assert b"listening on http://127.0.0.1:" in proc.stderr.readline()
            for n in (1, 32, 128):
                code = script(n)
                r = sample(f"http.eval.{n}", lambda _: call(code), check)
                assert r["status"] == 200 and r["parts"] == n and r["exact_geometry"]
            code = script(128) + "bad = box(-1, 1, 1)\n"
            r = sample("http.reject", lambda _: call(code), check)
            assert r["status"] == 422 and not r["ok"]
            print(json.dumps({"process": "sculta-server", "after": process_memory(proc)}))
        finally:
            if proc.poll() is None:
                proc.terminate()
            proc.wait(timeout=15)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("release", type=Path)
    p.add_argument("step", type=Path)
    args = p.parse_args()
    folder = args.step.resolve()
    suffix = ".exe" if os.name == "nt" else ""

    def executable(name):
        return args.release.resolve() / ("sculta-" + name + suffix)

    run_http(executable("server"), folder)
    for n in ("0.002", "0.00005"):
        code = f"wall = box(0.04, {n}, 0.03)\n".encode()
        sample("print.wall_" + n,
               lambda _: extension(executable("print"), folder, "check", "-", "--unit", "m",
                                   "--detail", "summary", stdin=code), lambda x: x)
    steps = sorted(folder.glob("*.step"))
    assert steps
    for path in steps:
        for mode in ("inspect-step", "import-step"):
            sample(f"{mode}.{path.stem}",
                   lambda _: extension(executable("cad"), folder, mode, path.name), lambda x: x,
                   sha256=sha256(path.read_bytes()).hexdigest())


if __name__ == "__main__":
    main()
