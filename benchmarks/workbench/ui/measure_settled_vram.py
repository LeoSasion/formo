"""Sample the real WebGPU process while an unchanged model is held for 18 seconds."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

from measure_group_moves import load_frozen_core, load_server, serving
from win_gpu import GpuUsage, dxgi_adapters


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def watch(process, pid_file, adapters):
    samples = []
    while process.poll() is None:
        start = time.monotonic()
        try:
            pids = json.loads(pid_file.read_bytes())
        except (FileNotFoundError, PermissionError, json.JSONDecodeError):
            # The browser writes this file after CDP identifies the GPU child.
            pids = []
        if len(pids) == 1:
            local = {}
            active = []
            timestamp = time.time_ns() / 1e6
            for adapter in adapters:
                _, used = adapter.sample(pids)
                luid = str(adapter.adapter.luid)
                if used is not None:
                    local[luid] = used
                if any(adapter.previous.values()):
                    active.append(luid)
            samples.append({"unix_ms": timestamp, "duration_ms": (time.monotonic() - start) * 1000,
                            "pid": pids[0], "local_bytes": local, "active_luids": active})
        time.sleep(max(0, 0.2 - (time.monotonic() - start)))
    return samples


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--web-dir", type=Path, required=True)
    cli.add_argument("--server-source", type=Path, required=True)
    cli.add_argument("--frozen-core", type=Path, required=True)
    cli.add_argument("--version", required=True)
    cli.add_argument("--output", type=Path, required=True)
    args = cli.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    load_frozen_core(args.frozen_core)
    adapters = [GpuUsage(str(a.luid)) for a in dxgi_adapters() if not a.flags & 2]
    try:
        if not adapters or any(a.adapter is None for a in adapters):
            raise RuntimeError("Could not open all enumerated hardware adapters")
        server = load_server(args.server_source)
        wire = []
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            pid_path, web_result = folder / "gpu.json", folder / "web.json"
            os.environ["FORMO_WORKBENCH_DATA_DIR"] = str(folder / "projects")
            env = dict(os.environ, FORMO_GPU_PID_FILE=str(pid_path), FORMO_TRACE_RESOURCE_TIMELINE="1")
            with serving(server, server.DEMO, args.web_dir.resolve(), wire) as endpoint:
                cmd = ["node", str(Path(__file__).with_name("run_web.cjs")), endpoint, str(web_result)]
                with (folder / "web.log").open("w", encoding="utf8") as log:
                    with subprocess.Popen(cmd, env=env, stdout=log, stderr=subprocess.STDOUT) as browser:
                        samples = watch(browser, pid_path, adapters)
            output = (folder / "web.log").read_text(encoding="utf8", errors="replace")
            if browser.returncode or not web_result.exists():
                raise RuntimeError(output[-1500:])
            trace = json.loads(web_result.read_bytes())
        commits = [r for r in trace["result"]["results"] if "submitted_commands" in r]
        if len(commits) != 1 or commits[0]["submitted_commands"] != ["move"] or commits[0]["error"]:
            raise RuntimeError(f"Move confirmation failed: {commits}")
        pid, = [p["id"] for p in trace["processes"] if p["type"] == "GPU"]
        observed = {s["pid"] for s in samples}
        if observed != {pid}:
            raise RuntimeError(f"GPU process mismatch: sampled {sorted(observed)}, final CDP PID {pid}")
        if not trace.get("resources"):
            raise RuntimeError("Browser did not record the requested resource ledger")
        result = {"version": args.version, "samples": samples, "trace": trace,
                  "wire": wire, "markers": [s for s in output.splitlines() if s.startswith("FORMO_TRACE_PHASE")],
                  "sha256": {"wasm": digest(args.web_dir / "formo_workbench_bg.wasm"),
                             "handler": digest(args.server_source), "fixture": digest(server.DEMO),
                             "orient": digest(args.frozen_core / "orient.py"),
                             "native": digest(args.frozen_core / "_native.py")}}
        args.output.write_text(json.dumps(result, separators=(",", ":")), encoding="utf8")
        print(args.version, len(samples), "samples,", trace["adapter"], flush=True)
    finally:
        for adapter in adapters:
            adapter.close()


if __name__ == "__main__":
    main()
