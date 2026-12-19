// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Display an already rounded, signed number of fractional inch ticks.
//! Length settings own the precision table. Integer division truncates
//! toward zero, so a negative mixed fraction retains both minus signs.
use pyo3::exceptions::{PyOverflowError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyInt;

fn mixed(
    whole: impl std::fmt::Display,
    empty: bool,
    rem: u64,
    denom: u64,
    negative: bool,
) -> String {
    if rem == 0 {
        return whole.to_string();
    }
    // All supported denominators are powers of two.
    let common = 1u64 << rem.trailing_zeros();
    let n = rem / common;
    let d = denom / common;
    let sign = if negative { "-" } else { "" };
    if empty {
        format!("{sign}{n}/{d}")
    } else {
        format!("{whole} {sign}{n}/{d}")
    }
}

fn digits(ticks: i64, denominator: i64) -> String {
    let whole = ticks / denominator;
    let rem = (ticks % denominator).unsigned_abs();
    mixed(whole, whole == 0, rem, denominator as u64, ticks < 0)
}

#[pyfunction]
pub(crate) fn inch_parts(
    py: Python<'_>,
    ticks: &Bound<'_, PyInt>,
    denominator: &Bound<'_, PyInt>,
) -> PyResult<String> {
    let invalid = || PyValueError::new_err("unsupported inch denominator");
    let d = denominator.extract::<i64>().map_err(|_| invalid())?;
    if !matches!(d, 1 | 4 | 16 | 32 | 64) {
        return Err(invalid());
    }
    match ticks.extract::<i64>() {
        Ok(value) => Ok(digits(value, d)),
        Err(e) if e.is_instance_of::<PyOverflowError>(py) => {
            // Python round can return an integer wider than 64 bits.
            // Keep all quotient digits and extract just the small remainder.
            let negative = ticks.lt(0)?;
            let parts = ticks.abs()?.divmod(d)?;
            let whole = parts.get_item(0)?;
            let signed = if negative { whole.neg()? } else { whole };
            let rem = parts.get_item(1)?.extract::<u64>()?;
            Ok(mixed(
                signed.str()?.to_cow()?,
                false,
                rem,
                d as u64,
                negative,
            ))
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signs_reduction_and_minimum() {
        assert_eq!(digits(-3, 4), "-3/4");
        assert_eq!(digits(-6, 4), "-1 -1/2");
        assert_eq!(digits(0, 1), "0");
        assert_eq!(digits(97, 16), "6 1/16");
        assert_eq!(digits(12, 16), "3/4");
        assert_eq!(digits(i64::MIN, 1), i64::MIN.to_string());
        assert_eq!(digits(i64::MAX, 64), "144115188075855871 63/64");
    }
}
