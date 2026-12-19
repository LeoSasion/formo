# SPDX-License-Identifier: GPL-3.0-or-later
"""Whole observations in ns, including failures. No stage arithmetic."""
from __future__ import annotations

import gc
import json
import os
import sys
from time import perf_counter_ns


def memory():
    if sys.platform == "win32":
        import ctypes as c
        data = (c.c_size_t * 12)()
        ok = c.windll.psapi.GetProcessMemoryInfo(c.c_void_p(-1), c.byref(data), c.sizeof(data))
        if not ok:
            return None
        # DWORD cb, DWORD faults, two SIZE_T counters and the other fields.
        offset = 8 // c.sizeof(c.c_size_t)
        return {"peak_rss": data[offset], "rss": data[offset + 1]}
    if sys.platform.startswith("linux"):
        with open("/proc/self/status", encoding="ascii") as stream:
            fields = dict(q.split(":", 1) for q in stream if q.startswith(("VmHWM:", "VmRSS:")))
        return {a: int(fields[b].split()[0]) * 1024 for a, b in (("peak_rss", "VmHWM"), ("rss", "VmRSS"))}
    return None


def sample(case, run, verify, setup=lambda: None, count=None, **metadata):
    count = count if count is not None else int(os.environ.get("FORMO_AUDIT_RUNS", 9))
    assert count > 0
    before = memory()
    trials = []
    result = expected = state = None
    for n in range(count + 1):
        result = state = None
        gc.collect()
        state = setup()
        t = perf_counter_ns()
        try:
            result = run(state)
        except Exception as exc:
            ns = perf_counter_ns() - t
            value = {"error": type(exc).__name__}
        else:
            ns = perf_counter_ns() - t
            value = verify(result)
        if not n:
            expected = value
            continue
        stable = expected == value
        trials.append({"ns": ns, "stable": stable, **({} if stable else {"values": value})})
    print(json.dumps({"case": case, "calls": 1, "values": expected, "samples": trials,
                      "before": before, "after": memory(), **metadata},
                     ensure_ascii=False, allow_nan=False, separators=(",", ":")), flush=True)
    return expected


def process_memory(proc):
    import ctypes
    if os.name != "nt":
        return None
    c = ctypes
    data = (c.c_size_t * 12)()
    # Windows virtualenv can insert a launcher. Query the interpreter's
    # actual PID via the private pipe, never the launcher or another client.
    open_process = c.windll.kernel32.OpenProcess
    open_process.restype = c.c_void_p
    handle = open_process(0x0410, 0, proc if isinstance(proc, int) else proc.pid)
    if not handle:
        return None
    try:
        if not c.windll.psapi.GetProcessMemoryInfo(c.c_void_p(handle), c.byref(data), c.sizeof(data)):
            return None
    finally:
        c.windll.kernel32.CloseHandle(c.c_void_p(handle))
    i = 8 // c.sizeof(c.c_size_t)
    return {"peak_rss": data[i], "rss": data[i + 1]}
