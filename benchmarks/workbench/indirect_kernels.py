"""Audit string-based access to formo_core without opening a viewport.

Run from the project root in a fresh interpreter. Pass --source PATH to
probe an isolated source tree with its own extracted formo_core wheel.
The optional static pass always describes the current Git working tree.
"""
from __future__ import annotations

import argparse
import ast
from collections import Counter
import json
from pathlib import Path
import subprocess
import sys
import types


def string_lookups(root, symbols):
    raw = subprocess.check_output(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "*.py"],
        cwd=root,
    )
    excluded = ("tests/", "docs/", "benchmarks/", "examples/")
    names = {p for p in raw.decode().split("\0") if p and not p.startswith(excluded)}
    sites = []
    for name in sorted(names):
        path = root / name
        if not path.is_file():
            continue
        tree = ast.parse(path.read_text(encoding="utf-8-sig"), filename=name)
        for node in ast.walk(tree):
            if not isinstance(node, ast.Call):
                continue
            for arg in node.args:
                if isinstance(arg, ast.Constant) and arg.value in symbols:
                    sites.append([name, arg.lineno, ast.unparse(node.func),
                                  ast.unparse(node), arg.value])
    return sorted(sites)


def classify_rectangles():
    import numpy as np
    from tools.select import _frame_box_projectors
    from views.viewport.projection import ProjectionMixin

    class Frame(ProjectionMixin):
        reads = 0

        def _np_mvp(self):
            self.reads += 1
            return np.eye(4)

        def width(self):
            return 200

        def height(self):
            return 200

    frame = Frame()
    # With an identity camera these boxes are inside, outside, and
    # astride the right side of the centre half of a 200 x 200 viewport.
    bounds = np.array([
        [-.25, -.25, 0., .25, .25, .1],
        [.75, -.25, 0., .95, .25, .1],
        [.25, -.25, 0., .75, .25, .1],
    ])
    matrices = np.tile(np.eye(4).ravel(), (3, 1))
    with np.errstate(all="warn"):
        _, classify = _frame_box_projectors(frame)
        if classify is None:
            raise RuntimeError("Stock projection classifier is unavailable")
        sides = [classify(bounds, matrices, rect).tolist()
                 for rect in [(50., 50., 150., 150.), (0., 0., 200., 200.)]]
    with np.errstate(invalid="raise"):
        if _frame_box_projectors(frame)[1] is not None:
            raise AssertionError("Expected strict NumPy settings to bypass the classifier")
    if sides != [[1, -1, 0], [1, 1, 1]] or frame.reads != 1:
        raise AssertionError((sides, frame.reads))
    return sides


def probe(root, native):
    from core import _native
    from PySide6.QtCore import QCoreApplication

    if _native.native is not native:
        raise RuntimeError("Host and probe use different extensions")
    targets = {id(getattr(native, name)): name for name in ("qt_world_boxes", "marquee_box_sides")}
    events = Counter()

    def observe(frame, event, fn):
        if event not in ("c_call", "c_return", "c_exception") or id(fn) not in targets:
            return
        code = frame.f_code
        path = Path(code.co_filename).resolve().relative_to(root).as_posix()
        events[targets[id(fn)], path, code.co_name, frame.f_lineno, event] += 1

    if sys.getprofile() or QCoreApplication.instance() is not None:
        raise RuntimeError("Run without another profiler or application")
    sys.setprofile(observe)
    try:
        calibrated = _native.qt_world_boxes() is native.qt_world_boxes
        sides = classify_rectangles()
    finally:
        sys.setprofile(None)
    if QCoreApplication.instance() is not None:
        raise RuntimeError("Unexpected application")
    totals = Counter()
    for (name, _, _, _, event), count in events.items():
        totals[name, event] += count
    expected = {"qt_world_boxes": 1, "marquee_box_sides": 2}
    if totals != Counter({(name, event): n for name, n in expected.items()
                          for event in ("c_call", "c_return")}):
        raise AssertionError(events)
    return {"extension": native.SOURCE_HASH, "world_boxes_match": calibrated,
            "marquee": sides, "events": [[*key, n] for key, n in sorted(events.items())]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path)
    args = parser.parse_args()
    repo = Path.cwd().resolve()
    root = (args.source or repo).resolve()
    sys.path.insert(0, str(root))
    import formo_core

    if args.source and root not in Path(formo_core.__file__).resolve().parents:
        raise RuntimeError("Expected an extracted wheel under --source")
    report = probe(root, formo_core)
    if not args.source:
        symbols = {name for name, obj in vars(formo_core).items()
                   if type(obj) in (types.BuiltinFunctionType, type) and not name.startswith("_")}
        report["lookups"] = string_lookups(repo, symbols)
    print(json.dumps(report, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
