// SPDX-License-Identifier: GPL-3.0-or-later
//! Restore the earliest flagged source edge that covers a boolean result edge.
use crate::instances::PlaceBvh;
use pyo3::{exceptions::PyValueError, prelude::*};

type Point = [f64; 3];
type Segment = [Point; 2];

struct Source {
    a: Point,
    d: Point,
    len2: f64,
    lo: Point,
    hi: Point,
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
impl Source {
    fn new([a, b]: Segment) -> Self {
        let d = sub(b, a);
        Self {
            a,
            d,
            len2: dot(d, d).max(1e-300),
            lo: std::array::from_fn(|i| a[i].min(b[i])),
            hi: std::array::from_fn(|i| a[i].max(b[i])),
        }
    }
    fn off2(&self, p: Point) -> f64 {
        let s = (dot(sub(p, self.a), self.d) / self.len2).clamp(0., 1.);
        let q: Point = std::array::from_fn(|i| self.a[i] + s * self.d[i] - p[i]);
        dot(q, q)
    }
}

struct Query {
    row: Segment,
    lo: Point,
    hi: Point,
    tol2: f64,
}

impl Query {
    fn new([a, b]: Segment, tol: f64) -> Self {
        Self {
            row: [a, b],
            lo: std::array::from_fn(|i| a[i].min(b[i]) + tol),
            hi: std::array::from_fn(|i| a[i].max(b[i]) - tol),
            tol2: tol * tol,
        }
    }
    fn covers(&self, lo: Point, hi: Point) -> bool {
        (0..3).all(|i| lo[i] <= self.lo[i] && hi[i] >= self.hi[i])
    }
    fn hits(&self, s: &Source) -> bool {
        self.covers(s.lo, s.hi) && self.row.iter().all(|&p| s.off2(p) <= self.tol2)
    }
}

fn tolerance(input: &[Segment], rel: f64) -> f64 {
    let mut scale = 1.0_f64;
    for &x in input.iter().flatten().flatten() {
        if x.is_nan() {
            return rel;
        }
        scale = scale.max(x.abs());
    }
    scale * rel
}

fn match_edges(source: &[Segment], target: &[Segment], rel: f64) -> Vec<i64> {
    if source.is_empty() || target.is_empty() {
        return vec![-1; target.len()];
    }
    let tol = tolerance(source, rel);
    let flags: Vec<_> = source.iter().copied().map(Source::new).collect();
    let index = PlaceBvh::from_boxes(flags.iter().enumerate().map(|(i, s)| (i, s.lo, s.hi)));
    target
        .iter()
        .map(|&edge| {
            let q = Query::new(edge, tol);
            let mut best = flags.len();
            // A branch must span the query's two endpoints, with the original
            // tolerance applied to the query (moving it can change rounding).
            index.visit(
                |lo, hi| q.covers(lo, hi),
                |i| {
                    if i < best && q.hits(&flags[i]) {
                        best = i;
                    }
                    best != 0
                },
            );
            if best == flags.len() {
                -1
            } else {
                best as i64
            }
        })
        .collect()
}

#[pyfunction]
pub fn solid_edge_sources(
    py: Python<'_>,
    source: Vec<Segment>,
    target: Vec<Segment>,
    rel: f64,
) -> PyResult<Vec<i64>> {
    if source.len() > u32::MAX as usize {
        return Err(PyValueError::new_err("too many source edges"));
    }
    Ok(py.detach(|| match_edges(&source, &target, rel)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn earliest_cover_uses_global_scale_and_both_endpoints() {
        let line = |y| [[0., y, 0.], [1., y, 0.]];
        let mut source = vec![line(0.), line(1.)];
        assert_eq!(match_edges(&source, &[line(1.)], 1e-7), [1]);
        source.push([[16777216., 0., 0.], [16777218., 0., 0.]]);
        source.extend((0..256).map(|i| line(i as f64)));
        assert_eq!(match_edges(&source, &[line(1.)], 1e-7), [0]);
        let a = [[0.; 3], [2., 2., 0.]];
        let b = [[0.; 3], [2., 1., 0.]];
        assert_eq!(match_edges(&[a, b], &[b], 1e-7), [1]);
        let a = [[2f64.powi(60), 0., 0.], [1., 0., 0.]];
        let b = [a[1], a[0]];
        let c = [[1., 0., 0.], [2., 0., 0.]];
        assert_eq!(match_edges(&[a, b], &[c], 0.), [1]);
    }
}
