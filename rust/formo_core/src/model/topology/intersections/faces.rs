// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    area, charge,
    linear::{dominant, orient, point, side, Line, EPS},
    Contact, Hit,
    Issue::{NonPlanar, Precision},
    MeshInstance, MeshTopology, Point, Result, Span,
};
use crate::{
    intervals::common,
    model::{
        explicit::{boundary, pair, plane},
        topology::sections::sweep,
    },
    segment::crossing,
};
use sculta_core::math::{Aabb, Vec3};
use std::collections::HashSet;

/// Only selected faces are projected. Cache once per occurrence in the
/// step, including a failed planarity check.
pub(super) struct Face {
    pub points: Vec<Point>,
    pub rings: Vec<Vec<usize>>,
    pub normal: Vec3,
    pub axis: usize,
    pub bounds: Aabb,
    anchors: [Point; 3],
}

impl Face {
    pub(super) fn new(
        i: &MeshInstance,
        mesh: &MeshTopology,
        rings: &[Vec<usize>],
        factor: f64,
    ) -> Contact<Self> {
        Self::mapped(mesh, rings, |p| i.world_point(p).map(|v| v * factor))
    }

    pub(super) fn mapped(
        mesh: &MeshTopology,
        rings: &[Vec<usize>],
        map: impl Fn(Point) -> Point,
    ) -> Contact<Self> {
        let mut points = Vec::new();
        let mut bounds = Aabb::empty();
        let mut indices = Vec::with_capacity(rings.len());
        for ring in rings {
            if ring.len() < 3 {
                return Err(Precision);
            }
            let start = points.len();
            for &k in ring {
                let p = map(mesh.points[k]);
                bounds.include(Vec3::from_array(p));
                points.push(p);
            }
            indices.push((start..points.len()).collect::<Vec<_>>());
        }
        let outer = indices.first().ok_or(Precision)?;
        let (_, normal, axis) = plane(&points, outer).map_err(|_| Precision)?;
        let a = points[0];
        let delta = |p| Vec3::from_array(p) - Vec3::from_array(a);
        let best = |score: &dyn Fn(Point) -> f64| {
            points[..outer.len()]
                .iter()
                .copied()
                .max_by(|p, q| score(*p).total_cmp(&score(*q)))
                .unwrap()
        };
        // Choose a wide triangle on the actual face for exact signs.
        let b = best(&|p| delta(p).dot(delta(p)));
        let c = best(&|p| side([a, b], p, axis).abs());
        if side([a, b], c, axis) == 0. {
            return Err(Precision);
        }
        if points.iter().any(|&p| orient(a, b, c, p) != 0.) {
            return Err(NonPlanar);
        }
        Ok(Self {
            points,
            rings: indices,
            normal,
            axis,
            bounds,
            anchors: [a, b, c],
        })
    }

    fn height(&self, p: Point) -> f64 {
        let [a, b, c] = self.anchors;
        orient(a, b, c, p)
    }

    pub(super) fn edges(&self) -> impl Iterator<Item = Span> + '_ {
        self.rings
            .iter()
            .flat_map(|r| boundary(r))
            .map(|e| e.map(|v| self.points[v]))
    }

    /// Look along the guide. The projected point is the origin. Use a
    /// half-open parity test on the original edge endpoints, never the
    /// rounded coordinates of an interpolated hit.
    fn pierced(&self, line: Line, along: usize) -> bool {
        let [p, q] = line.p;
        let k = (along + 2) % 3;
        // For a guide parallel to a projected axis the determinant has
        // only one term. Only its sign is used, so compare coordinates.
        if p[k] == q[k] {
            let sign = (q[along] - p[along]).signum();
            self.parity(line, k, |a| (p[k] - a[k]) * sign)
        } else {
            self.parity(line, k, |a| side(line.p, a, (along + 1) % 3))
        }
    }

    fn parity(&self, line: Line, other_axis: usize, height: impl Fn(Point) -> f64) -> bool {
        let straddles = |a: f64, b: f64| a == 0. || b == 0. || (a > 0.) != (b > 0.);
        let [p, q] = line.p;
        let mut inside = false;
        for ring in &self.rings {
            let mut a = self.points[*ring.last().unwrap()];
            let mut x = height(a);
            for &i in ring {
                let b = self.points[i];
                let y = height(b);
                if straddles(x, y) {
                    let det = orient(p, q, a, b);
                    if det == 0. {
                        if straddles(side(line.p, a, other_axis), side(line.p, b, other_axis)) {
                            return true;
                        }
                    } else if (x > 0.) != (y > 0.) && (det > 0.) == (y > 0.) {
                        inside = !inside;
                    }
                }
                a = b;
                x = y;
            }
        }
        inside
    }

    pub(super) fn line(&self, line: Line) -> Contact {
        let d = line.direction()?;
        let axis = dominant(d);
        let heights = line.p.map(|p| self.height(p));
        if heights == [0., 0.] {
            let spans = self.intervals(axis, |p| side(line.p, p, self.axis))?;
            return Ok(line.clip(&spans, axis));
        }
        if line.outside(heights) {
            return Ok(Hit::Disjoint);
        }
        if d.dot(self.normal).abs() <= EPS && !heights.contains(&0.) {
            return if heights[0] == heights[1] {
                Ok(Hit::Disjoint)
            } else {
                Err(Precision)
            };
        }
        if !self.pierced(line, axis) {
            return Ok(Hit::Disjoint);
        }
        Ok(point(line.at(heights)?))
    }

    pub(super) fn intersect(
        &self,
        other: &Face,
        budget: &mut usize,
        output: usize,
    ) -> Result<Contact> {
        if !self.bounds.overlaps(&other.bounds, 0.) {
            return Ok(Ok(Hit::Disjoint));
        }
        // Both faces already passed the all-corner test. The three
        // non-collinear anchors suffice even when the area sums are noisy.
        if other.anchors.iter().all(|&p| self.height(p) == 0.) {
            charge(budget, self.points.len().saturating_mul(other.points.len()))?;
            return area::overlap(self, other, output);
        }
        let direction = self.normal.cross(other.normal);
        if direction.dot(direction) <= EPS * EPS {
            let mut h = other.points.iter().map(|&p| self.height(p));
            if h.clone().all(|v| v > 0.) || h.all(|v| v < 0.) {
                return Ok(Ok(Hit::Disjoint));
            }
            return Ok(Err(Precision));
        }
        let axis = dominant(direction);
        Ok(self.intervals(axis, |p| other.height(p)).and_then(|a| {
            let b = other.intervals(axis, |p| self.height(p))?;
            Ok(super::linear::components(common(&a, &b, |p| p[axis])))
        }))
    }

    fn intervals(&self, axis: usize, height: impl Fn(Point) -> f64) -> Contact<Vec<Span>> {
        let h = self.points.iter().copied().map(height).collect::<Vec<_>>();
        let mut knots = self.points.clone();
        let mut events = Vec::new();
        let mut boundaries = HashSet::new();
        for ring in &self.rings {
            // Each corner contributes either itself or its outgoing strict
            // crossing. Its index is unique in this face-local table.
            for (k, [a, b]) in boundary(ring).enumerate() {
                if h[a] == 0. {
                    let prev = ring[(k + ring.len() - 1) % ring.len()];
                    events.push((a, (h[prev] < 0.) != (h[b] < 0.)));
                    if h[b] == 0. {
                        boundaries.insert(pair([a, b]));
                    }
                } else if h[b] != 0. && (h[a] < 0.) != (h[b] < 0.) {
                    knots[a] = crossing(self.points[a], self.points[b], h[a], h[b]);
                    events.push((a, true));
                }
            }
        }
        let mut covered = vec![false; knots.len()];
        if !sweep(
            &mut events,
            boundaries,
            |i| knots[i][axis],
            |[a, _], _| covered[a] = true,
        ) {
            return Err(Precision);
        }
        let mut start = None;
        let mut spans = Vec::new();
        for (a, _) in events {
            let p = knots[a];
            if covered[a] {
                start.get_or_insert(p);
            } else {
                spans.push([start.take().unwrap_or(p), p]);
            }
        }
        Ok(spans)
    }
}
