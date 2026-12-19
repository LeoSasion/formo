// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

use numpy::PyReadonlyArray2;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use rayon::prelude::*;
use std::cmp::Ordering;

type Point = [f64; 3];
type Bounds = (Point, Point);

/// A point index shared by all the original edges and their new sub-edges.
#[pyclass(frozen)]
pub struct JunctionIndex {
    points: Vec<Point>,
    axes: [Axis; 3],
    tolerance: f64,
    sum_order: usize,
}

#[pymethods]
impl JunctionIndex {
    #[new]
    fn new(points: PyReadonlyArray2<'_, f64>, tolerance: f64, sum_order: usize) -> PyResult<Self> {
        let points = points.as_array();
        if points.ncols() != 3 || sum_order > 2 {
            return Err(PyValueError::new_err("expected 3D points and a dot product order"));
        }
        if !tolerance.is_finite() || tolerance < 0.0 {
            return Err(PyValueError::new_err("expected a finite nonnegative tolerance"));
        }
        let points = super::rows3(&points);
        // Stitching orders the resulting IDs itself. Keep its existing
        // in-place sort, without paying for stable ties on all three axes.
        let axes = build_axes(&points, false);
        Ok(Self { points, axes, tolerance, sum_order })
    }

    /// Make Faces has points but no shared vertex IDs until the split.
    /// Construct this way to keep input order among equal coordinates.
    #[staticmethod]
    fn from_corners(py: Python<'_>, points: Vec<Point>, tolerance: f64) -> PyResult<Self> {
        if !tolerance.is_finite() || tolerance < 0.0 {
            return Err(PyValueError::new_err("expected a finite nonnegative tolerance"));
        }
        if points.iter().flatten().any(|x| !x.is_finite()) {
            return Err(PyValueError::new_err("Non-finite corner"));
        }
        let axes = py.detach(|| build_axes(&points, true));
        Ok(Self { points, axes, tolerance, sum_order: 0 })
    }

    /// Rows examined and accepted IDs, in the order used for the first split.
    #[pyo3(signature = (a, b, *, omit_endpoints=false))]
    fn corners(&self, a: Point, b: Point, omit_endpoints: bool) -> PyResult<(usize, Vec<usize>)> {
        corner_rows(&self.points, &self.axes, a, b, self.tolerance, omit_endpoints)
            .map_err(PyValueError::new_err)
    }

    /// Ordered (edge row, vertices) chains. No rejected pairs cross into Python.
    #[pyo3(signature = (ends, scope=None))]
    fn scan(
        &self, py: Python<'_>, ends: PyReadonlyArray2<'_, usize>, scope: Option<Bounds>,
    ) -> PyResult<Vec<(usize, Vec<usize>)>> {
        let ends = ends.as_array();
        if ends.ncols() != 2 || ends.iter().any(|&i| i >= self.points.len()) {
            return Err(PyValueError::new_err("invalid junction edge endpoints"));
        }
        let ends: Vec<_> = ends.rows().into_iter().map(|row| (row[0], row[1])).collect();
        let hits: Vec<_> = py.detach(|| ends.par_iter().map(|&(i, j)| self.hits(i, j, scope)).collect());
        Ok(hits.into_iter().enumerate().filter(|(_, chain)| !chain.is_empty()).collect())
    }

    /// New sub-edges use the old matrix-vector projection on these local rows.
    fn candidates(&self, i: usize, j: usize) -> PyResult<Vec<usize>> {
        if i >= self.points.len() || j >= self.points.len() {
            return Err(PyValueError::new_err("invalid junction edge endpoints"));
        }
        let mut rows: Vec<_> = self.point_rows(i, j, None).into_iter().flatten().collect();
        rows.sort_unstable();
        Ok(rows)
    }
}

impl JunctionIndex {
    fn point_rows(
        &self, i: usize, j: usize, scope: Option<Bounds>,
    ) -> Option<impl Iterator<Item = usize> + '_> {
        let (a, b) = (self.points[i], self.points[j]);
        if a.iter().chain(&b).any(|x| !x.is_finite()) {
            return None;
        }
        let min: Point = std::array::from_fn(|k| a[k].min(b[k]));
        let max: Point = std::array::from_fn(|k| a[k].max(b[k]));
        if let Some((lo, hi)) = scope {
            if (0..3).any(|k| !(max[k] >= lo[k] && min[k] <= hi[k])) {
                return None;
            }
        }
        let lo: Point = std::array::from_fn(|k| min[k] - self.tolerance);
        let hi: Point = std::array::from_fn(|k| max[k] + self.tolerance);
        // Visit only the shortest of the three axis intervals. The other
        // coordinates must still pass their exact inclusive box bounds.
        let endpoint_count = 1 + usize::from(i != j);
        let near = narrowest(&self.axes, lo, hi, endpoint_count);
        Some(near.iter().filter_map(move |&(_, k)| {
            let p = self.points[k];
            (k != i && k != j && (0..3).all(|d| p[d] >= lo[d] && p[d] <= hi[d])).then_some(k)
        }))
    }

    fn dot(&self, a: Point, b: Point) -> f64 {
        let (x, y, z) = (a[0] * b[0], a[1] * b[1], a[2] * b[2]);
        // The previous three-term NumPy reduction can finish on a different
        // lane depending on its SIMD build. Match that order at cutoffs.
        match self.sum_order {
            0 => (x + y) + z,
            1 => (x + z) + y,
            _ => (y + z) + x,
        }
    }

    fn hits(&self, i: usize, j: usize, scope: Option<Bounds>) -> Vec<usize> {
        let (a, b) = (self.points[i], self.points[j]);
        let seg = std::array::from_fn(|k| b[k] - a[k]);
        let l2 = self.dot(seg, seg);
        let tol2 = self.tolerance * self.tolerance;
        if !(l2 > tol2) {
            return Vec::new();
        }
        let t_min = self.tolerance / l2.sqrt();
        let mut hits = Vec::new();
        for row in self.point_rows(i, j, scope).into_iter().flatten() {
            let rel = std::array::from_fn(|k| self.points[row][k] - a[k]);
            let t = self.dot(rel, seg) / l2;
            if t > t_min && t < 1.0 - t_min {
                let d = std::array::from_fn(|k| rel[k] - seg[k] * t);
                if self.dot(d, d) < tol2 {
                    hits.push((t, row));
                }
            }
        }
        hits.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        hits.into_iter().map(|(_, row)| row).collect()
    }
}

type Axis = Vec<(f64, usize)>;

fn build_axes(points: &[Point], stable: bool) -> [Axis; 3] {
    std::array::from_fn(|k| {
        let mut axis: Axis = points.iter().enumerate()
            .filter(|(_, p)| p.iter().all(|x| x.is_finite()))
            .map(|(i, p)| (p[k], i)).collect();
        if stable {
            // Python sorted treats positive and negative zero as ties.
            axis.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
        } else {
            axis.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        }
        axis
    })
}

fn narrowest(axes: &[Axis; 3], lo: Point, hi: Point, skip: usize) -> &[(f64, usize)] {
    let slice = |k: usize| {
        let axis = &axes[k];
        let start = axis.partition_point(|&(x, _)| x < lo[k]);
        let end = axis.partition_point(|&(x, _)| x <= hi[k]);
        &axis[start..end]
    };
    let mut near = slice(0);
    for k in 1..3 {
        if near.len() <= skip {
            return &[];
        }
        let other = slice(k);
        if other.len() < near.len() {
            near = other;
        }
    }
    near
}

fn corner_rows(
    points: &[Point],
    axes: &[Axis; 3],
    a: Point,
    b: Point,
    eps: f64,
    omit_endpoints: bool,
) -> Result<(usize, Vec<usize>), &'static str> {
    if !a.iter().chain(&b).all(|x| x.is_finite()) {
        return Err("Non-finite edge");
    }
    let lo: Point = std::array::from_fn(|k| a[k].min(b[k]) - eps);
    let hi: Point = std::array::from_fn(|k| a[k].max(b[k]) + eps);
    let window = narrowest(axes, lo, hi, 0);
    let rows = window
        .iter()
        .filter_map(|&(_, k)| {
            let p = points[k];
            if omit_endpoints && (p == a || p == b) {
                return None;
            }
            (0..3).all(|d| p[d] >= lo[d] && p[d] <= hi[d]).then_some(k)
        })
        .collect();
    Ok((window.len(), rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_axis_breaks_ties_and_preserves_order_at_signed_zero() {
        let points = [[0., 2., 0.], [-0., 1., 0.], [0., 1., 0.]];
        let axes = build_axes(&points, true);
        let rows = |skip| corner_rows(&points, &axes, points[0], points[1], 0., skip);
        assert_eq!(rows(false), Ok((3, vec![0, 1, 2])));
        assert_eq!(rows(true), Ok((3, vec![])));
    }

    #[test]
    fn inclusive_slab_and_nonfinite_edge() {
        let a = [0.; 3];
        let points = [[0., 1e-4, 0.], [0., -1e-4, 0.], [0., 1.01e-4, 0.]];
        let axes = build_axes(&points, true);
        assert_eq!(corner_rows(&points, &axes, a, a, 1e-4, true), Ok((2, vec![1, 0])));
        assert!(corner_rows(&points, &axes, a, [f64::NAN, 0., 1.], 0., false).is_err());
    }
}
