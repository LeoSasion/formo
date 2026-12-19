# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Load FORMO's required Rust engine (``rust/formo_core``)."""
from __future__ import annotations

import logging

log = logging.getLogger(__name__)

_UNSET = object()
_module = _UNSET          # the compiled module, None, or not looked at yet
_load_error = None


def available():
    """The compiled module, or None for diagnostic callers."""
    global _module, _load_error
    if _module is _UNSET:
        try:
            import formo_core as mod
        except ImportError as exc:
            _load_error = exc
            mod = None
        _module = mod
    return _module


def require():
    """Return the engine, or explain how to repair an incomplete install."""
    mod = available()
    if mod is None:
        raise ImportError(
            "FORMO requires the formo_core Rust engine. Reinstall FORMO or, "
            "from a source checkout with its virtual environment active, run "
            "maturin develop --release -m rust/formo_core/Cargo.toml."
        ) from _load_error
    return mod


def wanted() -> bool:
    """Enable native IGZ loading. Loader reference tests override this hook."""
    return require() is not None


def __getattr__(name):
    if name == "native":
        mod = require()
        globals()["native"] = mod
        return mod
    raise AttributeError(name)


def engine() -> str:
    """Engine label for About and the logs."""
    require()
    return "Rust"


#: The ``std::hypot(x, y, z)`` formulas the module knows (QVector3D's
#: length() is that call, and C++ standard libraries differ in it).
_HYPOTS = ("libstdc++", "msvc", "libc++")
_hypot = _UNSET


def qt_hypot(*, calibrate=True):
    """The formula that reproduces this Qt's ``QVector3D::length()`` bit for
    bit — tried on a fixed sample against Qt itself, once — or ``None``:
    Qt then supplies platform-specific quantities to the native kernels."""
    global _hypot
    if _hypot is _UNSET:
        if not calibrate:
            return None
        _hypot = None
        mod = available()
        if mod is not None:
            try:
                _hypot = _probe_hypot(mod)
            except Exception as exc:  # noqa: BLE001 — no matching native formula
                log.warning("QVector3D probe failed, using Qt arithmetic: %s", exc)
    return _hypot


def _probe_hypot(mod):
    import numpy as np
    from PySide6.QtGui import QVector3D
    rng = np.random.default_rng(20261017)
    rows = np.concatenate([
        rng.normal(size=(3000, 3)),
        rng.normal(size=(3000, 3)) * rng.choice([1e-6, 1e-3, 1, 1e3, 1e5],
                                                size=(3000, 1)),
        np.round(rng.normal(size=(1000, 3)) * 4) / 2,
    ]).astype(np.float32)
    reference = []
    # Keep only a small batch of temporary Python xyz lists. The full
    # ordered comparison still uses all 7,000 deterministic rows.
    for start in range(0, len(rows), 512):
        for row in rows[start:start + 512].tolist():
            vector = QVector3D(*row)
            reference.append((vector.length(), vector.normalized().toTuple()))
    match = mod.qt_matching_hypot(rows, reference, _HYPOTS)
    if match is None:
        log.info("No native formula matches this Qt's QVector3D length")
    return match


_world_boxes = None


def qt_world_boxes():
    """Return the world-box kernel if it reproduces the installed Qt build."""
    import core._native as me

    global _world_boxes
    kernel = getattr(me.native, "qt_world_boxes", None)
    if kernel is None:
        return None
    if _world_boxes is None or _world_boxes[0] is not kernel:
        _world_boxes = (kernel, None)
        try:
            if _probe_world_boxes(kernel):
                _world_boxes = (kernel, kernel)
        except Exception:                  # noqa: BLE001 — optional acceleration
            pass
    return _world_boxes[1]


def _probe_world_boxes(kernel):
    import numpy as np
    from PySide6.QtGui import QMatrix4x4 as Matrix, QVector3D as Vec

    identity = Matrix()
    translated = Matrix()
    translated.translate(3.25, -2.5, 1.75)
    scaled = Matrix(translated)
    scaled.scale(-1.25, .75, 1.5)
    planar = Matrix(scaled)
    planar.rotate(31., 0., 0., 1.)
    rotated = Matrix(scaled)
    rotated.rotate(27., .25, .5, 1.)
    general = Matrix(*rotated.copyDataTo())
    normal = (.375, -1.125, .625, 1.375, .75, 2.25)
    cases = [(m, normal) for m in (identity, translated, scaled, planar, rotated, general)]

    def affine(first_row):
        return Matrix(*first_row, 0., 1., 0., .25, 0., 0., 1., .5, 0., 0., 0., 1.)

    # A fused multiply-add can change the nonzero result of these cancellations.
    a, b, offset = 1. + 2.**-23, 1. - 2.**-23, 2.**-45
    fused = affine((a, -1., 0., offset))
    optimized = Matrix(fused)
    optimized.optimize()
    diagonal = Matrix()
    diagonal.translate(2.**-24 - 1., .25, .5)
    diagonal.scale(a, 1., 1.)
    cases.extend((m, p + p) for m, p in (
        (fused, (b, 1., 1.)), (optimized, (b, 1., 1.)),
        (affine((-1., a, 0., offset)), (1., b, 1.)),
        (affine((-1., 0., a, offset)), (1., .5, b)),
        (diagonal, (b, .75, 2.)),
        (affine((2.**120, -2.**120, 1., .25)), (1., 1., 1.)),
        (identity, (2.**-144, 2.**-142, 2.**-140)),
    ))
    count = len(cases)
    perspective = Matrix()
    perspective.perspective(45., 1., .1, 100.)
    cases.extend(((identity, (-0., .25, .5, 0., .75, 1.)), (perspective, normal)))
    local = np.asarray([box for _, box in cases], dtype=np.float32)
    mats = np.asarray([m.data() for m, _ in cases], dtype=np.float32)
    boxes, supported = kernel(local, mats)
    if (boxes.shape != local.shape or boxes.dtype != np.float32
            or supported.shape != (len(cases),) or supported.dtype != np.bool_
            or not supported[:count].all() or supported[count:].any()):
        return False

    expected = []
    for (matrix, _), (lx, ly, lz, hx, hy, hz) in zip(cases[:count], local.tolist()):
        points = (matrix.map(Vec(x, y, z)).toTuple()
                  for x in (lx, hx) for y in (ly, hy) for z in (lz, hz))
        axes = tuple(zip(*points))
        expected.append((*map(min, axes), *map(max, axes)))
    return boxes[:count].tobytes() == np.asarray(expected, np.float32).tobytes()
