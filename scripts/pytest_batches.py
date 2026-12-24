#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Run the test suite in batches of files, one process each, and print ONE
summary line in pytest's own words ("4283 passed, 12 skipped in …").

Why (07-10-2026): the fast suite no longer fits in memory as one process.
~170 test files build a MainWindow and none destroys it; each keeps
~18 MB until the process ends, and one run went past 15 GB and into swap.
Destroying them per test was tried (08-10) and turned up Qt/Python
lifetime crashes file by file; batches bound the memory without changing
what the tests do. A batch that crashes counts as a failure, by name.

    scripts/pytest_batches.py [-m 'not slow'] [--batches 6] [--shard INDEX] [--xvfb] [tests]
"""
from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
import time
from pathlib import Path

_COUNT = re.compile(r"(\d+) (passed|failed|skipped|errors?|xfailed|xpassed|"
                    r"deselected|warnings?)")


_OPENGL_TESTS = {
    "test_mixed_drag_preview.py",
    "test_move_epoch_verts_preview.py",
    "test_move_loose_verts_preview.py",
    "test_move_preview_native.py",
    "test_move_verts_preview.py",
    "test_rotate_verts_preview.py",
    "test_scale_groups_preview.py",
    "test_scale_verts_preview.py",
}


def _needs_own_process(path: str) -> bool:
    if Path(path).name == "test_pushpull_big_drag_overlay.py":
        # qWait processes posted events from any window still in the process.
        return True
    try:
        text = Path(path).read_text(encoding="utf-8")
    except OSError:
        return False
    return "apply_theme(" in text or "apply_accent(" in text


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("-m", dest="marker", default=None)
    ap.add_argument("--batches", type=int, default=6)
    ap.add_argument("--shard", type=int,
                    help="Run one zero-based batch and its share of isolated tests")
    ap.add_argument("--xvfb", action="store_true",
                    help="Run OpenGL preview tests under a virtual X display")
    ap.add_argument("path", nargs="?", default="tests")
    args = ap.parse_args()

    files = sorted(str(p) for p in Path(args.path).glob("test_*.py"))
    # The files that switch the app's theme run first, each in a process of
    # its own. A theme switch makes Qt walk every widget alive, and a
    # batch's earlier files leave ~385 000 behind (their MainWindows are
    # never destroyed, see above): test_theme_slate segfaulted inside
    # QApplication::setStyleSheet mid-batch, on Linux and Windows, while
    # 250 switches with the app's own windows never did (13-11). Together
    # in one process they still walked test_layers_panel's windows, ~30 s
    # a switch: 37 min, against 2.3 min one file per process (14-11).
    isolated = [f for f in files if _needs_own_process(f)]
    files = [f for f in files if f not in isolated]
    n = max(1, min(args.batches, len(files)))
    if args.shard is not None and not 0 <= args.shard < n:
        ap.error(f"--shard must be between 0 and {n - 1}")
    indices = range(n) if args.shard is None else (args.shard,)
    if args.shard is not None:
        isolated = isolated[args.shard::n]
    chunks = [[f] for f in isolated]
    chunks += [files[i::n] for i in indices]   # interleaved: even weights
    gl_tests = []
    if args.xvfb:
        gl_tests = [f for chunk in chunks for f in chunk
                    if Path(f).name in _OPENGL_TESTS]
        if gl_tests:
            chunks = [[f for f in chunk if f not in gl_tests] for chunk in chunks]
            chunks = [chunk for chunk in chunks if chunk] + [gl_tests]
    n = len(chunks)
    totals: dict[str, int] = {}
    crashed = []
    failed_batches = []
    t0 = time.monotonic()
    env = dict(os.environ, QT_QPA_PLATFORM=os.environ.get(
        "QT_QPA_PLATFORM", "offscreen"))
    for i, chunk in enumerate(chunks, 1):
        cmd = [sys.executable, "-m", "pytest", "-q", "-p", "no:cacheprovider"]
        if args.marker:
            cmd += ["-m", args.marker]
        # pytest writes UTF-8; text=True alone decodes with the locale's
        # codepage (cp1252 on Windows), which died on the first byte it
        # has no character for and left stdout None (ronda Windows 0.5.9).
        run_env = env
        if chunk is gl_tests:
            cmd = ["xvfb-run", "-a", "-s", "-screen 0 1680x1050x24", *cmd]
            run_env = dict(env, QT_QPA_PLATFORM="xcb", LIBGL_ALWAYS_SOFTWARE="1")
        proc = subprocess.run(cmd + chunk, env=run_env, capture_output=True,
                              text=True, encoding="utf-8", errors="replace")
        lines = [ln for ln in proc.stdout.splitlines() if ln.strip()]
        last = lines[-1] if lines else ""
        counted_failure = False
        for num, kind in _COUNT.findall(last):
            kind = {"error": "errors", "warning": "warnings"}.get(kind, kind)
            totals[kind] = totals.get(kind, 0) + int(num)
            if kind in ("failed", "errors") and int(num):
                counted_failure = True
        # 0 ok, 1 failures (counted above), 5 nothing collected for -m.
        if proc.returncode not in (0, 1, 5):
            crashed.append(f"batch {i} (exit {proc.returncode})")
            sys.stderr.write(proc.stdout[-3000:] + proc.stderr[-3000:])
        elif proc.returncode == 1:
            # Plugins and shutdown hooks can print after the pytest summary.
            # The exit status still reports a failure even if its count is lost.
            if not counted_failure:
                failed_batches.append(i)
            # The failures' own report too: a test that fails once in a
            # while must leave its reason behind, not only its name.
            out = proc.stdout
            a = out.find("= FAILURES =")
            b = out.find("short test summary")
            if a >= 0:
                head = out.rfind("\n", 0, a) + 1
                sys.stderr.write(out[head:b if b > a else None][-20000:])
            sys.stderr.write("\n".join(ln for ln in lines
                                       if ln.startswith(("FAILED", "ERROR")))
                             + "\n")
        print(f"batch {i}/{n}: {last}", file=sys.stderr)
    order = ("failed", "passed", "skipped", "xfailed", "xpassed", "errors",
             "deselected", "warnings")
    parts = [f"{totals[k]} {k}" for k in order if totals.get(k)]
    parts += [f"FAILED: batch {i} (exit 1, no failure count)" for i in failed_batches]
    parts += [f"CRASHED: {c}" for c in crashed]
    print(", ".join(parts) + f" in {time.monotonic() - t0:.0f}s "
          f"({n} batches)")
    return 1 if totals.get("failed") or totals.get("errors") or crashed or failed_batches \
        else 0


if __name__ == "__main__":
    sys.exit(main())
