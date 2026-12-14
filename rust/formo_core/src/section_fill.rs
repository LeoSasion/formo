// SPDX-License-Identifier: GPL-3.0-or-later
//! Nest closed cut rings by area, box and the original 90% containment rule.
use numpy::{PyReadonlyArray2, PyUntypedArrayMethods};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

type XY = [f64; 2];

struct Ring<'a> {
    pts: &'a [XY],
    lo: XY,
    hi: XY,
    area: f64,
}

impl<'a> Ring<'a> {
    fn new(pts: &'a [XY], area: f64) -> Self {
        let mut lo = pts[0];
        let mut hi = lo;
        for p in pts {
            for k in 0..2 {
                if p[k].is_nan() || p[k] < lo[k] {
                    lo[k] = p[k]
                }
                if p[k].is_nan() || p[k] > hi[k] {
                    hi[k] = p[k]
                }
            }
        }
        Self { pts, lo, hi, area }
    }
    fn inside(&self, [x, y]: XY) -> bool {
        let mut odd = false;
        let mut a = self.pts[0];
        for &b in self.pts.iter().skip(1).chain(self.pts.first()) {
            if (a[1] > y) != (b[1] > y) {
                let cross = a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
                if x < cross {
                    odd = !odd;
                }
            }
            a = b;
        }
        odd
    }
    fn holds(&self, item: &Ring<'_>) -> bool {
        self.area > item.area
            && (0..2).all(|k| self.lo[k] <= item.lo[k] && self.hi[k] >= item.hi[k])
            && item.pts.iter().filter(|&&p| self.inside(p)).count() as f64 / item.pts.len() as f64
                >= 0.9
    }
}

type Parents = Vec<(usize, Option<usize>)>;

fn hierarchy(rings: &[Ring<'_>]) -> Parents {
    let mut result = Vec::with_capacity(rings.len());
    for item in rings {
        let mut parent = None;
        let mut count = 0;
        for (j, r) in rings.iter().enumerate() {
            if r.holds(item) {
                count += 1;
                if parent.is_none_or(|k: usize| r.area < rings[k].area) {
                    parent = Some(j);
                }
            }
        }
        result.push((count, parent))
    }
    result
}

/// The caller retains the original per-ring NumPy dot products for area.
#[pyfunction]
pub(crate) fn section_nesting(
    py: Python<'_>,
    xy: PyReadonlyArray2<'_, f64>,
    sizes: Vec<usize>,
    areas: Vec<f64>,
) -> PyResult<Parents> {
    let invalid = || PyValueError::new_err("invalid section rings");
    if xy.shape()[1] != 2 || !xy.is_c_contiguous() || sizes.len() != areas.len() {
        return Err(invalid());
    }
    let mut points = xy.as_slice()?.as_chunks::<2>().0;
    let mut rings = Vec::with_capacity(sizes.len());
    for (n, area) in sizes.into_iter().zip(areas) {
        if n == 0 || n > points.len() {
            return Err(invalid());
        }
        let (pts, rest) = points.split_at(n);
        rings.push(Ring::new(pts, area));
        points = rest;
    }
    if !points.is_empty() {
        return Err(invalid());
    }
    Ok(py.detach(|| hierarchy(&rings)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_of_equal_areas() {
        let src = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        let mut inside = [[0.1, 0.8]; 10];
        inside[9] = [1., 0.8];
        assert_eq!(
            hierarchy(&[
                Ring::new(&src, 1.),
                Ring::new(&inside, 0.1),
                Ring::new(&src, 1.)
            ]),
            [(0, None), (2, Some(0)), (0, None)]
        );
    }
}

/// Triangulate all section groups, retaining the exact Earcut order for
/// each group. Each entry gives the size of its outline, then its holes.
#[pyfunction]
pub(crate) fn section_triangles<'py>(
    py: Python<'py>,
    xy: PyReadonlyArray2<'py, f64>,
    groups: Vec<Vec<usize>>,
) -> PyResult<Bound<'py, numpy::PyArray2<usize>>> {
    use numpy::{PyArray1, PyArrayMethods};
    let invalid = || PyValueError::new_err("invalid section groups");
    if xy.shape()[1] != 2 || !xy.is_c_contiguous() {
        return Err(invalid());
    }
    let mut available = xy.shape()[0];
    for sizes in &groups {
        if sizes.is_empty() {
            return Err(invalid());
        }
        for &n in sizes {
            if n < 3 || n > available {
                return Err(invalid());
            }
            available -= n;
        }
    }
    if available != 0 {
        return Err(invalid());
    }
    let points: Vec<_> = xy
        .as_slice()?
        .chunks_exact(2)
        .map(|p| (p[0], p[1]))
        .collect();
    let tris = py.detach(|| {
        let mut tris = Vec::new();
        let mut start = 0;
        let mut holes = Vec::new();
        for sizes in groups {
            let mut total = sizes[0];
            holes.clear();
            for size in &sizes[1..] {
                holes.push(total);
                total += size;
            }
            let end = start + total;
            for tri in crate::earcut::earcut(&points[start..end], &holes) {
                tris.push(tri.map(|k| start + k));
            }
            start = end;
        }
        tris
    });
    let n = tris.len();
    Ok(PyArray1::from_vec(py, tris.into_flattened()).reshape([n, 3])?)
}

type Crossings<'py> = (Bound<'py, numpy::PyArray2<f64>>, Vec<usize>);

/// Directed edge endpoints and their two original NumPy projections.
/// A vertex lies on the non-positive side. Keep each ring's hit order
/// so the caller can use the original dot-product reduction per line.
#[pyfunction]
pub(crate) fn hatch_crossings<'py>(
    py: Python<'py>,
    edges: PyReadonlyArray2<'py, f64>,
    levels: Vec<f64>,
) -> PyResult<Crossings<'py>> {
    use numpy::PyArrayMethods;
    if edges.shape()[1] != 6 || !edges.is_c_contiguous() {
        return Err(PyValueError::new_err(
            "expected hatch segments and projections",
        ));
    }
    let rows = edges.as_slice()?.as_chunks::<6>().0;
    let (points, starts) = py.detach(|| {
        let mut points = Vec::new();
        let mut starts = Vec::with_capacity(levels.len() + 1);
        starts.push(0);
        for s in levels {
            for &[ax, ay, bx, by, pa, pb] in rows {
                let (sa, sb) = (pa - s, pb - s);
                if (sa > 0.) != (sb > 0.) {
                    let t = sa / (sa - sb);
                    points.push([ax + (bx - ax) * t, ay + (by - ay) * t]);
                }
            }
            starts.push(points.len());
        }
        (points, starts)
    });
    let count = points.len();
    let xy = numpy::PyArray1::from_vec(py, points.into_flattened());
    Ok((xy.reshape([count, 2])?, starts))
}
