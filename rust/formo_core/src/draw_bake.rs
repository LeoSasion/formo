// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

use crate::facegeom::{length, normalized_with_length, V3};
use numpy::{PyArray1, PyArray2, PyReadonlyArray1, PyReadonlyArray2};
use pyo3::{exceptions::PyValueError, prelude::*, types::PyBytes};

/// Shade with the same Qt normal and rounding used by the object viewport.
#[pyfunction]
pub fn shade_factors<'py>(
    py: Python<'py>,
    vectors: PyReadonlyArray2<'_, f32>,
    light: [f32; 3],
    hypot: &str,
) -> PyResult<Bound<'py, PyArray1<f64>>> {
    let h = crate::hypot_of(hypot)?;
    let v = vectors.as_array();
    if v.ncols() != 3 {
        return Err(PyValueError::new_err("expected (N,3) normals"));
    }
    let light = V3(light[0], light[1], light[2]);
    let out = py.detach(|| {
        v.rows()
            .into_iter()
            .map(|p| {
                let n = V3(p[0], p[1], p[2]);
                let len = length(n, h);
                if (len as f64) < 1e-9 {
                    0.84375
                } else {
                    let d = normalized_with_length(n, len).dot(light, h).abs() as f64;
                    ((0.62 + 0.38 * d) * 32.0).round_ties_even() / 32.0
                }
            })
            .collect()
    });
    Ok(PyArray1::from_vec(py, out))
}

type Point = [f64; 3];

#[derive(Clone, Copy)]
struct Bounds {
    lo: Point,
    hi: Point,
}

impl Bounds {
    const EMPTY: Self = Self {
        lo: [f64::INFINITY; 3],
        hi: [f64::NEG_INFINITY; 3],
    };

    fn include(&mut self, lo: Point, hi: Point) {
        for axis in 0..3 {
            if lo[axis] <= self.lo[axis] || lo[axis].is_nan() {
                self.lo[axis] = lo[axis];
            }
            if hi[axis] >= self.hi[axis] || hi[axis].is_nan() {
                self.hi[axis] = hi[axis];
            }
        }
    }
}

type Pick<'py> = (
    Bound<'py, PyArray2<f64>>,
    Bound<'py, PyArray2<f64>>,
    Bound<'py, PyArray2<f64>>,
    Bound<'py, PyArray1<i64>>,
);
type BoundsTuple = ((f64, f64, f64), (f64, f64, f64));
type Bake<'py> = (
    Option<Pick<'py>>,
    Bound<'py, PyBytes>,
    Bound<'py, PyBytes>,
    Option<BoundsTuple>,
    Bound<'py, PyBytes>,
);

/// Emit the ordered pick triangles, neutral back triangles, hard edges and
/// local bounds of an array bake. A solid-colour front can use the same
/// triangle walk. Reconstruct the pick endpoints for the bounds as the
/// renderer does, with `v0 + e1/e2` in double precision.
#[pyfunction]
pub fn draw_buffers<'py>(
    py: Python<'py>,
    positions: PyReadonlyArray2<'_, f32>,
    triangles: PyReadonlyArray2<'_, u32>,
    triangle_faces: PyReadonlyArray1<'_, u32>,
    drawn: PyReadonlyArray1<'_, i64>,
    default_back: PyReadonlyArray1<'_, bool>,
    edges: PyReadonlyArray2<'_, i64>,
    hard: PyReadonlyArray1<'_, i64>,
    solid_front: Option<PyReadonlyArray2<'_, f64>>,
) -> PyResult<Bake<'py>> {
    if positions.as_array().ncols() != 3
        || triangles.as_array().ncols() != 3
        || edges.as_array().ncols() != 2
    {
        return Err(PyValueError::new_err("invalid viewport geometry shape"));
    }
    let pos = positions.as_slice()?.as_chunks::<3>().0;
    let tri = triangles.as_slice()?.as_chunks::<3>().0;
    let tri_faces = triangle_faces.as_slice()?;
    let drawn = drawn.as_slice()?;
    let backs = default_back.as_slice()?;
    let edges = edges.as_slice()?.as_chunks::<2>().0;
    let hard = hard.as_slice()?;
    if tri.len() != tri_faces.len() || drawn.len() != backs.len() {
        return Err(PyValueError::new_err("invalid viewport geometry lengths"));
    }
    let front = if let Some(rows) = &solid_front {
        if rows.as_array().dim() != (drawn.len(), 3) {
            return Err(PyValueError::new_err("expected a colour for each face"));
        }
        Some(rows.as_slice()?.as_chunks::<3>().0)
    } else {
        None
    };
    let (v0, e1, e2, owners, back_bytes, edge_bytes, bounds, front_bytes) = py.detach(|| {
        let point = |id: usize| pos.get(id).copied().ok_or("invalid viewport vertex");
        let visible = if drawn.iter().any(|&slot| slot < 0) {
            tri_faces
                .iter()
                .filter(|&&face| drawn.get(face as usize).is_some_and(|&slot| slot >= 0))
                .count()
        } else {
            tri.len()
        };
        let mut v0 = Vec::with_capacity(3 * visible);
        let mut e1 = Vec::with_capacity(3 * visible);
        let mut e2 = Vec::with_capacity(3 * visible);
        let mut owners = Vec::with_capacity(visible);
        let mut back_bytes = Vec::new();
        let mut edge_bytes = Vec::with_capacity(24 * hard.len());
        let mut front_bytes = Vec::with_capacity(if front.is_some() { 72 * visible } else { 0 });
        let mut corners = [Bounds::EMPTY; 3];
        for (&[i, j, k], &face) in tri.iter().zip(tri_faces) {
            let face = face as usize;
            let slot = *drawn.get(face).ok_or("invalid viewport face")?;
            if slot < 0 {
                continue;
            }
            let pts = [point(i as usize)?, point(j as usize)?, point(k as usize)?];
            let [a, b, c] = pts.map(|v| v.map(f64::from));
            let ab = std::array::from_fn::<_, 3, _>(|k| b[k] - a[k]);
            let ac = std::array::from_fn::<_, 3, _>(|k| c[k] - a[k]);
            v0.extend_from_slice(&a);
            e1.extend_from_slice(&ab);
            e2.extend_from_slice(&ac);
            owners.push(slot);
            let b = std::array::from_fn(|k| a[k] + ab[k]);
            let c = std::array::from_fn(|k| a[k] + ac[k]);
            for (bound, p) in corners.iter_mut().zip([a, b, c]) {
                bound.include(p, p);
            }
            if backs[face] {
                for f in pts.into_iter().flatten() {
                    back_bytes.extend_from_slice(&f.to_ne_bytes());
                }
            }
            if let Some(front) = front {
                let rgb = front[face].map(|c| c as f32);
                for p in pts {
                    for f in p.into_iter().chain(rgb) {
                        front_bytes.extend_from_slice(&f.to_ne_bytes());
                    }
                }
            }
        }
        let mut bounds = corners[0];
        for b in &corners[1..] {
            bounds.include(b.lo, b.hi);
        }
        for &i in hard {
            let edge = edges.get(i as usize).ok_or("invalid viewport edge")?;
            for &id in edge {
                let p = point(id as usize)?;
                for f in p {
                    edge_bytes.extend_from_slice(&f.to_ne_bytes());
                }
                let p = p.map(f64::from);
                bounds.include(p, p);
            }
        }
        let bounds = (!owners.is_empty() || !hard.is_empty()).then_some((bounds.lo, bounds.hi));
        Ok::<_, &'static str>((v0, e1, e2, owners, back_bytes, edge_bytes, bounds, front_bytes))
    }).map_err(PyValueError::new_err)?;
    let pick = if owners.is_empty() {
        None
    } else {
        Some((crate::flat3(py, v0)?, crate::flat3(py, e1)?,
              crate::flat3(py, e2)?, PyArray1::from_vec(py, owners)))
    };
    let bounds = bounds.map(|([x0, y0, z0], [x1, y1, z1])| ((x0, y0, z0), (x1, y1, z1)));
    Ok((pick, PyBytes::new(py, &back_bytes), PyBytes::new(py, &edge_bytes), bounds,
        PyBytes::new(py, &front_bytes)))
}
