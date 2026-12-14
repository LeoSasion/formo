"""Measure modeling HTTP on a single loopback server with the required native core.

Run from the checkout with .venv/Scripts/python benchmarks/workbench/modeling_http.py
--output timings.json. Each sample uses a fresh HTTP connection, as in the
workbench handler. Results include individual samples. Timings are milliseconds.
"""
import argparse
import copy
from contextlib import contextmanager
import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlencode
from urllib.request import Request, urlopen

CLOCK = time.perf_counter_ns
ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))


def load_frozen_core(directory):
    """Substitute just the arithmetic probe and triangulation saved with a measured handler."""
    class FrozenCore:
        @staticmethod
        def find_spec(fullname, path, target=None):
            if fullname in ("core._native", "core.orient"):
                return importlib.util.spec_from_file_location(
                    fullname, directory / (fullname.rsplit(".", 1)[1] + ".py"))
            return None

    sys.meta_path.insert(0, FrozenCore())


def serve(ready, source=None, *, timings=True, frozen_core=None):
    if frozen_core:
        load_frozen_core(frozen_core)
    if source:
        from types import ModuleType
        wb = ModuleType("workbench_measurement_server")
        wb.__file__ = str(ROOT / "scripts/formo_workbench.py")
        exec(compile(source.read_bytes(), wb.__file__, "exec"), wb.__dict__)
    else:
        from scripts import formo_workbench as wb

    wb._native.require()
    sample = {}

    def timed(label, function):
        def measure(*args, **kwargs):
            previous = sample.get(label, 0)
            start = CLOCK()
            try:
                return function(*args, **kwargs)
            finally:
                # An outer timing already includes any nested calls for this stage.
                sample[label] = previous + CLOCK() - start
        return measure

    class MeasuredJSON:
        loads = staticmethod(timed("server_decode", json.loads))
        dumps = staticmethod(timed("server_encode", json.dumps))

    if timings:
        wb.json = MeasuredJSON
        if hasattr(wb, "_snapshot_json"):
            wb._snapshot_json = timed("server_encode", wb._snapshot_json)
        elif hasattr(wb, "_open_snapshot_json"):
            wb._open_snapshot_json = timed("server_encode", wb._open_snapshot_json)
        wb.Document.snapshot = timed("snapshot", wb.Document.snapshot)
        wb.Document.command = timed("command", wb.Document.command)
    handler = wb.WorkbenchHandler
    dispatch, send_bytes = handler._dispatch, handler._bytes

    def handle(self):
        sample.clear()
        sample["start"] = CLOCK()
        return dispatch(self)

    def send(self, code, mime, payload, **headers):
        stages = {k: round(v / 1e6, 5) for k, v in sample.items() if k != "start"}
        stages["server"] = (CLOCK() - sample["start"]) / 1e6
        return send_bytes(self, code, mime, payload, X_Benchmark=json.dumps(stages), **headers)

    if timings:
        handler.do_GET = handler.do_POST = handler.do_DELETE = handle
        handler._bytes = send
    handler.log_request = lambda *_: None
    with wb.WorkbenchServer(0, None) as server:
        ready.write_text(server.origin, encoding="ascii")
        server.serve_forever()


def fixture(copies):
    demo = ROOT / "qa/foldline/Courtyard Pavilion.igz"
    if not copies:
        return demo.read_bytes()
    data = json.loads(demo.read_bytes())
    groups = data["scene"]["groups"]
    source = next(g for g in groups if g["name"] == "Walls")
    for i in range(copies):
        obj = copy.deepcopy(source)
        obj.update(uid=f"bench-{i:08}", name=f"Walls {i+1}")
        points = [pt for e in obj["edges"] for pt in (e["a"], e["b"])]
        points += [pt for f in obj["faces"] for loop in [f["vertices"], *f.get("holes", [])] for pt in loop]
        for pt in points:
            pt[0] += 12.0 * (1 + i % 8)
            pt[1] += 8.0 * (i // 8)
        groups.append(obj)
    return json.dumps(data, separators=(",", ":")).encode()


def request_sample(url, body, label, rows, *, sync=1, mime="application/json"):
    start = CLOCK()
    raw = json.dumps(body, separators=(",", ":")).encode() if isinstance(body, dict) else body
    encoded = CLOCK()
    headers = {"Content-Type": mime, "X-Formo-Sync": str(sync)}
    if sync == 3:
        headers["X-Formo-Geometry"] = "prototypes-v1"
    with urlopen(Request(url, data=raw, headers=headers), timeout=120) as resp:
        payload = resp.read()
        read_body = CLOCK()
        timing = resp.headers.get("X-Benchmark")
        stages = json.loads(timing) if timing else {}
    received = CLOCK()
    reply = json.loads(payload)
    decoded = CLOCK()
    rows.append(dict(label=label, request_bytes=len(raw or b""), response_bytes=len(payload),
                     client_encode=(encoded - start) / 1e6, http=(received - encoded) / 1e6,
                     client_decode=(decoded - received) / 1e6, total=(decoded - start) / 1e6,
                     timing_header_and_close=(received - read_body) / 1e6, **stages))
    return reply


def geometry_counts(mesh):
    """Count displayed primitives, including each v3 prototype placement."""
    counts = {key: len(mesh[key]) for key in ("triangles", "edges", "groups")}
    for placement in mesh.get("prototype_placements", ()):
        prototype = mesh["geometry_prototypes"][placement["prototype"]]
        for key in ("triangles", "edges"):
            counts[key] += len(prototype[key])
    return counts


def measure(base, scenario, copies, repeats, sync=1):
    data = fixture(copies)
    samples = []
    state = request_sample(base + "/api/session/open?name=Bench.igz", data, "model_open", samples,
                           sync=sync, mime="application/octet-stream")
    sid = state["session"]
    revision = state.get("revision")

    def command(label, op, **kwargs):
        nonlocal revision
        params = "?" + urlencode({"base": revision}) if revision is not None else ""
        result = request_sample(f"{base}/api/session/{sid}/command{params}", {"op": op, **kwargs},
                                label, samples, sync=sync)
        revision = result.get("revision", revision)
        return result

    groups = [o["id"] for o in state["objects"] if o["kind"] == "group" and o["editable"]]
    canopy = next(o["id"] for o in state["objects"] if o["name"] == "Canopy")
    view_id = state["views"][0]["id"]
    counts = geometry_counts(state["mesh"])
    command("scene_add", "scene_add", name="Bench", camera=state["views"][0]["camera"])
    for n in range(repeats):
        command("scene_rename", "scene_rename", id=view_id, name=f"Benchmark {n}")
        command("copy", "copy", ids=[canopy])
        command("move", "move", ids=[canopy], delta=[0.1, 0, 0])
        command("undo", "undo")
        command("redo", "redo")
        command("multi_move", "move", ids=groups[:3], delta=[0, 0.1, 0])
    command("bulk_move", "move", ids=groups, delta=[0, 0, 0.1])
    command("topology_erase", "erase", ids=groups[1:])
    return {"scenario": scenario, "file_sha256": hashlib.sha256(data).hexdigest(),
            "file_bytes": len(data), "geometry": counts, "samples": samples}


@contextmanager
def measured_server(source=None, *, timings=True, frozen_core=None):
    with tempfile.TemporaryDirectory() as tmp:
        ready = Path(tmp) / "ready"
        args = [sys.executable, __file__, "--serve", str(ready)]
        if source:
            args.extend(["--server-source", str(source.resolve())])
        if frozen_core:
            args.extend(["--frozen-core", str(frozen_core.resolve())])
        if not timings:
            args.append("--no-timings")
        child = subprocess.Popen(args, cwd=ROOT)
        try:
            for _ in range(500):
                if ready.is_file() and ready.stat().st_size:
                    break
                if child.poll() is not None:
                    raise RuntimeError(f"Server exited with {child.returncode}")
                time.sleep(0.05)
            yield ready.read_text(encoding="ascii").strip()
        finally:
            child.terminate()
            child.wait(10)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--serve", type=Path)
    p.add_argument("--no-timings", action="store_true", help="Omit benchmark response headers")
    p.add_argument("--output", type=Path)
    p.add_argument("--server-source", type=Path, help="Use a saved workbench server from this checkout")
    p.add_argument("--frozen-core", type=Path, help="Directory with the matching _native.py and orient.py")
    p.add_argument("--copies", type=int, default=64)
    p.add_argument("--sync", type=int, choices=[1, 2, 3], default=1,
                   help="Negotiated protocol (3 also requests shared prototypes as in Workbench)")
    p.add_argument("--repeats", type=int, default=5)
    args = p.parse_args()
    if args.serve:
        return serve(args.serve, args.server_source, timings=not args.no_timings, frozen_core=args.frozen_core)
    if not args.output:
        p.error("--output is required")
    with measured_server(args.server_source, timings=not args.no_timings, frozen_core=args.frozen_core) as base:
        rows = [measure(base, name, copies, args.repeats, args.sync)
                for name, copies in [("pavilion", 0), ("many_walls", args.copies)]]
        args.output.write_text(json.dumps(rows, indent=2), encoding="utf-8")


if __name__ == "__main__":
    main()
