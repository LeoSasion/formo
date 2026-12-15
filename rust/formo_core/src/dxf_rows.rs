// SPDX-License-Identifier: GPL-3.0-or-later
//! ASCII DXF R12 records. Respect the destination stream’s newline policy.
use numpy::{PyReadonlyArray2, PyUntypedArrayMethods};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyString};

use std::fmt::{self, Write};

/// Python's .9g chooses notation from the exponent *after* rounding.
/// LowerExp supplies all nine digits with round-to-nearest ties-to-even.
/// Keep the same digits when moving the point, including at a carry.
fn number(dst: &mut String, tmp: &mut String, x: f64) -> fmt::Result {
    if x.is_nan() {
        return dst.write_str("nan");
    }
    if x.is_sign_negative() {
        dst.push('-');
    }
    let x = x.abs();
    if x.is_infinite() {
        return dst.write_str("inf");
    }
    if x < 1e9 && x.fract() == 0.0 {
        return write!(dst, "{}", x as u32);
    }
    tmp.clear();
    write!(tmp, "{x:.8e}")?;
    let (mantissa, exponent) = tmp.split_once('e').ok_or(fmt::Error)?;
    let e: i32 = exponent.parse().map_err(|_| fmt::Error)?;
    let (first, tail) = mantissa.split_once('.').ok_or(fmt::Error)?;
    let rest = tail.trim_end_matches('0');
    if !(-4..9).contains(&e) {
        dst.push_str(mantissa.trim_end_matches('0').trim_end_matches('.'));
        write!(dst, "e{e:+03}")
    } else if e < 0 {
        dst.push_str("0.");
        for _ in e..-1 {
            dst.push('0');
        }
        dst.push_str(first);
        dst.write_str(rest)
    } else {
        let at = e as usize;
        dst.push_str(first);
        dst.push_str(&tail[..at]);
        if rest.len() > at {
            dst.push('.');
            dst.push_str(&rest[at..]);
        }
        Ok(())
    }
}

/// Build the layer header and group codes once per block, with exactly
/// the same line endings as the adjacent table, text and scalar rows.
struct Layout {
    header: String,
    codes: [[String; 3]; 4],
    end: &'static str,
    corners: usize,
}

impl Layout {
    fn new(name: &str, width: usize, crlf: bool) -> Self {
        let end = if crlf { "\r\n" } else { "\n" };
        let kind = if width == 8 { "SOLID" } else { "LINE" };
        let mut header = format!("0{end}{kind}{end}8{end}");
        if crlf && name.contains('\n') {
            header.push_str(&name.replace('\n', end));
        } else {
            header.push_str(name);
        }
        let codes = std::array::from_fn(|i| {
            [
                format!("{end}1{i}{end}"),
                format!("{end}2{i}{end}"),
                format!("{end}3{i}{end}0"),
            ]
        });
        Self {
            header,
            codes,
            end,
            corners: width / 2,
        }
    }

    fn record(
        &self,
        dst: &mut String,
        mut coordinate: impl FnMut(&mut String, usize) -> fmt::Result,
    ) -> fmt::Result {
        dst.push_str(&self.header);
        for (i, [a, b, c]) in self.codes[..self.corners].iter().enumerate() {
            dst.push_str(a);
            coordinate(dst, 2 * i)?;
            dst.push_str(b);
            coordinate(dst, 2 * i + 1)?;
            dst.push_str(c);
        }
        dst.push_str(self.end);
        Ok(())
    }
}

fn block(name: &str, values: &[f64], width: usize, crlf: bool) -> Result<String, fmt::Error> {
    let layout = Layout::new(name, width, crlf);
    let mut tmp = String::with_capacity(20);
    let mut out = String::with_capacity(18 * values.len());
    // Adjacent strip corners often share a height or an endpoint.
    // Reuse the bytes already emitted in this block. Keep signed zero
    // and NaN payloads distinct. A collision just evicts the older entry.
    let mut recent = [(0u64, 0usize, 0usize); 256];
    for row in values.chunks_exact(width) {
        layout.record(&mut out, |dst, i| {
            let bits = row[i].to_bits();
            let entry = &mut recent[((bits ^ (bits >> 21) ^ (bits >> 44)) & 255) as usize];
            let (previous, start, end) = *entry;
            if previous == bits && start < end {
                dst.extend_from_within(start..end);
            } else {
                let start = dst.len();
                number(dst, &mut tmp, row[i])?;
                *entry = (bits, start, dst.len());
            }
            Ok(())
        })?;
    }
    Ok(out)
}

#[pyfunction]
pub(crate) fn dxf_format(solid: bool) -> PyResult<String> {
    let mut out = String::new();
    Layout::new("{}", if solid { 8 } else { 4 }, false)
        .record(&mut out, |dst, _| dst.write_str("{:.9g}"))
        .map_err(|_| PyValueError::new_err("invalid DXF template"))?;
    Ok(out)
}

#[pyfunction(signature=(name, rows, *, crlf=false, binary=false))]
pub(crate) fn dxf_entities<'py>(
    py: Python<'py>,
    name: &str,
    rows: PyReadonlyArray2<'py, f64>,
    crlf: bool,
    binary: bool,
) -> PyResult<Bound<'py, PyAny>> {
    if binary && !name.is_ascii() {
        return Err(PyValueError::new_err("binary DXF name must be ASCII"));
    }
    let width = rows.shape()[1];
    if !matches!(width, 4 | 8) || !rows.is_c_contiguous() || !rows.is_aligned() {
        return Err(PyValueError::new_err(
            "expected packed DXF rows of width 4 or 8",
        ));
    }
    let text = block(name, rows.as_slice()?, width, crlf)
        .map_err(|_| PyValueError::new_err("invalid DXF coordinate"))?;
    Ok(if binary {
        PyBytes::new(py, text.as_bytes()).into_any()
    } else {
        PyString::new(py, &text).into_any()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_come_from_the_same_rounded_mantissa() {
        let samples = [
            (-0., "-0"),
            (0.0001, "0.0001"),
            (1.0e-5, "1e-05"),
            (10000000.25, "10000000.2"),
            (10000000.75, "10000000.8"),
            (1234567885., "1.23456788e+09"),
            (1234567895., "1.2345679e+09"),
            (0.0001220703125, "0.000122070312"),
            (0.0003662109375, "0.000366210938"),
            (999999999.5, "1e+09"),
            (-f64::from_bits(1), "-4.94065646e-324"),
            (f64::MAX, "1.79769313e+308"),
            (f64::NEG_INFINITY, "-inf"),
            (-f64::NAN, "nan"),
        ];
        let mut scratch = String::new();
        for (x, expected) in samples {
            let mut s = String::new();
            number(&mut s, &mut scratch, x).unwrap();
            assert_eq!(s, expected);
        }
    }

    #[test]
    fn lines_keep_their_terminator() {
        let s = block("A", &[-0., 1., 0.5, 1e-5, 0., 1., 2., 3.], 4, false).unwrap();
        assert_eq!(s, "0\nLINE\n8\nA\n10\n-0\n20\n1\n30\n0\n11\n0.5\n21\n1e-05\n31\n0\n0\nLINE\n8\nA\n10\n0\n20\n1\n30\n0\n11\n2\n21\n3\n31\n0\n");
        let windows = block("A\nB", &[-0., 1., 0.5, 1e-5], 4, true).unwrap();
        assert_eq!(
            windows,
            "0\r\nLINE\r\n8\r\nA\r\nB\r\n10\r\n-0\r\n20\r\n1\r\n30\r\n0\r\n11\r\n0.5\r\n21\r\n1e-05\r\n31\r\n0\r\n"
        );
        assert!(block("A", &[], 8, false).unwrap().is_empty());
        assert!(block("A", &[], 8, true).unwrap().is_empty());
    }
}
