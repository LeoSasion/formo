// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Contact, Hit, Issue::Precision, Point, Span};
use crate::{intervals::common, model::explicit::project, segment::crossing};
use robust::{orient2d, orient3d, Coord, Coord3D};
use sculta_core::math::Vec3;

pub(super) const EPS: f64 = 64. * f64::EPSILON;

pub(super) fn dominant(v: Vec3) -> usize {
    let [x, y, z] = v.to_array().map(f64::abs);
    if z >= x.max(y) {
        2
    } else {
        usize::from(y > x)
    }
}

pub(super) fn orient(a: Point, b: Point, c: Point, p: Point) -> f64 {
    let at = |[x, y, z]: Point| Coord3D { x, y, z };
    // Keep the reference origin fixed when comparing two heights.
    -orient3d(at(b), at(c), at(p), at(a))
}

pub(super) fn side([a, b]: Span, p: Point, axis: usize) -> f64 {
    let at = |p| {
        let [x, y] = project(p, axis);
        Coord { x, y }
    };
    orient2d(at(b), at(p), at(a))
}

pub(super) fn ordered([a, b]: Span, axis: usize) -> Span {
    if a[axis] > b[axis] {
        [b, a]
    } else {
        [a, b]
    }
}

pub(super) fn point(p: Point) -> Hit {
    Hit::Linear {
        points: vec![p],
        segments: vec![],
    }
}

pub(super) fn components(rows: impl IntoIterator<Item = Span>) -> Hit {
    let mut points = Vec::new();
    let mut segments = Vec::new();
    for [p, q] in rows {
        if p == q {
            points.push(p);
        } else {
            segments.push([p, q]);
        }
    }
    if points.is_empty() && segments.is_empty() {
        Hit::Disjoint
    } else {
        Hit::Linear { points, segments }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Line {
    pub(super) p: Span,
    pub(super) finite: bool,
}

impl Line {
    pub(super) fn direction(self) -> Contact<Vec3> {
        let d = Vec3::from_array(self.p[1]) - Vec3::from_array(self.p[0]);
        let len = d.dot(d).sqrt();
        if len < 1e-12 || self.p.iter().flatten().any(|v| *v != 0. && v.abs() < 1e-64) {
            return Err(Precision);
        }
        Ok(d / len)
    }

    pub(super) fn outside(self, [a, b]: [f64; 2]) -> bool {
        self.finite && ((a > 0. && b > 0.) || (a < 0. && b < 0.))
    }

    // Preserve actual shared endpoints, and interpolate from the nearer
    // endpoint to avoid cancellation near the far end of a long segment.
    pub(super) fn at(self, [a, b]: [f64; 2]) -> Contact<Point> {
        let [p, q] = self.p;
        let hit = if a == 0. {
            p
        } else if b == 0. {
            q
        } else if (a - b).abs() <= EPS * a.abs().max(b.abs()) {
            return Err(Precision);
        } else if a.abs() <= b.abs() {
            crossing(p, q, a, b)
        } else {
            crossing(q, p, b, a)
        };
        Ok(hit)
    }

    pub(super) fn clip(self, spans: &[Span], axis: usize) -> Hit {
        if !self.finite {
            return components(spans.iter().copied());
        }
        let interval = [ordered(self.p, axis)];
        components(common(spans, &interval, |p| p[axis]))
    }

    pub(super) fn intersect(self, other: Line) -> Contact {
        let (u, v) = (self.direction()?, other.direction()?);
        let ([a, b], [c, d]) = (self.p, other.p);
        if orient(a, b, c, d) != 0. {
            return Ok(Hit::Disjoint);
        }
        // Test the carriers in all three projections before choosing a
        // parameter for an overlap. A parallel offset is never welded.
        let cross = u.cross(v);
        if cross.dot(cross) <= EPS * EPS {
            if (0..3).all(|axis| side(self.p, c, axis) == 0. && side(self.p, d, axis) == 0.) {
                let axis = dominant(u);
                return Ok(if self.finite {
                    other.clip(&[ordered(self.p, axis)], axis)
                } else if other.finite {
                    components([ordered(other.p, axis)])
                } else {
                    Hit::CoincidentLines
                });
            }
            if let Some(&v) = self.p.iter().find(|p| other.p.contains(p)) {
                return Ok(point(v));
            }
            // A small angle can make an extrapolated intersection unreliable.
            // Certify parallelism on the original (unnormalized) directions.
            let delta = |[a, b]: Span| (Vec3::from_array(b) - Vec3::from_array(a)).to_array();
            let pair = [[0.; 3], delta(self.p)];
            if (0..3).all(|axis| side(pair, delta(other.p), axis) == 0.) {
                return Ok(Hit::Disjoint);
            }
            return Err(Precision);
        }
        let axis = dominant(cross);
        let ab = self.p.map(|p| side(other.p, p, axis));
        let cd = other.p.map(|p| side(self.p, p, axis));
        if self.outside(ab) || other.outside(cd) {
            return Ok(Hit::Disjoint);
        }
        let hit = if cd.contains(&0.) || !self.finite && other.finite {
            other.at(cd)?
        } else {
            self.at(ab)?
        };
        Ok(point(hit))
    }
}
