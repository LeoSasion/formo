"""Compare full scene transfer on loopback with gzip and the existing GLB exporter.

The alternate encoding is installed only inside this benchmark process.
"""
import argparse
import gzip
import json
from pathlib import Path
import threading
from time import perf_counter_ns
from urllib.request import Request, urlopen

from modeling_http import fixture
from scripts import formo_workbench as wb


def measure():
    wb._native.require()
    raw = fixture(64)
    original = wb.WorkbenchHandler._bytes

    def send(handler, code, mime, payload, **headers):
        if (mime == "application/json" and len(payload) > 262144
                and handler.headers.get("Accept-Encoding") == "gzip"):
            payload = gzip.compress(payload, compresslevel=1, mtime=0)
            headers["Content_Encoding"] = "gzip"
        return original(handler, code, mime, payload, **headers)

    with wb.WorkbenchServer(0, None) as server:
        wb.WorkbenchHandler._bytes = send
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            upload = Request(server.origin + "/api/session/open?name=Bench.igz", raw,
                             headers={"Content-Type": "application/octet-stream"})
            with urlopen(upload, timeout=60) as response:
                state = json.load(response)
            route = server.origin + "/api/session/" + state["session"]
            samples = []
            for i in range(12):
                encodings = ("gzip", "identity") if i % 2 else ("identity", "gzip")
                for encoding in encodings:
                    start = perf_counter_ns()
                    with urlopen(Request(route, headers={"Accept-Encoding": encoding}), timeout=60) as response:
                        data = response.read()
                    arrived = perf_counter_ns()
                    decoded = json.loads(gzip.decompress(data) if encoding == "gzip" else data)
                    parsed = perf_counter_ns()
                    assert decoded == state
                    samples.append({"encoding": encoding, "bytes": len(data),
                                    "http_ms": (arrived - start) / 1e6,
                                    "total_ms": (parsed - start) / 1e6})
            start = perf_counter_ns()
            export = Request(route + "/export-glb", b"{}", headers={"Content-Type": "application/json"})
            with urlopen(export, timeout=60) as response:
                glb = response.read()
            assert glb[:4] == b"glTF"
            return {"full_gets": samples, "export_glb_bytes": len(glb),
                    "export_glb_http_ms": (perf_counter_ns() - start) / 1e6}
        finally:
            server.shutdown()
            thread.join()
            wb.WorkbenchHandler._bytes = original


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.write_text(json.dumps(measure(), indent=2), encoding="utf-8")
