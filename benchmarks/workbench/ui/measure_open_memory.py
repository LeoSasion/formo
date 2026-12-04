"""Sample Windows/Chromium memory when opening the frozen 68-group model."""
import argparse
from contextlib import ExitStack
import ctypes as C
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time
from unittest.mock import patch

from measure_group_moves import ROOT, fixture, load_frozen_core, load_server, serving
from memory_attribution import adapter_usage
from win_gpu import GpuUsage, dxgi_adapters
from win_tree import MemoryCounters, kernel, psapi

FIXTURE_SHA256 = "5f82273059307b6cbb415dcc52b1a754886ae4a6b95ff19948182d7fec7189e4"
HERE = Path(__file__).resolve().parent


class PrivateMemoryCounters(MemoryCounters):
    _fields_ = [("private_bytes", C.c_size_t)]


def memory(pid):
    handle = kernel.OpenProcess(0x0410, False, pid)
    if not handle:
        return None
    try:
        counters = PrivateMemoryCounters()
        counters.size = C.sizeof(counters)
        if psapi.GetProcessMemoryInfo(handle, C.byref(counters), counters.size):
            return {"working_set": counters.working, "private_bytes": counters.private_bytes,
                    "peak_working_set": counters.peak_working}
    finally:
        kernel.CloseHandle(handle)


def collect(process, pids, adapters):
    samples = []
    deadline = time.monotonic() + 44
    while process.poll() is None:
        start = time.monotonic()
        if start >= deadline:
            raise TimeoutError("Browser memory diagnostic did not finish")
        try:
            processes = json.loads(pids.read_bytes())
        except (OSError, json.JSONDecodeError):
            processes = []
        if processes:
            begin = time.time_ns() / 1e6
            rows = [{**row, "memory": memory(row["id"])} for row in processes]
            gpu_pids = [row["id"] for row in rows if row["type"] == "GPU" and row["memory"]]
            try:
                wddm = adapter_usage(adapters, gpu_pids)
            except RuntimeError:
                # A GPU process can disappear while Chromium is still starting.
                wddm = None
            samples.append({"unix_start": begin, "unix_end": time.time_ns() / 1e6,
                            "processes": rows, "wddm": wddm})
        time.sleep(max(0, 0.025 - (time.monotonic() - start)))
    return samples


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def capture(build, handler, out, frozen_core=None):
    out.mkdir(parents=True, exist_ok=False)
    if frozen_core:
        load_frozen_core(frozen_core)
    server = load_server(handler)
    demo = out / "scene.igz"
    demo.write_bytes(fixture(64))
    assert digest(demo) == FIXTURE_SHA256, "unexpected 68-group fixture"
    responses = []
    samples = []
    with ExitStack() as stack:
        adapters = []
        for desc in dxgi_adapters():
            if not desc.flags & 2:
                gpu = GpuUsage(str(desc.luid))
                stack.callback(gpu.close)
                if gpu.adapter is not None:
                    adapters.append(gpu)
        if not adapters:
            raise RuntimeError("No queryable dedicated GPU adapter")
        stack.enter_context(patch.dict(os.environ, FORMO_WORKBENCH_DATA_DIR=str(out / "projects")))
        origin = stack.enter_context(serving(server, demo, build, responses))
        log = stack.enter_context((out / "browser.log").open("w", encoding="utf8"))
        command = ["node", str(HERE / "web_open_memory.cjs"), origin, str(out)]
        proc = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT)
        try:
            samples = collect(proc, out / "processes.json", adapters)
        finally:
            if proc.poll() is None:
                # The script normally closes its own browser. On a hung diagnostic,
                # kill the dedicated Node child tree (no other browser or process).
                subprocess.run(["taskkill", "/PID", str(proc.pid), "/T", "/F"],
                               check=False, capture_output=True, timeout=8)
                proc.wait(timeout=8)
    if proc.returncode != 0:
        raise RuntimeError((out / "browser.log").read_text(encoding="utf8", errors="replace"))
    page = json.loads((out / "page.json").read_bytes())
    if len(responses) != 1:
        raise ValueError(f"Expected one session and a static model. Received: {responses!r}")
    session, = responses
    assert session["method"] == "POST" and session["route"] == "/api/session" and session["status"] == 201
    stages = page["stages"]
    geometry = stages["geometry_ready"]["detail"]
    assert (geometry["groups"], geometry["triangles"], geometry["edges"]) == (68, 11940, 11744)
    resource, = [row for row in page["resources"] if row["path"] == "/api/session"]
    assert resource["encoded_body"] == session["response_bytes"]
    assert resource["decoded_body"] == stages["session_body_available"]["detail"]["body_bytes"]
    names = ("session_fetch", "session_headers", "session_body_available", "geometry_ready",
             "first_loaded_paint", "first_model_submit", "first_model_completed", "settled")
    marks = [stages[name]["at"] for name in names]
    assert marks == sorted(marks)
    assert samples and any(sample["wddm"] and any(sample["wddm"].values()) for sample in samples)
    report = {"page": page, "wire": responses, "os_samples": samples, "fixture_sha256": FIXTURE_SHA256,
              "engine_source_hash": getattr(server._native.require(), "SOURCE_HASH", None),
              "inputs": {"wasm": digest(build / "formo_workbench_bg.wasm"),
                         "glue": digest(build / "formo_workbench.js"),
                         "handler": digest(handler or ROOT / "scripts/formo_workbench.py")}}
    (out / "open-memory.json").write_text(json.dumps(report, separators=(",", ":")) + "\n", encoding="utf8")
    print(out.name, len(samples), "OS samples;", session["response_bytes"],
          "session bytes;", stages["first_loaded_paint"]["at"], "ms to first paint", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--web-dir", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--server-source", type=Path)
    parser.add_argument("--frozen-core", type=Path)
    args = parser.parse_args()
    capture(args.web_dir.resolve(), args.server_source, args.output.resolve(), args.frozen_core)


if __name__ == "__main__":
    main()
