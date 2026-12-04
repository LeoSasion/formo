"""Drive the --group-moves diagnostic through the desktop and Web workbenches."""
import argparse
from contextlib import contextmanager, nullcontext
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import types

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from modeling_http import ROOT, fixture, load_frozen_core


def load_server(source):
    if source is None:
        from scripts import formo_workbench as server
    else:
        server = types.ModuleType("workbench_server_under_test")
        server.__file__ = str(ROOT / "scripts/formo_workbench.py")
        exec(compile(source.read_bytes(), server.__file__, "exec"), server.__dict__)
    server._native.require()
    return server


@contextmanager
def serving(server, demo, web, responses):
    old_demo = server.DEMO
    server.DEMO = demo
    original = server.WorkbenchHandler._bytes

    def capture(self, code, mime, body, **headers):
        if "/api/" in self.path:
            responses.append({"method": self.command, "route": self.path.split("?")[0],
                              "status": int(code), "request_bytes": int(self.headers.get("Content-Length", 0)),
                              "response_bytes": len(body), "sync": self.headers.get("X-Formo-Sync"),
                              "translation": headers.get("X_Formo_Translation")})
        return original(self, code, mime, body, **headers)

    server.WorkbenchHandler._bytes = capture
    try:
        timing = nullcontext()
        if os.environ.get("FORMO_FIRST_PAINT_SERVER_TIMING") == "1":
            from first_paint_server import time_commands
            timing = time_commands(server, responses)
        with timing, server.WorkbenchServer(0, web) as listener:
            thread = threading.Thread(target=listener.serve_forever)
            thread.start()
            try:
                yield listener.origin
            finally:
                listener.shutdown()
                thread.join()
    finally:
        server.WorkbenchHandler._bytes = original
        server.DEMO = old_demo


def run_client(client, endpoint, native, directory, client_environment):
    env = client_environment.copy()
    env.update(FORMO_WORKBENCH_URL=endpoint, FORMO_WORKBENCH_DATA_DIR=str(directory / "projects"))
    if client == "desktop":
        with (directory / "native.log").open("w", encoding="utf8") as log:
            process = subprocess.run([str(native)], cwd=native.parent, env=env, stdout=log,
                                     stderr=subprocess.STDOUT, timeout=150)
        lines = (directory / "native.log").read_text(encoding="utf8", errors="replace").splitlines()
        if process.returncode or not any(s.startswith("FORMO_TRACE_RESULT ") for s in lines):
            raise RuntimeError(f"Native client exited with {process.returncode}: " + "\n".join(lines[-10:]))
        return json.loads(next(s.removeprefix("FORMO_TRACE_RESULT ") for s in lines if s.startswith("FORMO_TRACE_RESULT ")))
    file = directory / "web.json"
    subprocess.run(["node", str(HERE / "run_web.cjs"), endpoint, str(file)],
                   env=env, check=True, timeout=150)
    trace = json.loads(file.read_bytes())
    result = {**trace["result"], "browser_adapter": trace["adapter"]}
    if "first_paint" in trace:
        result["first_paint"] = trace["first_paint"]
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native", required=True, type=Path)
    parser.add_argument("--web-dir", required=True, type=Path)
    parser.add_argument("--server-source", type=Path)
    parser.add_argument("--frozen-core", type=Path, help="Directory containing this version's _native.py and orient.py")
    parser.add_argument("--client", choices=["desktop", "web", "both"], default="both")
    gestures = parser.add_mutually_exclusive_group()
    gestures.add_argument("--group-release", action="store_true", help="Validate the eight extra pointer-driven 68-group releases")
    gestures.add_argument("--single-release", action="store_true", help="Validate eight single-group pointer releases after the first loaded paint")
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    client_environment = os.environ.copy()
    if args.frozen_core:
        load_frozen_core(args.frozen_core)
    server = load_server(args.server_source)
    server_source = args.server_source or ROOT / "scripts/formo_workbench.py"
    server_hash = hashlib.sha256(server_source.read_bytes()).hexdigest()
    arithmetic_dir = args.frozen_core or ROOT / "core"
    arithmetic_hashes = {name: hashlib.sha256((arithmetic_dir / name).read_bytes()).hexdigest()
                         for name in ("_native.py", "orient.py")}
    results = []
    clients = ("desktop", "web") if args.client == "both" else (args.client,)
    for client in clients:
        for copies in ((64,) if args.single_release else (0, 64)):
            with tempfile.TemporaryDirectory() as tmp:
                directory = Path(tmp)
                data = fixture(copies)
                demo = directory / "Pavilion.igz"
                demo.write_bytes(data)
                responses = []
                with serving(server, demo, args.web_dir.resolve(), responses) as endpoint:
                    result = run_client(client, endpoint, args.native.resolve(), directory, client_environment)
                count = 8 if args.single_release else 24 if args.group_release and copies else 16
                assert result["error"] is None and result["commands"] == ["move"] * count, result
                expected = [1] * count if args.single_release else [1] * 8 + [68] * (count-8) if copies else [3] * 16
                assert result["target_counts"] == expected
                commands = [r for r in responses if r["route"].endswith("/command")]
                assert len(commands) == count and all(r["status"] == 200 for r in commands), commands
                for stage in ("transport", "snapshot_decode", "ui_receive_apply", "submit_to_ui_ready"):
                    assert len([r for r in result["timings"] if r["stage"] == stage and r["sample"] > 0]) == count, stage
                if args.single_release or count == 24:
                    for stage in ("release_to_ui_ready", "pointer_command"):
                        assert [r["sample"] for r in result["timings"] if r["stage"] == stage] == list(range(count-7, count+1)), stage
                results.append({"client": client, "groups": copies + 4, "server_sha256": server_hash,
                                "core_sha256": arithmetic_hashes,
                                "fixture_sha256": hashlib.sha256(data).hexdigest(),
                                "wire": responses, **result})
                print(client, copies + 4, "groups verified", flush=True)
    args.output.write_text(json.dumps(results, indent=2) + "\n", encoding="utf8")


if __name__ == "__main__":
    main()
