# SPDX-License-Identifier: GPL-3.0-or-later
"""Replay the same points and check object identity before interpreting timings."""
import argparse
import gc
import importlib.util
import itertools
import json
import math
from pathlib import Path
import random
from time import perf_counter_ns

from PySide6.QtGui import QVector3D

from core._native import native, qt_hypot
from core.edits import face_up_or_toward


def samples():
    rng = random.Random(204405)
    for plane in ((0, 1, 2), (2, 0, 1), (1, 2, 0)):
        for count in (3, 4, 5, 8, 32, 127, 256, 512):
            for sign in (1, -1):
                points = [[math.cos(sign*i*math.tau/count)*7,
                           math.sin(sign*i*math.tau/count)*3, 0.] for i in range(count)]
                for eye in ([], [0., 0., 0.], [-2., 8., 3.], [6., -9., -1.]):
                    yield [p[i] for p in points for i in plane], eye
    for s in (0., 1e-9, 2e-7, 1e-6, 0.125, 1., 100., 10000., 1e6, 1e9):
        for z in (0., -1., 1., -math.sqrt(3.), math.sqrt(3.), 1.7320509, -1.7320509):
            for eye in ([], [0., 0., 0.], [0., -1., 0.], [0., 1., 0.], [0., 0., 1.]):
                yield [0., 0., 0., s, 0., 0., 0., s, s*z], eye
    for i in range(1500):
        base = [rng.uniform(-10**(i % 7), 10**(i % 7)) for _ in range(3)]
        vertices = [[rng.uniform(-5, 5)+b for b in base] for _ in range(i % 19)]
        eye = [b+rng.uniform(-3, 3) for b in base] if i % 4 else []
        yield list(itertools.chain.from_iterable(vertices)), eye


def build():
    for flat, eye in samples():
        it = iter(flat)
        pts = [QVector3D(*p) for p in zip(it, it, it)]
        yield pts, QVector3D(*eye) if eye else None


def replay(fn, inputs):
    return [fn(pts, eye) for pts, eye in inputs]


def evidence(out):
    return [list(map(id, seq)) for seq in out]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path, help="Trusted core/edits.py from 4e28d5ca")
    parser.add_argument("output", type=Path, help="New JSONL file")
    args = parser.parse_args()
    source = importlib.util.spec_from_file_location("formo_baseline_edits", args.baseline)
    baseline = importlib.util.module_from_spec(source)
    source.loader.exec_module(baseline)
    pairs = list(build())
    jobs = {"orig": baseline.face_up_or_toward, "rust": face_up_or_toward}
    with args.output.open("x", encoding="utf-8") as handle:
        def log(**row):
            print(json.dumps(row), file=handle, flush=True)

        log(workload=len(pairs), arithmetic=qt_hypot(), source_hash=native.SOURCE_HASH)
        expected = evidence(replay(jobs["orig"], pairs))
        if len(pairs) != 2042 or evidence(replay(jobs["rust"], pairs)) != expected:
            raise RuntimeError("orientation or identity mismatch")
        trials = {name: [] for name in jobs}
        for trial in range(6):
            for name in (jobs if trial % 2 == 0 else reversed(jobs)):
                fn = jobs[name]
                gc.collect()
                start = perf_counter_ns()
                output = replay(fn, pairs)
                duration = perf_counter_ns() - start
                same = evidence(output) == expected
                log(trial=trial, host=name, elapsed_ns=duration, valid=same)
                if not same:
                    raise RuntimeError("orientation or identity mismatch")
                trials[name].append(duration)
                del output
        print("fastest_ms", {k: min(a)/1e6 for k, a in trials.items()})


if __name__ == "__main__":
    main()
