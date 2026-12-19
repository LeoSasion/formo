// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

use crate::facegeom::{length, V3};
use crate::hypot_of;
use numpy::{PyReadonlyArray2, PyReadonlyArray3};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyBytes;

/// Binary STL records in triangle order. Coordinates are scaled in f64
/// before they are written as f32, just as in the Python exporter.
#[pyfunction]
pub fn binary_facets<'py>(
    py: Python<'py>,
    points: PyReadonlyArray3<'py, f32>,
    scale: f64,
    hypot: Option<&str>,
    qt_normals: Option<PyReadonlyArray2<'py, f32>>,
) -> PyResult<Bound<'py, PyBytes>> {
    let points = points.as_array();
    let n = points.shape()[0];
    let qt_normals = qt_normals.as_ref().map(|a| a.as_array());
    let hypot = hypot.map(hypot_of).transpose()?;
    if points.shape()[1..] != [3, 3]
        || (hypot.is_none() && qt_normals.as_ref().map(|a| a.shape()) != Some(&[n, 3]))
    {
        return Err(PyValueError::new_err("Expected triangles and a Qt normal or arithmetic mode"));
    }
    let bytes = py.detach(|| {
        let mut out = Vec::with_capacity(n * 50);
        for i in 0..n {
            let point = |j| V3(points[[i, j, 0]], points[[i, j, 1]], points[[i, j, 2]]);
            let (a, b, c) = (point(0), point(1), point(2));
            let normal = if let Some(h) = hypot {
                let cross = b.sub(a).cross(c.sub(a), h);
                let norm = length(cross, h);
                if (norm as f64) > 1e-12 { cross.div(norm) } else { V3(0.0, 0.0, 0.0) }
            } else {
                let supplied = qt_normals.as_ref().unwrap();
                V3(supplied[[i, 0]], supplied[[i, 1]], supplied[[i, 2]])
            };
            for v in [normal.0, normal.1, normal.2] {
                out.extend_from_slice(&v.to_le_bytes());
            }
            for V3(x, y, z) in [a, b, c] {
                for v in [x, y, z] {
                    let scaled = (v as f64) * scale;
                    if !scaled.is_finite() || scaled.abs() > f32::MAX as f64 {
                        return Err("STL contains a coordinate outside the supported range");
                    }
                    out.extend_from_slice(&(scaled as f32).to_le_bytes());
                }
            }
            out.extend_from_slice(&[0, 0]);
        }
        Ok(out)
    }).map_err(PyValueError::new_err)?;
    Ok(PyBytes::new(py, &bytes))
}

/// Binary STL stores three untrusted normal components, three xyz corners
/// and an attribute word. Only the nine corner coordinates enter the mesh.
fn scaled_triangle(record: &[u8; 50], scale: f64) -> Result<([f64; 9], [f64; 3]), &'static str> {
    let mut xyz = [0.; 9];
    for (v, word) in xyz.iter_mut().zip(record[12..48].as_chunks::<4>().0) {
        *v = f64::from(f32::from_le_bytes(*word)) * scale;
        if !v.is_finite() || v.abs() > f32::MAX as f64 {
            return Err("STL contains a coordinate outside the supported range");
        }
    }
    let [x, y, z, bx, by, bz, cx, cy, cz] = xyz;
    let (u, v, w) = (bx - x, by - y, bz - z);
    let (p, q, r) = (cx - x, cy - y, cz - z);
    Ok((xyz, [v * r - w * q, w * p - u * r, u * q - v * p]))
}

fn non_degenerate([x, y, z]: [f64; 3]) -> PyResult<bool> {
    const EPS: f64 = 1e-12;
    const SQUARED: f64 = EPS * EPS;
    // The f32 range check leaves plenty of headroom to square the cross
    // product in f64. At the cutoff the three squares and two additions
    // can round differently from CPython's compensated math.hypot.
    let norm2 = x * x + y * y + z * z;
    if (norm2 - SQUARED).abs() > 16. * f64::EPSILON * SQUARED {
        return Ok(norm2 > SQUARED);
    }
    Python::attach(|py| {
        let norm: f64 = py.import("math")?.call_method1("hypot", (x, y, z))?.extract()?;
        Ok(norm > EPS)
    })
}

type Block<'py> = (Bound<'py, numpy::PyArray2<f64>>, Option<[[f64; 3]; 2]>);

/// Collect the bounds of accepted facets while decoding. Keep f64 until
/// the caller has measured the whole file and applied its survey offset.
#[pyfunction]
pub fn binary_stl_points<'py>(
    py: Python<'py>,
    data: &Bound<'py, PyAny>,
    scale: f64,
) -> PyResult<Block<'py>> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(PyValueError::new_err("STL unit scale must be a positive finite number"));
    }
    let bytes = data.cast::<PyBytes>()
        .map_err(|_| pyo3::exceptions::PyTypeError::new_err("STL binary data must be bytes"))?
        .as_bytes();
    let (points, bounds) = py.detach(|| {
        let (records, tail) = bytes.as_chunks::<50>();
        let mut out = Vec::with_capacity(records.len() * 9);
        let mut bounds = [[0.; 3]; 2];
        for record in records {
            let (xyz, cross) = scaled_triangle(record, scale).map_err(PyValueError::new_err)?;
            if non_degenerate(cross)? {
                if out.is_empty() {
                    bounds = [[xyz[0], xyz[1], xyz[2]]; 2];
                }
                for &corner in xyz.as_chunks::<3>().0 {
                    crate::include_position(&mut bounds, corner);
                }
                out.extend(xyz);
            }
        }
        if !tail.is_empty() {
            return Err(PyValueError::new_err("STL binary facet data is truncated"));
        }
        let bounds = (!out.is_empty()).then_some(bounds);
        Ok((out, bounds))
    })?;
    Ok((crate::flat3(py, points)?, bounds))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_ignores_metadata_and_scales_before_cross() {
        let mut record = [255u8; 50];
        for (p, w) in [1f32, 1., 0., 3., 1., 0., 1., 7., 0.]
            .iter()
            .zip(record[12..48].as_chunks_mut::<4>().0)
        {
            w.copy_from_slice(&p.to_le_bytes());
        }
        let (points, cross) = scaled_triangle(&record, 0.5).unwrap();
        assert_eq!(points, [0.5, 0.5, 0., 1.5, 0.5, 0., 0.5, 3.5, 0.]);
        assert_eq!(cross, [0., 0., 3.]);
        assert!(scaled_triangle(&[255; 50], 1.).is_err());
        record[44..48].copy_from_slice(&f32::MAX.to_le_bytes());
        assert!(scaled_triangle(&record, 1.).is_ok());
        assert!(scaled_triangle(&record, 1. + f64::EPSILON).is_err());
    }
}
