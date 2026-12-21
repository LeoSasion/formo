// SPDX-License-Identifier: GPL-3.0-or-later
//! Locate an interval on a monotone chain in an authored ring. Endpoints
//! already present on the chain keep their identities. A bend ends the run.
use super::{Point, WELD};

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Chain {
    // Includes both ends of every original segment in contact.
    pub vertices: Vec<usize>,
    // When reusing an endpoint, require and keep its outside tangent.
    pub neighbors: [Option<usize>; 2],
}

impl Chain {
    pub(super) fn locate(
        points: &[Point],
        ring: &[usize],
        start: usize,
        ends: [Point; 2],
        axis: usize,
    ) -> Option<Self> {
        let [a, b] = ends.map(|v| v[axis]);
        let n = ring.len();
        let sign = (b - a).signum();
        let at = |i: usize| ring[(start + i) % n];
        let in_line = |v: usize| (0..3).all(|k| k == axis || points[v][k] == ends[0][k]);
        let x = |i: usize| points[at(i)][axis];
        // The stored coordinate must agree too. A near miss must not bind
        // a dimension or an old vertex to a different position.
        let same =
            |p: f64, q: f64| p == q || ((p - q).abs() < WELD / 2. && f64::from(q as f32) == p);
        if !in_line(at(0)) || !in_line(at(1)) || (x(1) - a) * sign <= 0. || same(x(1), a) {
            return None;
        }
        let before = if same(x(0), a) {
            if !in_line(at(n - 1)) || (x(0) - x(n - 1)) * sign <= WELD {
                return None;
            }
            Some(at(n - 1))
        } else {
            if (a - x(0)) * sign <= WELD {
                return None;
            }
            None
        };
        for i in 1..n {
            if !in_line(at(i)) || (x(i) - x(i - 1)) * sign <= WELD || (x(i) - a) * sign <= WELD {
                return None;
            }
            let end = (x(i) - b) * sign;
            let after = if same(x(i), b) {
                if !in_line(at(i + 1)) || (x(i + 1) - x(i)) * sign <= WELD {
                    return None;
                }
                Some(at(i + 1))
            } else if end > WELD {
                None
            } else if end < -WELD {
                continue;
            } else {
                return None;
            };
            return Some(Self {
                vertices: (0..=i).map(at).collect(),
                neighbors: [before, after],
            });
        }
        None
    }

    pub(super) fn edges(&self) -> impl Iterator<Item = [usize; 2]> + '_ {
        self.vertices.windows(2).map(|e| [e[0], e[1]])
    }

    pub(super) fn tangents(&self) -> impl Iterator<Item = [usize; 2]> + '_ {
        let v = &self.vertices;
        [
            self.neighbors[0].map(|p| [p, v[0]]),
            self.neighbors[1].map(|q| [v[v.len() - 1], q]),
        ]
        .into_iter()
        .flatten()
    }
}
