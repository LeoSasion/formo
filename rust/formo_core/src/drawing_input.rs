// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Preflight the source arrays before looking up a welded drawing plan.
//! Exact packed ndarrays are the normal IGZ inputs. Ask unusual array
//! providers for their own reductions, including their exceptions.

use numpy::{Element, PyArrayDyn, PyArrayMethods, PyUntypedArrayMethods};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyFloat};

fn packed<T: Element, R>(v: &Bound<'_, PyAny>, f: impl FnOnce(&[T]) -> R) -> Option<R> {
    let a = v.cast_exact::<PyArrayDyn<T>>().ok()?;
    if !a.is_aligned() || !a.is_c_contiguous() {
        return None;
    }
    let a = a.try_readonly().ok()?;
    Some(f(a.as_slice().ok()?))
}

fn reduce<'py>(
    v: &Bound<'py, PyAny>,
    op: &str,
    initial: impl IntoPyObject<'py>,
) -> PyResult<Bound<'py, PyAny>> {
    let kw = PyDict::new(v.py());
    kw.set_item("initial", initial)?;
    v.call_method(op, (), Some(&kw))
}

fn reject_ring(rows: &Bound<'_, PyAny>, counts: bool) -> PyResult<bool> {
    let invalid = |n: i64| if counts { n > 2 } else { n <= 0 };
    if let Some(reject) = packed(rows, |a: &[i64]| a.iter().copied().any(invalid))
        .or_else(|| packed(rows, |a: &[i32]| a.iter().any(|&v| invalid(v.into()))))
    {
        return Ok(reject);
    }
    if counts {
        reduce(rows, "max", 0)?.gt(2)
    } else {
        reduce(rows, "min", 1)?.le(0)
    }
}

fn finite_extent<T: Copy + Into<f64>>(points: &[T]) -> Option<f64> {
    let mut extent = 0_f64;
    for &p in points {
        let x = p.into();
        if !x.is_finite() {
            return None;
        }
        extent = extent.max(x.abs());
    }
    Some(extent)
}

/// JSON sources require simple rings before they can use the binary builder.
/// Keep source access in order. An early rejection must not read a later field.
#[pyfunction]
pub(crate) fn drawing_extent(
    source: &Bound<'_, PyAny>,
    simple_rings: bool,
) -> PyResult<Option<f64>> {
    let py = source.py();
    if simple_rings
        && (reject_ring(&source.get_item(pyo3::intern!(py, "counts"))?, true)?
            || reject_ring(&source.get_item(pyo3::intern!(py, "sizes"))?, false)?)
    {
        return Ok(None);
    }
    let pos = source.get_item(pyo3::intern!(py, "pos"))?;
    if let Some(result) =
        packed(&pos, finite_extent::<f64>).or_else(|| packed(&pos, finite_extent::<f32>))
    {
        return Ok(result);
    }
    let float = py.get_type::<PyFloat>();
    let high: f64 = float.call1((reduce(&pos, "max", 0.)?,))?.extract()?;
    let low: f64 = float.call1((reduce(&pos, "min", 0.)?,))?.extract()?;
    let extent = if -low > high { -low } else { high };
    Ok(extent.is_finite().then_some(extent))
}

fn any_flag(flags: &Bound<'_, PyAny>) -> PyResult<bool> {
    if flags.cast_exact::<PyArrayDyn<bool>>().is_ok() {
        // An externally supplied NumPy bool byte need not be canonical 0/1.
        // Inspect the storage as bytes, never as Rust bool references.
        let bytes = flags.call_method1("view", ("u1",))?;
        if let Some(any) = packed(&bytes, |a: &[u8]| a.iter().any(|&x| x != 0)) {
            return Ok(any);
        }
    }
    flags.call_method0("any")?.is_truthy()
}

#[pyfunction]
pub(crate) fn drawing_marked(soft: &Bound<'_, PyAny>, hidden: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(any_flag(soft)? || any_flag(hidden)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_coordinate_participates() {
        assert_eq!(finite_extent::<f64>(&[]), Some(0.));
        assert_eq!(finite_extent(&[0., -5., 4.]), Some(5.));
        assert_eq!(finite_extent(&[2_f32, -3., 1.]), Some(3.));
        assert_eq!(finite_extent(&[3., f64::NAN, 1.]), None);
        assert_eq!(finite_extent(&[f32::NEG_INFINITY]), None);
    }
}
