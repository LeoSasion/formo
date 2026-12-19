// SPDX-License-Identifier: GPL-3.0-or-later
//! Closest parameter on a stored directed segment. Shared with boolean
//! edge provenance, which compares squared offsets at the original scale.
type Point = [f64; 3];

/// Interpolate a strict crossing from the two signed plane distances.
pub(crate) fn crossing(a: Point, b: Point, da: f64, db: f64) -> Point {
    let t = da / (da - db);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

pub(crate) struct Projection {
    a: Point,
    d: Point,
    len2: f64,
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

impl Projection {
    pub(crate) fn new(a: Point, b: Point) -> Self {
        let d = sub(b, a);
        Self {
            a,
            d,
            len2: dot(d, d).max(1e-300),
        }
    }

    pub(crate) fn parameter(&self, p: Point) -> f64 {
        (dot(sub(p, self.a), self.d) / self.len2).clamp(0., 1.)
    }

    pub(crate) fn off2(&self, p: Point) -> f64 {
        let s = self.parameter(p);
        let q: Point = std::array::from_fn(|i| self.a[i] + s * self.d[i] - p[i]);
        dot(q, q)
    }
}
