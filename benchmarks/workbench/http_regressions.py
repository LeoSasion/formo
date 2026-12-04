"""Paired serial HTTP measurements, including TCP connect and client JSON decode.

Pass --source original=base-server.py --source previous=prior-server.py
--source final=working. Each stage runs alone in a new server process.
"""
import argparse
from contextlib import ExitStack, contextmanager
from http.client import HTTPConnection
import json
from pathlib import Path
import socket
import time
from unittest.mock import patch
import urllib.request

import instance_commit
import modeling_http as bench


@contextmanager
def client_stages(direct, delay_ms):
    """Record overlapping client phases without changing the requested HTTP transport."""
    phases = {}
    previous = None
    original_sample = bench.request_sample
    clock = time.perf_counter_ns

    def timed(function, field):
        def call(*args, **kwargs):
            start = clock()
            try:
                return function(*args, **kwargs)
            finally:
                phases[field] = phases.get(field, 0) + (clock() - start) / 1e6
                phases[field + "_calls"] = phases.get(field + "_calls", 0) + 1
        return call

    def sample(url, body, label, rows, **kwargs):
        nonlocal previous
        if previous is not None and delay_ms:
            time.sleep(delay_ms / 1000)
        phases.clear()
        gap = (clock() - previous) / 1e6 if previous is not None else None
        result = original_sample(url, body, label, rows, **kwargs)
        previous = clock()
        rows[-1].update(phases, gap_after_previous_decode=gap)
        return result

    with ExitStack() as stack:
        for obj, key, field in [
            (socket, "getaddrinfo", "resolve"),
            (socket.socket, "connect", "tcp_connect"),
            (HTTPConnection, "_send_output", "send_including_connect"),
            (HTTPConnection, "getresponse", "wait_for_headers"),
            (urllib.request, "getproxies", "proxy_discovery"),
            (urllib.request, "proxy_bypass", "proxy_bypass")]:
            stack.enter_context(patch.object(obj, key, timed(getattr(obj, key), field)))
        stack.enter_context(patch.object(urllib.request, "_opener", None))
        if direct:
            opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
            stack.enter_context(patch.object(bench, "urlopen", opener.open))
        stack.enter_context(patch.object(bench, "request_sample", sample))
        stack.enter_context(patch.object(instance_commit, "request_sample", sample))
        yield


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", action="append", required=True, metavar="NAME=FILE",
                        help="Use 'working' as FILE for the current checkout")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--frozen-core", action="append", default=[], metavar="NAME=DIRECTORY",
                        help="Run this stage against its archived _native.py and orient.py")
    parser.add_argument("--scenarios", nargs="+", choices=["ordinary", "bulk", "single", "bench"],
                        default=["ordinary", "bulk", "single", "bench"])
    parser.add_argument("--rounds", type=int, default=6)
    parser.add_argument("--repeats", type=int, default=5)
    parser.add_argument("--direct", action="store_true", help="Disable system proxy discovery")
    parser.add_argument("--delay-ms", type=float, default=0,
                        help="Pause after each fully decoded response before the next request")
    parser.add_argument("--no-timings", action="store_true", help="Use plain production headers")
    args = parser.parse_args()
    sources = dict(item.split("=", 1) for item in args.source)
    cores = {name: Path(path) for name, path in (item.split("=", 1) for item in args.frozen_core)}
    runs = []
    for cycle in range(args.rounds):
        names = list(sources)
        offset = (cycle // 2) % len(names)
        names = names[offset:] + names[:offset]
        if cycle % 2:
            names.reverse()
        for name in names:
            path = sources[name]
            src = None if path == "working" else Path(path)
            sync = 1 if name == "original" else 2
            with bench.measured_server(src, timings=not args.no_timings, frozen_core=cores.get(name)) as endpoint:
                run = {}
                for scene in args.scenarios:
                    with client_stages(args.direct, args.delay_ms):
                        if scene == "bench":
                            run[scene] = instance_commit.measure(endpoint, sync, args.repeats)
                        else:
                            run[scene] = bench.measure(endpoint, scene, 0 if scene == "ordinary" else 64,
                                                       0 if scene == "bulk" else args.repeats, sync)
            runs.append({"round": cycle + 1, "stage": name, "scenarios": run})
            print(f"{cycle + 1}/{args.rounds} {name}", flush=True)
            args.output.write_text(json.dumps({"direct": args.direct, "delay_ms": args.delay_ms,
                                               "server_timing": not args.no_timings, "runs": runs},
                                              ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
