"""Run a serial desktop/Web baseline on generated scene-scale IGZ models."""

import argparse
import csv
from hashlib import file_digest
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

from scene_scale_fixture import CASES, write_fixture


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]


def fingerprint(path):
    with path.open("rb") as source:
        return file_digest(source, "sha256").hexdigest()


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def serve(args):
    # Run the listener outside the client scorer. Each trial gets a fresh
    # document and an independently terminable server process.
    from measure_group_moves import load_server

    server = load_server(args.server_source)
    core_hash = server._native.require().SOURCE_HASH
    if args.expect_core_source_hash and core_hash != args.expect_core_source_hash:
        raise ValueError(f"Unexpected formo_core SOURCE_HASH: {core_hash}")
    write_json(args.ready.with_name("server-build.json"), {"formo_core_source_hash": core_hash})
    server.DEMO = args.fixture.resolve()
    original = server.WorkbenchHandler._bytes

    def capture(self, code, mime, body, **headers):
        if self.path.startswith("/api/"):
            evidence = {
                "method": self.command,
                "route": self.path.split("?", 1)[0],
                "status": int(code),
                "request_bytes": int(self.headers.get("Content-Length", 0)),
                "response_bytes": len(body),
            }
            with args.wire.open("a", encoding="utf-8") as out:
                out.write(json.dumps(evidence) + "\n")
        return original(self, code, mime, body, **headers)

    server.WorkbenchHandler._bytes = capture
    with server.WorkbenchServer(0, args.web_dir) as listener:
        ready = args.ready.with_suffix(".tmp")
        ready.write_text(listener.origin, encoding="ascii")
        ready.replace(args.ready)
        listener.serve_forever()


def wait_ready(process, marker, seconds):
    deadline = time.monotonic() + seconds
    while not marker.is_file() and process.poll() is None and time.monotonic() < deadline:
        time.sleep(0.05)
    if not marker.is_file():
        raise RuntimeError(f"Process failed to publish {marker.name}.")
    return marker.read_text(encoding="ascii").strip()


def stop(process, *, tree=False):
    if process is not None and process.poll() is None:
        if tree and os.name == "nt":
            subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                           capture_output=True, timeout=12, check=False)
        if process.poll() is None:
            process.terminate()
        try:
            process.wait(5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def desktop_result(path):
    rows = path.read_text(encoding="utf-8", errors="replace").splitlines()
    line = next((row.removeprefix("FORMO_TRACE_RESULT ") for row in rows
                 if row.startswith("FORMO_TRACE_RESULT ")), None)
    if line is None:
        raise RuntimeError("Desktop did not publish a trace result.")
    return {"result": json.loads(line)}


def memory_peaks(path):
    if not path.exists():
        return None
    partitions = {}
    with path.open(newline="", encoding="utf-8") as log:
        for row in csv.DictReader(log):
            sample = partitions.setdefault(row["phase"] or "startup", {
                "samples": 0, "working_set_bytes": None, "dedicated_vram_bytes": None,
                "gpu_luid": row["gpu_luid"], "gpu_scope": row["gpu_scope"],
            })
            sample["samples"] += 1
            for name in ("working_set_bytes", "dedicated_vram_bytes"):
                if row[name]:
                    sample[name] = max(sample[name] or 0, int(row[name]))
    return partitions


def check_gpu_timestamps(timing, pointer_inputs):
    if not isinstance(timing, dict) or timing.get("supported") is not True:
        raise RuntimeError("WebGPU render-pass timestamps are unavailable.")
    if timing.get("readbackError"):
        raise RuntimeError(f"WebGPU timestamp readback failed: {timing['readbackError']}")
    samples = timing.get("samples")
    if not isinstance(samples, list):
        raise ValueError("WebGPU timestamp samples are missing or malformed.")
    durations = []
    for sample in samples:
        if not isinstance(sample, dict):
            raise ValueError("Malformed WebGPU timestamp sample.")
        if sample.get("phase") != "hover" or sample.get("pass") != "egui_render":
            continue
        duration = sample.get("ms")
        if type(duration) not in (int, float) or not 0 <= duration < float("inf"):
            raise ValueError("Invalid WebGPU hover-pass duration.")
        durations.append(duration)
    if len(durations) < pointer_inputs:
        raise RuntimeError(f"Expected at least {pointer_inputs} hover egui_render GPU timestamps, "
                           f"got {len(durations)}.")
    if not any(durations):
        raise RuntimeError("All WebGPU hover egui_render durations were zero.")


def client(args, kind, directory, server_url, driver, result):
    client_log = directory / "client.log"
    launch = os.environ.copy()
    launch.update(FORMO_WORKBENCH_URL=server_url,
                  FORMO_WORKBENCH_DATA_DIR=str(directory / "projects"))
    if args.adapter:
        launch["FORMO_TRACE_NATIVE_ADAPTER"] = args.adapter
    launch.pop("FORMO_PROBE_DISABLE_GPU_SHARED_FACES", None)
    if getattr(args, "disable_gpu_shared_faces", False):
        launch["FORMO_PROBE_DISABLE_GPU_SHARED_FACES"] = "1"
    web_trace = directory / "browser.json"
    browser_pid = directory / "browser.pid"
    gpu_pids = directory / "gpu-pids.json"
    if kind == "web":
        # These probes serve different purposes. GPU timestamps, when asked
        # for, belong to an independent run from the default CPU samples.
        for flag in ("FORMO_TRACE_FIRST_PAINT", "FORMO_TRACE_FIRST_UPLOAD",
                     "FORMO_TRACE_RESOURCE_TIMELINE", "FORMO_TRACE_DOCUMENT_OPEN",
                     "FORMO_TRACE_SCHEDULING_DIR", "FORMO_FIRST_PAINT_SCREENSHOT"):
            launch.pop(flag, None)
        launch.update(FORMO_BROWSER_PID_FILE=str(browser_pid), FORMO_GPU_PID_FILE=str(gpu_pids),
                      FORMO_TRACE_RESOURCE_ENDS="1", FORMO_TRACE_WAIT_TIMEOUT=str(1000 * args.timeout),
                      FORMO_TRACE_GPU_TIMESTAMPS="1" if args.web_gpu_timestamps else "0")
        command = ["node", str(driver), server_url, str(web_trace)]
        cwd = ROOT
    else:
        command = [str(args.native)]
        cwd = args.native.parent
    shell = sampler = None
    started = time.monotonic()
    with client_log.open("w", encoding="utf-8") as log:
        try:
            shell = subprocess.Popen(command, cwd=cwd, env=launch, stdout=log, stderr=subprocess.STDOUT)
            if os.name == "nt" and not args.no_memory_sampler:
                pid = int(wait_ready(shell, browser_pid, 25)) if kind == "web" else shell.pid
                profiler = [sys.executable, str(HERE / "trace_resources.py"), "--pid", str(pid),
                            "--markers", str(client_log), "--output", str(directory / "resources.csv")]
                profiler.extend(["--gpu-pids-file", str(gpu_pids)] if kind == "web" else ["--gpu-root-only"])
                with (directory / "sampler.log").open("w", encoding="utf-8") as sampler_log:
                    sampler = subprocess.Popen(profiler, cwd=ROOT, env=launch, stdout=sampler_log,
                                               stderr=subprocess.STDOUT)
            code = shell.wait(max(1, args.timeout + 15 - (time.monotonic() - started)))
            if code:
                raise RuntimeError(f"{kind} exited with code {code}. See {client_log.name}.")
            result["client_trace"] = json.loads(web_trace.read_bytes()) if kind == "web" else desktop_result(client_log)
        finally:
            stop(shell, tree=True)
            if sampler is not None:
                try:
                    sampler.wait(3)
                except subprocess.TimeoutExpired:
                    stop(sampler)
    result["wall_ms_process"] = (time.monotonic() - started) * 1000


def browser_driver(output):
    driver = output / "web-driver"
    driver.mkdir()
    for source in ("web_gpu_times.js", "web_first_paint.js", "web_mapped_upload.js", "memory_webgpu.js"):
        shutil.copyfile(HERE / source, driver / source)
    old = 'timeout: 100000, polling: 800'
    script = (HERE / "run_web.cjs").read_text(encoding="utf-8")
    if script.count(old) != 1:
        raise ValueError("Expected the common browser trace deadline.")
    script = script.replace(old, 'timeout: Number(process.env.FORMO_TRACE_WAIT_TIMEOUT), polling: 800')
    timing = "        const data = await page.evaluate(async resourceEnds => {"
    if script.count(timing) != 1:
        raise ValueError("Expected the common browser trace collection.")
    script = script.replace(timing, """        if (process.env.FORMO_TRACE_GPU_TIMESTAMPS === "1") {
            await page.waitForTimeout(300);
        }
""" + timing)
    # Browser module resolution is allowed to use either the explicit
    # Playwright path or the repository Node dependency configuration.
    script = script.replace('require(process.env.FORMO_PLAYWRIGHT_MODULE || "playwright")',
                            'require(process.env.FORMO_PLAYWRIGHT_MODULE || require.resolve("playwright", {paths: [process.cwd()]}))')
    path = driver / "run_web.cjs"
    path.write_text(script, encoding="utf-8")
    return path


def check_trace(result, fixture, *, require_gpu_timestamps=False):
    data = result["client_trace"]["result"]
    if data.get("error"):
        raise RuntimeError(f"The workbench reported: {data['error']}")
    expected = [fixture["root_objects"], fixture["expected_triangles"], fixture["expected_edges"]]
    groups, instances, triangles, edges = data["geometry"]
    if [groups, triangles, edges] != expected or data["objects"] != fixture["root_objects"]:
        raise ValueError(f"Authoritative loaded counts disagree with the fixture: "
                         f"objects={data['objects']}, groups/triangles/edges={(groups, triangles, edges)}, "
                         f"expected={expected}.")
    if fixture["case"] == "shared" and instances != fixture["root_objects"]:
        raise ValueError(f"Expected every root to be a shared-object placement, got {instances}.")
    if data["commands"]:
        raise ValueError("Baseline hover unexpectedly sent modeling commands.")
    hover = data["hover"]
    if hover["pointer_inputs"] != 120 or hover["constructor_ms"] is None or hover["face_query_ms"] is None:
        raise ValueError("Real hover did not traverse measured Workbench picking paths.")
    wire = result["wire"]
    opened = [row for row in wire if row["method"] == "POST" and row["route"] == "/api/session"]
    if len(opened) != 1 or opened[0]["status"] != 201:
        raise RuntimeError("Expected one successful session open.")
    if any(row["route"].endswith("/command") for row in wire):
        raise RuntimeError("Baseline hover unexpectedly reached the editing endpoint.")
    result["wire_session_response_bytes"] = opened[0]["response_bytes"]
    if require_gpu_timestamps:
        check_gpu_timestamps(result.get("gpu_frame_timestamps"), hover["pointer_inputs"])


def trial(args, kind, directory, model, fixture, driver):
    directory.mkdir()
    result = {"client": kind, "fixture": fixture}
    ready = directory / "ready.txt"
    wire = directory / "server-wire.jsonl"
    command = [sys.executable, str(Path(__file__).resolve()), "serve", "--fixture", str(model),
               "--wire", str(wire), "--ready", str(ready)]
    if args.web_dir is not None:
        command.extend(["--web-dir", str(args.web_dir)])
    if args.server_source is not None:
        command.extend(["--server-source", str(args.server_source)])
    if args.expect_core_source_hash:
        command.extend(["--expect-core-source-hash", args.expect_core_source_hash])
    process = None
    with (directory / "server.log").open("w", encoding="utf-8") as log:
        try:
            process = subprocess.Popen(command, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT)
            url = wait_ready(process, ready, 25)
            client(args, kind, directory, url, driver, result)
        except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
            result["status"] = "not-completed"
            result["error"] = str(error)
        finally:
            stop(process)
    result["wire"] = [json.loads(row) for row in wire.read_text(encoding="utf-8").splitlines()] if wire.exists() else []
    server_build = directory / "server-build.json"
    if server_build.is_file():
        result["server_build"] = json.loads(server_build.read_bytes())
    result["client_process_peaks_by_phase"] = memory_peaks(directory / "resources.csv")
    if kind == "web":
        result["gpu_frame_timestamps"] = result.get("client_trace", {}).get("gputime")
    if "status" not in result:
        try:
            check_trace(result, fixture, require_gpu_timestamps=kind == "web" and args.web_gpu_timestamps)
            result["status"] = "ok"
        except (RuntimeError, ValueError) as error:
            result.update(status="not-completed", error=str(error))
    write_json(directory / "result.json", result)
    print(kind, fixture["case"], fixture["scale"], result["status"], result.get("error", ""), flush=True)
    return result["status"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="mode", required=True)
    server = commands.add_parser("serve", help=argparse.SUPPRESS)
    server.add_argument("--fixture", required=True, type=Path)
    server.add_argument("--web-dir", type=Path)
    server.add_argument("--server-source", type=Path)
    server.add_argument("--expect-core-source-hash")
    server.add_argument("--ready", required=True, type=Path)
    server.add_argument("--wire", required=True, type=Path)
    run = commands.add_parser("run", help="Generate fixtures and run clients one at a time.")
    run.add_argument("--native", type=Path)
    run.add_argument("--web-dir", type=Path)
    run.add_argument("--server-source", type=Path)
    run.add_argument("--expect-core-source-hash")
    run.add_argument("--client", choices=("desktop", "web", "both"), default="both")
    run.add_argument("--cases", nargs="+", choices=CASES, default=list(CASES))
    run.add_argument("--counts", nargs="+", type=int, default=[1000, 10000])
    run.add_argument("--timeout", default=150, type=int)
    run.add_argument("--repetitions", default=1, type=int)
    run.add_argument("--adapter")
    run.add_argument("--no-memory-sampler", action="store_true")
    run.add_argument("--web-gpu-timestamps", action="store_true")
    run.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    if args.mode == "serve":
        serve(args)
        return 0
    clients = ("desktop", "web") if args.client == "both" else (args.client,)
    if args.web_gpu_timestamps and "web" not in clients:
        parser.error("--web-gpu-timestamps requires a Web client.")
    for attribute in ("native", "web_dir", "server_source"):
        value = getattr(args, attribute)
        if value is not None:
            setattr(args, attribute, value.resolve(strict=True))
    if ("desktop" in clients and args.native is None) or ("web" in clients and args.web_dir is None):
        parser.error("Provide the matching staged --native and/or --web-dir.")
    if (args.timeout < 10 or args.repetitions < 1 or not all(1 <= n <= 100_000 for n in args.counts)
            or len(set(args.counts)) != len(args.counts) or len(set(args.cases)) != len(args.cases)):
        parser.error("Use positive repetitions, at least a 10-second deadline, and distinct counts/cases.")
    output = args.output.resolve()
    output.mkdir(parents=True)
    driver = browser_driver(output) if "web" in clients else None
    assets = {"server_sha256": fingerprint(args.server_source or ROOT / "scripts" / "formo_workbench.py")}
    if "desktop" in clients:
        assets["native_sha256"] = fingerprint(args.native)
    if "web" in clients:
        for name in ("index.html", "formo_workbench.js", "formo_workbench_bg.wasm"):
            assets[name + "_sha256"] = fingerprint(args.web_dir / name)
    write_json(output / "manifest.json", {
        "assets": assets, "clients": clients, "counts": args.counts, "cases": args.cases,
        "repetitions": args.repetitions, "timeout_seconds": args.timeout,
        "expected_formo_core_source_hash": args.expect_core_source_hash,
        "web_gpu_timestamps_requested": args.web_gpu_timestamps,
        "gpu_timestamp_scope": "Required browser hover egui_render passes, separate from CPU samples.",
        "cache_hit_scope": "Same CPU Geometry snapshot already prepared by the viewport, per measured prepare.",
        "upload_scope": "Tracked DrawBuffer creation and changed-range writes only, not instance uniforms/textures.",
    })
    failed = False
    for count in sorted(args.counts):
        for name in args.cases:
            model = output / f"{name}-{count}.igz"
            fixture = write_fixture(name, count, model)
            for run_index in range(1, args.repetitions + 1):
                for kind in clients:
                    directory = output / f"{name}-{count}-{run_index:02d}-{kind}"
                    failed |= trial(args, kind, directory, model, fixture, driver) != "ok"
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
