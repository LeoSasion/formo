// SPDX-License-Identifier: GPL-3.0-or-later
//! Crease coverage in the 2D outline union of a rebuilt plane.

use pyo3::prelude::*;

type Point = (f64, f64);
type Segment = (Point, Point);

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
