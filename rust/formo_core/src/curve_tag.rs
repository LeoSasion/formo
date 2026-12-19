// SPDX-License-Identifier: GPL-3.0-or-later
//! Assign an unclaimed edge only when both ends lie on the same segment.
//! Splits keep the tag and a chord across a corner does not acquire it.
use crate::facegeom::{length, Hypot, V3};
use crate::segment_faces::point_key;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

type Point = [f32; 3];
type Edge = [Point; 2];

fn v([x, y, z]: Point) -> V3 {
    V3(x, y, z)
}

struct Segment {
    p: Point,
    pq: V3,
    len: f64,
}
impl Segment {
    fn new(p: Point, q: Point, h: Hypot) -> Self {
        let pq = v(q).sub(v(p));
        Self {
            p,
            pq,
            len: f64::from(length(pq, h)),
        }
    }
    fn on(&self, pt: Point, h: Hypot) -> bool {
        const TOL: f64 = 1e-4;
        if self.len < TOL {
            return point_key(pt, 1e4).is_some_and(|k| Some(k) == point_key(self.p, 1e4));
        }
        let p = v(self.p);
        let t = f64::from(v(pt).sub(p).dot(self.pq, h)) / (self.len * self.len);
        if t < -TOL || t > 1. + TOL {
            return false;
        }
        let projected = p.add(self.pq.mul(t as f32));
        f64::from(length(v(pt).sub(projected), h)) < TOL
    }
}

/// Both endpoints must lie on one segment. Allow for projection beyond
/// either end (t in [-1e-4, 1.0001]), the absolute distance tolerance,
/// and rounding of the float32 subtraction, scaling and addition.
fn envelope(p: Point, q: Point) -> ([f64; 3], [f64; 3], bool) {
    let (mut lo, mut hi) = ([0.; 3], [0.; 3]);
    for k in 0..3 {
        if !(q[k] - p[k]).is_finite() || !p[k].is_finite() || !q[k].is_finite() {
            return (lo, hi, true);
        }
        let (a, b) = (f64::from(p[k]), f64::from(q[k]));
        let pad = 0.0002 * (1. + a.abs() + b.abs());
        lo[k] = a.min(b) - pad;
        hi[k] = a.max(b) + pad;
    }
    (lo, hi, false)
}

fn candidates(
    boxes: Option<&crate::pushpull::PushEdgeBoxes>,
    [a, b]: Edge,
    n: usize,
) -> impl Iterator<Item = usize> {
    // For a small selection iterate directly without allocating.
    let rows = boxes
        .filter(|_| a.iter().chain(b.iter()).all(|x| x.is_finite()))
        .map(|index| index.hits(a.map(f64::from), b.map(f64::from)));
    let count = rows.as_ref().map_or(n, Vec::len);
    (0..count).map(move |i| rows.as_ref().map_or(i, |r| r[i]))
}

#[pyfunction(signature=(paths, edges, closed, hypot=None, *, qt_on=None))]
pub(crate) fn tag_curve_paths(
    py: Python<'_>,
    paths: Vec<Vec<Point>>,
    edges: Vec<Edge>,
    closed: bool,
    hypot: Option<&str>,
    qt_on: Option<&Bound<'_, PyAny>>,
) -> PyResult<Vec<Vec<usize>>> {
    let mut groups = vec![Vec::new(); paths.len()];
    if edges.is_empty() {
        return Ok(groups);
    }
    let mut rows = Vec::new();
    for (k, path) in paths.iter().enumerate() {
        if path.len() < 2 {
            continue;
        }
        for j in 0..path.len() - usize::from(!closed) {
            rows.push((k, j, path[j], path[(j + 1) % path.len()]));
        }
    }
    let n = rows.len();
    if n == 0 {
        return Ok(groups);
    }
    let boxes = (paths.len() > 1 && n >= 64 && edges.len() >= 16).then(|| {
        crate::pushpull::PushEdgeBoxes::from_bounds(
            rows.iter().map(|&(_, _, p, q)| envelope(p, q)),
            edges.len(),
        )
    });
    if let Some(h) = hypot.map(crate::hypot_of).transpose()? {
        py.detach(|| {
            let segments: Vec<_> = rows
                .iter()
                .map(|&(_, _, p, q)| Segment::new(p, q, h))
                .collect();
            for (i, &[a, b]) in edges.iter().enumerate() {
                if let Some(r) = candidates(boxes.as_ref(), [a, b], n)
                    .find(|&r| segments[r].on(a, h) && segments[r].on(b, h))
                {
                    groups[rows[r].0].push(i);
                }
            }
        });
    } else {
        let check = qt_on.ok_or_else(|| PyValueError::new_err("expected Qt segment predicate"))?;
        for (i, &edge) in edges.iter().enumerate() {
            for r in candidates(boxes.as_ref(), edge, n) {
                let (k, j, _, _) = rows[r];
                if check.call1((i, k, j))?.is_truthy()? {
                    groups[k].push(i);
                    break;
                }
            }
        }
    }
    Ok(groups)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_and_short_segments() {
        let h = Hypot::Msvc;
        let a = [0., 0., 0.];
        let seg = Segment::new(a, [2., 0., 0.], h);
        assert!(seg.on([0.6, 0., 0.], h));
        assert!(seg.on([-0.0001, 0., 0.], h));
        assert!(!seg.on([2.001, 0., 0.], h));
        assert!(!seg.on([0., 0.001, 0.], h));
        let tiny = Segment::new(a, [4e-5, 0., 0.], h);
        assert!(tiny.on([4e-5, 0., 0.], h));
        assert!(!tiny.on([6e-5, 0., 0.], h));
    }
}
