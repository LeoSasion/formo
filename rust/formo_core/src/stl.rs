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
