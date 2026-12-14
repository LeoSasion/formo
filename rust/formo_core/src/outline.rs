// SPDX-License-Identifier: GPL-3.0-or-later
//! Ordered contact and containment predicates for projected outlines.
use pyo3::prelude::*;

type XY = [f64; 2];
fn orientation([x, y]: XY, q: XY, r: XY, eps: f64) -> i8 {
    let v = (q[0] - x) * (r[1] - y) - (q[1] - y) * (r[0] - x);
    if v.abs() < eps {
        0
    } else if v > 0. {
        1
    } else {
        -1
    }
}

fn on_segment(p: XY, q: XY, r: XY, eps: f64) -> bool {
    // Keep the first value on ties or unordered comparisons, as Python does.
    (0..2).all(|i| {
        let lo = if r[i] < p[i] { r[i] } else { p[i] };
        let hi = if r[i] > p[i] { r[i] } else { p[i] };
        lo - eps <= q[i] && q[i] <= hi + eps
    })
}

fn outlines_meet(a: &[XY], b: &[XY], eps: f64) -> bool {
    for i in 0..a.len() {
        let p = a[i];
        let s = a[(i + 1) % a.len()];
        let Some(&first) = b.first() else {
            return false;
        };
        let mut q = first;
        let mut o1 = orientation(p, s, first, eps);
        for &t in b.iter().skip(1).chain(b.first()) {
            let o2 = orientation(p, s, t, eps);
            let o3 = orientation(q, t, p, eps);
            let o4 = orientation(q, t, s, eps);
            if (o1 != o2 && o3 != o4)
                || (o1 == 0 && on_segment(p, q, s, eps))
                || (o2 == 0 && on_segment(p, t, s, eps))
                || (o3 == 0 && on_segment(q, p, t, eps))
                || (o4 == 0 && on_segment(q, s, t, eps))
            {
                return true;
            }
            // The next segment starts at t, with the exact same operand order.
            q = t;
            o1 = o2;
        }
    }
    false
}

/// Detect outline contacts for all holes before assigning them to regions.
/// The offset tolerance is an area threshold in orientation tests, and an
/// axis tolerance for collinear segments. Neither is an Euclidean distance.
#[pyfunction]
pub(crate) fn offset_contacts(
    py: Python<'_>,
    holes: Vec<Vec<XY>>,
    regions: Vec<Vec<XY>>,
    eps: f64,
) -> Vec<bool> {
    py.detach(move || {
        holes
            .iter()
            .map(|h| regions.iter().any(|r| outlines_meet(h, r, eps)))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_outlines_may_touch_but_not_cross() {
        let a = [[0., 0.], [3., 0.], [3., 3.], [0., 3.]];
        let b = [[1., 0.], [2., 1.], [1., 1.]];
        assert!(outlines_meet(&a, &b, 1e-6));
        assert!(!outlines_meet(&a, &b.map(|[x, y]| [x, y + 1.]), 1e-6));
    }
}

const TOL: f64 = 1e-7;
type Check = Result<bool, &'static str>;

fn square(x: f64) -> Result<f64, &'static str> {
    // Keep CPython's scalar power rounding (the exponent is not a constant).
    let v = crate::scalar_pow(x, std::hint::black_box(2.0));
    if v.is_infinite() && x.is_finite() {
        return Err("(34, 'Result too large')");
    }
    Ok(v)
}

fn on_edge(p: XY, a: XY, b: XY, tol: f64) -> Check {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let px = p[0] - a[0];
    let py = p[1] - a[1];
    if (dx * py - dy * px).abs() > tol {
        return Ok(false);
    }
    let dot = px * dx + py * dy;
    if dot < -tol {
        return Ok(false);
    }
    Ok(dot <= square(dx)? + square(dy)? + tol)
}

#[pyclass(frozen, module = "formo_core")]
pub(crate) struct Outline2D(Vec<XY>);
impl Outline2D {
    fn strictly_inside(&self, p: XY) -> Check {
        let Some(mut prev) = self.0.last().copied() else {
            return Ok(false);
        };
        let mut inside = false;
        let mut prev_above = prev[1] > p[1];
        for &q in &self.0 {
            if on_edge(p, q, prev, TOL)? {
                return Ok(false);
            }
            let above = q[1] > p[1];
            if above != prev_above {
                let x = q[0] + (prev[0] - q[0]) * (p[1] - q[1]) / (prev[1] - q[1]);
                if p[0] < x {
                    inside = !inside
                }
            }
            prev = q;
            prev_above = above;
        }
        Ok(inside)
    }
    // This intentionally walks the opposite direction to the ray test.
    fn touches(&self, p: XY) -> Check {
        for i in 0..self.0.len() {
            if on_edge(p, self.0[i], self.0[(i + 1) % self.0.len()], TOL)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn all_within(&self, points: &[XY], include_boundary: bool) -> Check {
        for &p in points {
            if !self.strictly_inside(p)? && !(include_boundary && self.touches(p)?) {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn any_within(&self, points: &[XY]) -> Check {
        for &p in points {
            if self.strictly_inside(p)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn checked(value: Check) -> PyResult<bool> {
    value.map_err(pyo3::exceptions::PyOverflowError::new_err)
}

#[pyfunction]
pub(crate) fn projected_on_segment(p: XY, a: XY, b: XY, tol: f64) -> PyResult<bool> {
    checked(on_edge(p, a, b, tol))
}

#[pymethods]
impl Outline2D {
    #[new]
    fn new(points: Vec<XY>) -> Self {
        Self(points)
    }
    fn contains(&self, p: XY) -> PyResult<bool> {
        checked(self.strictly_inside(p))
    }
    #[pyo3(name = "touches")]
    fn touches_point(&self, p: XY) -> PyResult<bool> {
        checked(self.touches(p))
    }
    #[pyo3(signature=(points,*,boundary=false))]
    fn contains_all(&self, py: Python<'_>, points: Vec<XY>, boundary: bool) -> PyResult<bool> {
        checked(py.detach(|| self.all_within(&points, boundary)))
    }
    fn contains_any(&self, py: Python<'_>, points: Vec<XY>) -> PyResult<bool> {
        checked(py.detach(|| self.any_within(&points)))
    }
}
