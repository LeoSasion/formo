// SPDX-License-Identifier: GPL-3.0-or-later
//! Crease coverage in the 2D outline union of a rebuilt plane.

use pyo3::prelude::*;
use pyo3::exceptions::PyValueError;

type Point = (f64, f64);
type Segment = (Point, Point);
type Point3 = (f32, f32, f32);

// Qt returns a float dot product. Bound the error even if its compiler fuses
// products and sums; at the predicate boundary the caller uses Qt itself.
fn dot_with_error(a: Point3, b: Point3) -> (f64, f64) {
    let x = f64::from(a.0) * f64::from(b.0);
    let y = f64::from(a.1) * f64::from(b.1);
    let z = f64::from(a.2) * f64::from(b.2);
    let magnitude = x.abs() + y.abs() + z.abs();
    let error = if magnitude.is_finite() && magnitude < f64::from(f32::MAX) {
        magnitude * 1e-6 + 1e-37
    } else {
        f64::INFINITY
    };
    (x + y + z, error)
}

#[pyfunction]
pub(crate) fn coplanar_face_rows(
    normals: Vec<Point3>, centers: Vec<Point3>, origin: Point3, normal: Point3,
    tol: f64,
) -> PyResult<Vec<(usize, i8)>> {
    if normals.len() != centers.len() {
        return Err(PyValueError::new_err("normal and centroid counts differ"));
    }
    let mut out = Vec::new();
    for (i, (n, c)) in normals.into_iter().zip(centers).enumerate() {
        let (alignment, a_err) = dot_with_error(n, normal);
        if alignment.abs() + a_err <= 0.999 {
            continue;
        }
        let delta = (c.0 - origin.0, c.1 - origin.1, c.2 - origin.2);
        let (distance, d_err) = dot_with_error(delta, normal);
        if distance.abs() - d_err >= tol {
            continue;
        }
        let certain = alignment.abs() - a_err > 0.999 && distance.abs() + d_err < tol;
        let winding = if !certain { 0 } else if alignment > 0.0 { 1 } else { -1 };
        out.push((i, winding));
    }
    Ok(out)
}

struct Crease {
    start: Point,
    dx: f64,
    dy: f64,
    cross_limit: f64,
    dot_limit: f64,
}

impl Crease {
    // Match core.cap_rebuild._on_seg2, including its degenerate segments
    // and the inclusive limits for the cross product and projection.
    fn contains(&self, point: Point, tol: f64) -> bool {
        let px = point.0 - self.start.0;
        let py = point.1 - self.start.1;
        if (self.dx * py - self.dy * px).abs() > self.cross_limit {
            return false;
        }
        let dot = px * self.dx + py * self.dy;
        -tol <= dot && dot <= self.dot_limit
    }
}

#[pyfunction]
pub(crate) fn plane_crease_mask(
    edges: Vec<Segment>,
    keep: Vec<Segment>,
    tol: f64,
) -> Vec<bool> {
    let creases: Vec<_> = keep
        .into_iter()
        .map(|(a, b)| {
            let dx = b.0 - a.0;
            let dy = b.1 - a.1;
            Crease {
                start: a,
                dx,
                dy,
                cross_limit: tol * 1.0_f64.max(dx.abs() + dy.abs()),
                dot_limit: dx * dx + dy * dy + tol,
            }
        })
        .collect();
    edges
        .into_iter()
        .map(|(a, b)| {
            let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            creases.iter().any(|crease| {
                crease.contains(mid, tol) && crease.contains(a, tol) && crease.contains(b, tol)
            })
        })
        .collect()
}
