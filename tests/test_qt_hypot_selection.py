# SPDX-License-Identifier: GPL-3.0-or-later
"""Startup calibration retains the full Qt trial and the formula priority."""
import numpy as np
import pytest

from core import _native

native = _native.native


@pytest.mark.parametrize("kind", _native._HYPOTS)
def test_selection_matches_full_probe_with_late_mismatch(kind):
    rng = np.random.default_rng(371514)
    rows = rng.standard_normal((7000, 3), dtype=np.float32)
    rows[77] = 0
    rows[107] *= .000001
    samples = {name: native.qt_vector_probe(rows, name)[:2] for name in _native._HYPOTS}
    length, normal = samples[kind]
    wanted = next(n for n, (l, v) in samples.items()
                  if l.tolist() == length.tolist() and v.tolist() == normal.tolist())
    reference = list(zip(length.tolist(), normal.tolist()))
    assert native.qt_matching_hypot(rows, reference, _native._HYPOTS) == wanted
    reference[-1][1][1] += 1.
    assert native.qt_matching_hypot(rows, reference, _native._HYPOTS) is None
    reference[-1] = (length[-1] + 1., normal[-1].tolist())
    assert native.qt_matching_hypot(rows, reference, _native._HYPOTS) is None


def test_first_exact_formula_and_invalid_probe_width():
    rows = np.zeros((3, 3), dtype=np.float32)
    reference = [(0., [0., 0., 0.])] * 3
    assert native.qt_matching_hypot(rows, reference, ["msvc", "libc++"]) == "msvc"
    assert native.qt_matching_hypot(rows, reference, []) is None
    with pytest.raises(ValueError):
        native.qt_matching_hypot(rows, reference[1:], ["msvc"])
    with pytest.raises(ValueError):
        native.qt_matching_hypot(rows[:, :2], reference, ["msvc"])
    with pytest.raises(ValueError):
        native.qt_vector_probe(rows[:, :2], "msvc")


def test_formula_used_only_after_all_sample_rows_match():
    from PySide6.QtGui import QVector3D

    seen = []

    class Probe:
        @staticmethod
        def qt_matching_hypot(rows, reference, names):
            for p, ref in zip(rows.tolist(), reference, strict=True):
                v = QVector3D(*p)
                assert ref == (v.length(), v.normalized().toTuple())
            seen.extend(rows.tolist())
            return native.qt_matching_hypot(rows, reference, names)

    assert _native._probe_hypot(Probe) == _native.qt_hypot()
    assert len(seen) == 7000
