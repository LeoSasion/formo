// SPDX-License-Identifier: GPL-3.0-or-later
//! Sparse edge paint follows the same vertex map as the geometry.
//! JSON keeps the original row. Older binary blocks only name endpoints.

use crate::weld::{checked_cell, within_weld, CellMap};
use numpy::{Element, PyReadonlyArray1, PyReadonlyArray2};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};
use std::collections::HashMap;

type Point = [f64; 3];
type Changes = Vec<(usize, Point, Point)>;

fn invalid() -> PyErr {
    PyValueError::new_err("Invalid edge paint weld map.")
}

fn indexed_rows<T: Element + Copy + Into<f64>>(
    original: PyReadonlyArray2<'_, T>,
    inverse: &[i64],
    vertices: &[Point],
    painted: &[[i64; 2]],
) -> PyResult<Changes> {
    let original = original.as_array();
    if original.dim() != (inverse.len(), 3) {
        return Err(invalid());
    }
    let mut result = Vec::new();
    for (i, &edge) in painted.iter().enumerate() {
        // The same coordinate may have distinct representatives if another
        // point claimed its cell between two uses. Follow each actual row.
        let ends = edge.map(|id| id as usize);
        let point = |j| {
            vertices
                .get(*inverse.get(j).ok_or_else(invalid)? as usize)
                .copied()
                .ok_or_else(invalid)
        };
        let pair = [point(ends[0])?, point(ends[1])?];
        if pair
            .iter()
            .enumerate()
            .any(|(j, p)| (0..3).any(|k| original[[ends[j], k]].into() != p[k]))
        {
            result.push((i, pair[0], pair[1]));
        }
    }
    Ok(result)
}

#[pyfunction]
pub fn welded_paint_rows(
    original: &Bound<'_, PyAny>,
    inverse: PyReadonlyArray1<'_, i64>,
    vertices: PyReadonlyArray2<'_, f64>,
    painted: PyReadonlyArray2<'_, i64>,
) -> PyResult<Changes> {
    use numpy::PyUntypedArrayMethods;
    if vertices.shape()[1] != 3
        || !vertices.is_c_contiguous()
        || painted.shape()[1] != 2
        || !painted.is_c_contiguous()
    {
        return Err(invalid());
    }
    let ids = inverse.as_slice()?;
    let vertices = vertices.as_slice()?.as_chunks::<3>().0;
    let rows = painted.as_slice()?.as_chunks::<2>().0;
    if let Ok(pos) = original.extract::<PyReadonlyArray2<'_, f32>>() {
        return indexed_rows(pos, ids, vertices, rows);
    }
    indexed_rows(
        original.extract::<PyReadonlyArray2<'_, f64>>()?,
        ids,
        vertices,
        rows,
    )
}

type Grid = CellMap<Option<usize>>;

// The old writer kept double-precision stamps after writing welded
// float32 positions. Only repair a missing cell when there is one possible
// representative under the loader's original strict distance test.
fn unique(point: Point, grid: &Grid, vertices: &[Point], scale: f64, tol2: f64) -> Option<usize> {
    let p = point.map(|n| n as f32);
    let k = checked_cell(&p, scale)?;
    // A valid old stamp has priority over a rounded coordinate. The
    // float32 point may fall across a half-cell boundary in another edge.
    if let Some(&hit) = grid.get(&crate::weld_cell::cell(&point, scale)) {
        return hit;
    }
    let mut hit = None;
    for dx in -1..=1i64 {
        for dy in -1..=1i64 {
            for dz in -1..=1i64 {
                let key = (
                    k.0.wrapping_add(dx),
                    k.1.wrapping_add(dy),
                    k.2.wrapping_add(dz),
                );
                if let Some(&found) = grid.get(&key) {
                    let i = found?;
                    if (key == k || within_weld(p, vertices[i].map(|n| n as f32), tol2))
                        && hit.replace(i).is_some()
                    {
                        return None;
                    }
                }
            }
        }
    }
    hit
}

fn pair(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

#[pyfunction]
pub fn binary_paint_rows(
    vertices: PyReadonlyArray2<'_, f64>,
    edges: &Bound<'_, PyAny>,
    inverse: PyReadonlyArray1<'_, i64>,
    painted: &Bound<'_, PyList>,
    scale: f64,
    tol2: f64,
) -> PyResult<Changes> {
    use numpy::PyUntypedArrayMethods;
    if vertices.shape()[1] != 3 || !vertices.is_c_contiguous() {
        return Err(invalid());
    }
    let points = vertices.as_slice()?.as_chunks::<3>().0;
    let ids = inverse.as_slice()?;
    if let Ok(edges) = edges.extract::<PyReadonlyArray2<'_, i32>>() {
        return recover(points, edges, ids, painted, scale, tol2);
    }
    recover(
        points,
        edges.extract::<PyReadonlyArray2<'_, i64>>()?,
        ids,
        painted,
        scale,
        tol2,
    )
}

fn recover<T: Element + Copy + Into<i64>>(
    points: &[Point],
    edges: PyReadonlyArray2<'_, T>,
    ids: &[i64],
    painted: &Bound<'_, PyList>,
    scale: f64,
    tol2: f64,
) -> PyResult<Changes> {
    use numpy::PyUntypedArrayMethods;
    if edges.shape()[1] != 2 || !edges.is_c_contiguous() {
        return Err(invalid());
    }
    // Use the block's explicit edges, just as the eager builder does.
    // A side implied later by a face cannot prove a legacy paint stamp.
    let mapped = edges.as_slice()?.as_chunks::<2>().0.iter().map(|edge| {
        let vertex = |i: T| {
            let id = *ids.get(i.into() as usize).ok_or_else(invalid)? as usize;
            if id < points.len() {
                Ok(id)
            } else {
                Err(invalid())
            }
        };
        Ok::<_, PyErr>((vertex(edge[0])?, vertex(edge[1])?))
    });
    let mut ordered = mapped.clone();
    let mut grid = None;
    let mut result = Vec::new();
    let mut pairs = HashMap::new();
    'rows: for (i, row) in painted.iter().enumerate() {
        let Ok(row) = row.cast::<PyDict>() else {
            continue;
        };
        let point = |k: &str| row.get_item(k).ok().flatten()?.extract::<Point>().ok();
        let (Some(a), Some(b)) = (point("a"), point("b")) else {
            continue;
        };
        // Normal archives stamp existing positions in edge order. Verify
        // them in one scan without a second vertex table or an edge copy.
        if grid.is_none() {
            for edge in ordered.by_ref() {
                let (l, r) = edge?;
                if (a == points[l] && b == points[r]) || (a == points[r] && b == points[l]) {
                    continue 'rows;
                }
            }
        }
        let grid = grid.get_or_insert_with(|| {
            let mut lookup = Grid::with_capacity_and_hasher(points.len(), Default::default());
            for (j, p) in points.iter().enumerate() {
                if let Some(k) = checked_cell(&p.map(|n| n as f32), scale) {
                    lookup.entry(k).and_modify(|v| *v = None).or_insert(Some(j));
                }
            }
            lookup
        });
        let (Some(l), Some(r)) = (
            unique(a, grid, points, scale, tol2),
            unique(b, grid, points, scale, tol2),
        ) else {
            continue;
        };
        if l != r && (a != points[l] || b != points[r]) {
            pairs.insert(pair(l, r), false);
            result.push((i, l, r));
        }
    }
    if result.is_empty() {
        return Ok(Vec::new());
    }
    for edge in mapped {
        let (a, b) = edge?;
        if let Some(found) = pairs.get_mut(&pair(a, b)) {
            *found = true;
        }
    }
    Ok(result
        .into_iter()
        .filter(|&(_, a, b)| pairs[&pair(a, b)])
        .map(|(i, a, b)| (i, points[a], points[b]))
        .collect())
}
