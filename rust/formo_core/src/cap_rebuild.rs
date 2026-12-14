// SPDX-License-Identifier: GPL-3.0-or-later
//! Crease coverage in the 2D outline union of a rebuilt plane.

use pyo3::prelude::*;
use pyo3::exceptions::PyValueError;

type Point = (f64, f64);
type Segment = (Point, Point);
type Point3 = (f32, f32, f32);

use crate::facegeom::dot_with_error;

#[pyfunction]
pub(crate) fn coplanar_face_rows(
    normals: Vec<Point3>, centers: Vec<Point3>, origin: Point3, normal: Point3,
    tol: f64,
) -> PyResult<Vec<(usize, i8)>> {
    Ok(PlaneFaces::new(normals, centers)?.candidates(origin, normal, tol))
}

/// Immutable face geometry shared by all plane queries on one scope.
#[pyclass(frozen)]
pub(crate) struct PlaneFaces {
    normals: Vec<Point3>,
    centers: Vec<Point3>,
}

#[pymethods]
impl PlaneFaces {
    #[new]
    fn new(normals: Vec<Point3>, centers: Vec<Point3>) -> PyResult<Self> {
        if normals.len() != centers.len() {
            return Err(PyValueError::new_err("normal and centroid counts differ"));
        }
        Ok(Self { normals, centers })
    }

    fn candidates(&self, origin: Point3, normal: Point3, tol: f64) -> Vec<(usize, i8)> {
        coplanar(&self.normals, &self.centers, origin, normal, tol, false)
    }

    fn covering(&self, origin: Point3, normal: Point3, tol: f64) -> Vec<(usize, i8)> {
        coplanar(&self.normals, &self.centers, origin, normal, tol, true)
    }
}

fn coplanar(
    normals: &[Point3], centers: &[Point3], origin: Point3, normal: Point3, tol: f64,
    inclusive: bool,
) -> Vec<(usize, i8)> {
    let mut out = Vec::new();
    for (i, (&n, &c)) in normals.iter().zip(centers).enumerate() {
        let (alignment, a_err) = dot_with_error(n, normal);
        let upper = alignment.abs() + a_err;
        if upper < 0.999 || (!inclusive && upper == 0.999) {
            continue;
        }
        let delta = (c.0 - origin.0, c.1 - origin.1, c.2 - origin.2);
        let (distance, d_err) = dot_with_error(delta, normal);
        let lower = distance.abs() - d_err;
        if lower > tol || (!inclusive && lower == tol) {
            continue;
        }
        let certain = alignment.abs() - a_err > 0.999 && distance.abs() + d_err < tol;
        let winding = if !certain { 0 } else if alignment > 0.0 { 1 } else { -1 };
        out.push((i, winding));
    }
    out
}

/// Ordered endpoints for a single rebuild scope. A plane may touch the
/// same set of edges several times, until a rebuild replaces some faces.
#[pyclass(frozen)]
pub(crate) struct PlaneEdges {
    rows: Vec<(Point3, Point3)>,
}

#[pymethods]
impl PlaneEdges {
    #[new]
    fn new(rows: Vec<(Point3, Point3)>) -> Self {
        Self { rows }
    }

    /// The bool is false only when the caller must check the endpoints
    /// with Qt. This keeps the strict comparison even at a rounding boundary.
    fn candidates(&self, origin: Point3, normal: Point3, tol: f64) -> Vec<(usize, bool)> {
        let on_plane = |p: Point3| {
            let delta = (p.0 - origin.0, p.1 - origin.1, p.2 - origin.2);
            let (distance, error) = dot_with_error(delta, normal);
            if distance.abs() - error >= tol {
                None
            } else {
                Some(distance.abs() + error < tol)
            }
        };
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(row, &(a, b))| {
                let a = on_plane(a)?;
                let b = on_plane(b)?;
                Some((row, a && b))
            })
            .collect()
    }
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
