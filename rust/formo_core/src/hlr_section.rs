// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Section-plane clipping for vector drawings, in input and winding order.

use numpy::{PyArray1, PyArray3, PyArrayMethods, PyReadonlyArray3, PyUntypedArrayMethods};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

type Point = [f64; 3];
type GeometryRows<'py> = (Bound<'py, PyArray3<f64>>, Bound<'py, PyArray1<usize>>);
const EPS: f64 = 1e-9;

fn distance([x, y, z]: Point, [nx, ny, nz, offset]: [f64; 4]) -> f64 {
    x * nx + y * ny + z * nz - offset
}

fn crossing(a: Point, b: Point, da: f64, db: f64) -> Point {
    let t = da / (da - db);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn geometry_rows<'py>(
    py: Python<'py>,
    flat: Vec<f64>,
    rows: Vec<usize>,
    width: usize,
) -> PyResult<GeometryRows<'py>> {
    Ok((
        PyArray1::from_vec(py, flat).reshape([rows.len(), width, 3])?,
        PyArray1::from_vec(py, rows),
    ))
}

#[pyfunction]
pub(crate) fn clip_section_triangles<'py>(
    py: Python<'py>,
    triangles: PyReadonlyArray3<'py, f64>,
    plane: [f64; 4],
    chords_only: bool,
) -> PyResult<(GeometryRows<'py>, GeometryRows<'py>)> {
    if triangles.shape()[1..] != [3, 3] || !triangles.is_c_contiguous() {
        return Err(PyValueError::new_err("expected C-order (N, 3, 3) triangles"));
    }
    let triangles = triangles.as_slice()?.as_chunks::<9>().0;
    let (kept, kept_rows, chords, chord_rows) = py.detach(|| {
        let mut kept = Vec::new();
        let mut kept_rows = Vec::new();
        let mut chords = Vec::new();
        let mut chord_rows = Vec::new();
        for (row, triangle) in triangles.iter().enumerate() {
            let points = triangle.as_chunks::<3>().0;
            let d = std::array::from_fn::<_, 3, _>(|i| distance(points[i], plane));
            let hidden = d.map(|depth| depth > EPS);
            match hidden {
                [false, false, false] => {
                    if !chords_only {
                        kept.extend_from_slice(triangle);
                        kept_rows.push(row);
                    }
                    continue;
                }
                [true, true, true] => continue,
                _ => {}
            }

            // A triangle clipped by one plane has at most four vertices.
            let mut polygon = [[0.0; 3]; 4];
            let mut n = 0;
            for i in 0..3 {
                let j = (i + 1) % 3;
                if !chords_only && d[i] <= EPS {
                    polygon[n] = points[i];
                    n += 1;
                }
                if hidden[i] != hidden[j] {
                    let p = crossing(points[i], points[j], d[i], d[j]);
                    chords.extend(p);
                    if !chords_only {
                        polygon[n] = p;
                        n += 1;
                    }
                }
            }
            chord_rows.push(row);
            for i in 1..n.saturating_sub(1) {
                kept.extend(polygon[0]);
                kept.extend(polygon[i]);
                kept.extend(polygon[i + 1]);
                kept_rows.push(row);
            }
        }
        (kept, kept_rows, chords, chord_rows)
    });
    Ok((
        geometry_rows(py, kept, kept_rows, 3)?,
        geometry_rows(py, chords, chord_rows, 2)?,
    ))
}

#[pyfunction]
pub(crate) fn clip_section_edges<'py>(
    py: Python<'py>,
    edges: PyReadonlyArray3<'py, f64>,
    plane: [f64; 4],
) -> PyResult<GeometryRows<'py>> {
    if edges.shape()[1..] != [2, 3] || !edges.is_c_contiguous() {
        return Err(PyValueError::new_err("expected C-order (N, 2, 3) edges"));
    }
    let edges = edges.as_slice()?.as_chunks::<6>().0;
    let (kept, rows) = py.detach(|| {
        let mut kept = Vec::new();
        let mut rows = Vec::new();
        for (row, edge) in edges.iter().enumerate() {
            let points = edge.as_chunks::<3>().0;
            let (a, b) = (points[0], points[1]);
            let (da, db) = (distance(a, plane), distance(b, plane));
            if da > EPS && db > EPS {
                continue;
            }
            if da <= EPS && db <= EPS {
                kept.extend_from_slice(edge);
            } else {
                let p = crossing(a, b, da, db);
                let (a, b) = if da <= EPS { (a, p) } else { (p, b) };
                kept.extend(a);
                kept.extend(b);
            }
            rows.push(row);
        }
        (kept, rows)
    });
    geometry_rows(py, kept, rows, 2)
}
