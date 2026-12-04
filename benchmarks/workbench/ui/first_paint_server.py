"""Nested server timings for the local Web first-paint diagnostic."""
from contextlib import ExitStack, contextmanager
from time import perf_counter_ns
from unittest.mock import patch


@contextmanager
def time_commands(server, wire):
    # WorkbenchServer serializes API requests on one thread. Attach timings to
    # the existing HTTP capture only after the real handler has written its reply.
    handler = server.WorkbenchHandler
    original_api, original_json, original_bytes = handler._api, handler._json, handler._bytes
    active = None

    def api(self, parts, query):
        nonlocal active
        if parts[-1] != "command" or self.command != "POST":
            return original_api(self, parts, query)
        start = perf_counter_ns()
        record_count = len(wire)
        active = {"document_command": 0, "geometry_snapshot": 0}
        try:
            return original_api(self, parts, query)
        finally:
            timings, active = active, None
            if len(wire) == record_count + 1 and "write_end" in timings:
                elapsed = perf_counter_ns() - start
                segments = {k: timings[k] for k in ("document_command", "geometry_snapshot")}
                segments["json_encode"] = timings["write_start"] - timings["encode_start"]
                segments["response_write"] = timings["write_end"] - timings["write_start"]
                segments["other_handler"] = elapsed - sum(segments.values())
                # A Move returns before building its snapshot. Overlap would
                # invalidate the partition for a different command.
                assert segments["other_handler"] >= 0, segments
                wire[-1]["server_timing_ms"] = {k: v / 1e6 for k, v in segments.items()}
                wire[-1]["server_timing_ms"]["total"] = elapsed / 1e6

    def json_response(self, *args, **kwargs):
        if active is not None:
            active["encode_start"] = perf_counter_ns()
        return original_json(self, *args, **kwargs)

    def emit(self, *args, **kwargs):
        if active is not None:
            active["write_start"] = perf_counter_ns()
        try:
            return original_bytes(self, *args, **kwargs)
        finally:
            if active is not None:
                active["write_end"] = perf_counter_ns()

    def timed(original, key):
        def run(self, *args, **kwargs):
            if active is None:
                return original(self, *args, **kwargs)
            start = perf_counter_ns()
            try:
                return original(self, *args, **kwargs)
            finally:
                active[key] += perf_counter_ns() - start
        return run

    with ExitStack() as patches:
        for cls, name, wrapper in (
            (handler, "_api", api), (handler, "_json", json_response), (handler, "_bytes", emit),
            (server.Document, "command", timed(server.Document.command, "document_command")),
            (server.Document, "snapshot", timed(server.Document.snapshot, "geometry_snapshot")),
        ):
            patches.enter_context(patch.object(cls, name, wrapper))
        yield
