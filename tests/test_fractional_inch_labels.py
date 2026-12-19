# SPDX-License-Identifier: GPL-3.0-or-later
"""Presentation precision is independent of stored model coordinates."""
from fractions import Fraction
import math

import pytest

from core._native import require
from core import units


def reference(ticks, denominator):
    value = Fraction(ticks, denominator)
    whole = int(value)
    rest = value - whole
    if not rest:
        return str(whole)
    return f"{whole} {rest}" if whole else str(rest)


@pytest.mark.parametrize("d", [1, 4, 16, 32, 64])
def test_fractional_digits_keep_python_integer_range(d):
    digits = require().inch_parts
    for n in [-(2**63) - 1, -(2**63), 2**63, 2**100 + 3, -(2**140 + 3),
              2**1023, 10**500 + 7, -(10**501 + 1), -7, 0, 12 * d - 1]:
        assert digits(n, d) == reference(n, d)


@pytest.mark.parametrize("d", [0, -1, 8, 65, 2**63])
def test_unsupported_denominator_is_checked_before_ticks(d):
    with pytest.raises(ValueError, match="^unsupported inch denominator$"):
        require().inch_parts(2**63, d)


@pytest.mark.parametrize("precision", [-2**100, -1, 0, 1, 2, 3, 4, 5, 2**100])
def test_round_to_nearest_even_and_neighbours(precision):
    d = units._FRAC_DENOMS[max(0, min(4, precision))]
    for n in [-3, -2, -1, 0, 1, 2, 7, 15, 11 * d, 12 * d - 1]:
        tie = (n + 0.5) / d
        for v in (tie, math.nextafter(tie, -math.inf), math.nextafter(tie, math.inf)):
            assert units._frac_inches(v, precision) == reference(round(v * d), d)


def test_negative_zero_carry_and_nonfinite():
    assert units._frac_inches(-0., 1) == "0"
    assert units._frac_inches(-1.5, 1) == "-1 -1/2"
    assert units._frac_inches(float(2**57), 4) == str(2**57)
    assert units.format_length(11.999 * units.IN_M, "ft-in-frac", 1) == "1'0\""
    assert units.format_length(-1e-8, "ft-in-frac", 3) == "0'0\""
    for v in (math.nan, math.inf, -math.inf):
        assert units.format_length(v, "in-frac", 1) == "—"
        with pytest.raises(ValueError if math.isnan(v) else OverflowError):
            units._frac_inches(v, 2)
