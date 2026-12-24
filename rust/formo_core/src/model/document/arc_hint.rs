// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only supports for the two-point arc tool. No inferred point grants
//! permission to trim an edge or to modify the referenced occurrence.
use super::{geometry, PickSource};
use sculta_core::math::Vec3;

pub struct ArcSupport {
    pub tangent: [f64; 3],
    /// The plane of an existing open circular stroke, absent on lines.
    pub normal: Option<[f64; 3]>,
}

/// Original local rays and the current placement for the arc tool.
/// The edit re-reads the fan from the observed graph at commit.
#[derive(Clone)]
pub struct ArcCorner {
    pub edges: [usize; 2],
    pub face: usize,
    minimum: f64,
    origin: [f64; 3],
    ends: [[f64; 3]; 2],
    placement: super::Placement,
}

impl ArcCorner {
    fn plane_scale(&self) -> Option<f64> {
        crate::model::topology::bevel::fillet_scale(self.placement.frame, self.origin, self.ends)
    }

    /// Existing arcs are kept, even when the user does not press Alt.
    pub fn already_rounded(&self) -> bool {
        self.minimum > 0.
    }

    pub fn equal_leg(&self, start: [f64; 3]) -> Option<[f64; 3]> {
        let origin = self.placement.transform_point(self.origin);
        let [base, other] = self.ends.map(|p| self.placement.transform_point(p));
        equal_position(start, origin, base, other, self.minimum * self.plane_scale()?)
    }

    // A small corner far from the local origin may lose the circumcircle
    // fit at FM precision. Recheck its complete ordered tangent construction
    // using the rounding error of the two endpoints and of each sample.
    fn matches_stored_fillet(&self, samples: &[[f64; 3]]) -> bool {
        let Ok((path, _)) = crate::model::topology::bevel::tangent_path(
            self.origin,
            self.ends,
            self.minimum,
            samples.len() - 1,
        ) else {
            return false;
        };
        let error = |p: [f64; 3]| {
            let bound = Vec3::from_array(p.map(|value| {
                let v = value as f32;
                0.5 * f64::from((v.next_up() - v).max(v - v.next_down()))
            }));
            bound.dot(bound).sqrt()
        };
        let endpoint = error(samples[0]).max(error(samples[samples.len() - 1]));
        samples.iter().zip(path).all(|(&p, q)| {
            let delta = Vec3::from_array(p) - Vec3::from_array(q);
            delta.dot(delta).sqrt() <= (endpoint + error(p)).min(0.00005)
        })
    }

    pub fn setback(&self, start: [f64; 3]) -> f64 {
        let delta =
            Vec3::from_array(self.placement.transform_point(self.origin)) - Vec3::from_array(start);
        delta.dot(delta).sqrt()
    }
    pub fn sample(&self, distance: f64, segments: usize) -> Option<(Vec<[f64; 3]>, f64)> {
        let scale = self.plane_scale()?;
        let distance = distance / scale;
        if distance <= self.minimum + 0.0001 {
            return None;
        }
        let (points, radius) =
            crate::model::topology::bevel::tangent_path(self.origin, self.ends, distance, segments)
                .ok()?;
        Some((
            points
                .into_iter()
                .map(|p| self.placement.transform_point(p))
                .collect(),
            radius * scale,
        ))
    }
}

impl PickSource {
    /// Resolve the whole appended run before revising the last edit.
    /// A partition can span several pairs of child faces.
    pub fn appended_arc_faces(&self) -> Option<Vec<usize>> {
        let last = self.wire.edges.len().checked_sub(1)?;
        if *self.wire.edge_roles.get(last)? == 0 {
            return None;
        }
        let role = self.wire.edge_roles[last];
        let first = self.wire.edge_roles.iter().position(|&n| n == role)?;
        Some(self.faces_at_edges(&(first..=last).collect::<Vec<_>>(), true))
    }

    pub fn arc_corner(&self, edges: [usize; 2]) -> Option<ArcCorner> {
        let [a, b] = edges;
        let first = self.straight_support(a)?;
        let second = self.straight_support(b)?;
        let v = first.into_iter().find(|v| second.contains(v))?;
        if a == b || self.wire.edges.iter().filter(|e| e.contains(&v)).count() != 2 {
            return None;
        }
        let [face] = self.faces_at_edges(&edges, true)[..] else {
            return None;
        };
        if !self.wire.faces[face].contains(&v) {
            return None;
        }
        let ends = [first, second].map(|[p, q]| self.wire.points[if p == v { q } else { p }]);
        Some(ArcCorner {
            edges,
            face,
            origin: self.wire.points[v],
            minimum: 0.,
            ends,
            placement: self.placement.clone(),
        })
    }

    /// Resolve the two straight supports on either end of an authored arc.
    /// The temporary intersection is used only for inference. The existing
    /// arc stays on the boundary when a larger arc partitions this face.
    pub fn rounded_arc_corners(&self, first: usize) -> Vec<ArcCorner> {
        let wire = &self.wire;
        if wire.explicit.is_none() || wire.edge_roles.is_empty() {
            return Vec::new();
        }
        let Some(straight) = self.straight_support(first) else {
            return Vec::new();
        };
        let [face] = self.faces_at_edges(&[first], true)[..] else {
            return Vec::new();
        };
        let outer = &wire.faces[face];
        let mut found = Vec::new();
        // A mixed mesh stores each curve as one ordered interval. Find
        // its actual endpoints, never an intersection of unrelated edges.
        let mut i = 0;
        while i < wire.edge_roles.len() {
            let role = wire.edge_roles[i];
            let begin = i;
            while i < wire.edge_roles.len() && wire.edge_roles[i] == role {
                i += 1;
            }
            if role == 0 || !(2..=720).contains(&(i - begin)) {
                continue;
            }
            let chain = &wire.edges[begin..i];
            let [a, b] = [chain[0][0], chain[chain.len() - 1][1]];
            let (near, other) = match (straight.contains(&a), straight.contains(&b)) {
                (true, false) => (a, b),
                (false, true) => (b, a),
                _ => continue,
            };
            let Some(at) = outer.iter().position(|&p| p == other) else {
                continue;
            };
            let prior = if near == a {
                chain[chain.len() - 1][0]
            } else {
                chain[0][1]
            };
            let after = outer[(at + 1) % outer.len()];
            let before = outer[(at + outer.len() - 1) % outer.len()];
            let far = if prior == before {
                after
            } else if prior == after {
                before
            } else {
                continue;
            };
            let Some(next) = wire
                .edges
                .iter()
                .position(|e| e.contains(&other) && e.contains(&far))
            else {
                continue;
            };
            if self.straight_support(next).is_none()
                || self.faces_at_edges(&[next], true) != [face]
                || (begin..i).any(|k| self.visible_edge_softness(k) != Some(false))
            {
                continue;
            }
            let mut samples = std::iter::once(wire.points[a])
                .chain(chain.iter().map(|e| wire.points[e[1]]))
                .collect::<Vec<_>>();
            let tail = if straight[0] == near {
                straight[1]
            } else {
                straight[0]
            };
            if let Some(corner) =
                self.support_intersection([first, next], face, [near, other], [tail, far])
            {
                if near == b {
                    samples.reverse();
                }
                if circular_end(&samples, false).is_some() || corner.matches_stored_fillet(&samples)
                {
                    found.push(corner);
                }
            }
        }
        found
    }

    fn support_intersection(
        &self,
        edges: [usize; 2],
        face: usize,
        starts: [usize; 2],
        ends: [usize; 2],
    ) -> Option<ArcCorner> {
        let starts = starts.map(|i| Vec3::from_array(self.wire.points[i]));
        let ends = ends.map(|i| self.wire.points[i]);
        let lines = [0, 1].map(|k| super::SnapLine::Guide {
            point: starts[k].to_array(),
            direction: (starts[k] - Vec3::from_array(ends[k])).to_array(),
        });
        let origin = lines[0].crossing(lines[1])?;
        let mut minimum = 0.0_f64;
        for k in 0..2 {
            let toward = Vec3::from_array(origin) - starts[k];
            let out = starts[k] - Vec3::from_array(ends[k]);
            if toward.dot(out) <= 0. {
                return None;
            }
            minimum = minimum.max(toward.dot(toward).sqrt());
        }
        Some(ArcCorner {
            edges,
            face,
            origin,
            ends,
            minimum,
            placement: self.placement.clone(),
        })
    }

    pub fn corner_at_endpoint(&self, edge: usize, end: usize) -> Option<ArcCorner> {
        let vertex = *self.straight_support(edge)?.get(end)?;
        let other = self
            .wire
            .edges
            .iter()
            .enumerate()
            .find(|(i, e)| *i != edge && e.contains(&vertex))?
            .0;
        self.arc_corner([edge, other])
    }
}

impl PickSource {
    /// A rendered triangle must belong to an incident original face.
    /// Internal tessellation diagonals are not edges of the profile.
    pub fn triangle_at_edge(&self, triangle: usize, index: usize) -> bool {
        use crate::model::explicit::{boundary, pair};
        let Some(&edge) = self.wire.edges.get(index) else {
            return false;
        };
        let Some(face) = self.triangles.get(triangle).map(|t| t.face) else {
            return false;
        };
        let Some(outer) = self.wire.faces.get(face) else {
            return false;
        };
        std::iter::once(outer)
            .chain(self.wire.holes_at(face))
            .flat_map(|ring| boundary(ring))
            .any(|e| pair(e) == pair(edge))
    }

    fn straight_support(&self, index: usize) -> Option<[usize; 2]> {
        if self.visible_edge_softness(index)?
            || self.wire.edge_roles.get(index).copied().unwrap_or(0) != 0
        {
            return None;
        }
        self.wire.edges.get(index).copied()
    }

    /// World direction along a straight edge, or away from the selected
    /// endpoint of an ordered circular stroke. Never substitute a chord
    /// when the picked curve cannot be resolved.
    pub fn arc_support(&self, index: usize, endpoint: Option<usize>) -> Option<ArcSupport> {
        let points = &self.wire.points;
        let v = |i: usize| Vec3::from_array(points[i]);
        let direction = |v: Vec3| {
            Some(
                self.placement
                    .frame
                    .apply(geometry::direction(v.to_array())?.to_array()),
            )
        };
        let (tangent, normal) = if let Some(which) = endpoint {
            let roles = &self.wire.edge_roles;
            let role = *roles.get(index)?;
            if role == 0 || !self.wire.faces.is_empty() {
                return None;
            }
            let first = roles.iter().position(|&r| r == role)?;
            let last = roles.iter().rposition(|&r| r == role)?;
            if !(1..720).contains(&(last - first))
                || !((which == 0 && index == first) || (which == 1 && index == last))
                || (first..=last)
                    .any(|i| roles[i] != role || self.visible_edge_softness(i) != Some(false))
            {
                return None;
            }
            let edges = &self.wire.edges[first..=last];
            let path = std::iter::once(points[edges[0][0]])
                .chain(edges.iter().map(|e| points[e[1]]))
                .collect::<Vec<_>>();
            let radial = circular_end(&path, which == 1)?;
            let [a, b] = self.wire.edges[index];
            let leaving = if which == 0 { v(a) - v(b) } else { v(b) - v(a) };
            let tangent = leaving - radial * radial.dot(leaving);
            let along = if which == 0 { tangent * -1. } else { tangent };
            (tangent, Some(direction(radial.cross(along))?))
        } else {
            let [a, b] = self.straight_support(index)?;
            (v(b) - v(a), None)
        };
        Some(ArcSupport {
            tangent: direction(tangent)?,
            normal,
        })
    }

    /// Resolve the adjacent line by original vertex identity in this
    /// occurrence. The caller still tests the rendered interval and depth.
    pub fn equal_arc_leg(&self, first: usize, start: [f64; 3], next: usize) -> Option<[f64; 3]> {
        if first == next {
            return None;
        }
        let from = self.straight_support(first)?;
        let [a, b] = self.straight_support(next)?;
        let (joint, other) = match (from.contains(&a), from.contains(&b)) {
            (true, false) => (a, b),
            (false, true) => (b, a),
            _ => return None,
        };
        let point =
            |i: usize| Vec3::from_array(self.placement.transform_point(self.wire.points[i]));
        let base = point(if from[0] == joint { from[1] } else { from[0] });
        equal_position(
            start,
            point(joint).to_array(),
            base.to_array(),
            point(other).to_array(),
            0.,
        )
    }
}

fn equal_position(
    start: [f64; 3],
    origin: [f64; 3],
    first: [f64; 3],
    next: [f64; 3],
    minimum: f64,
) -> Option<[f64; 3]> {
    let corner = Vec3::from_array(origin);
    let ray = Vec3::from_array(next) - corner;
    let base = Vec3::from_array(first) - corner;
    let offset = Vec3::from_array(start) - corner;
    let d = offset.dot(offset).sqrt();
    let length = ray.dot(ray).sqrt();
    let delta = offset - base * (base.dot(offset) / base.dot(base));
    if !(d > minimum + 0.0001
        && d <= length
        && (minimum == 0. || d < length - 0.0001)
        && d < base.dot(base).sqrt() - 0.0001)
        || base.dot(offset) <= 0.
        || delta.dot(delta) > 1e-12
        || ray.cross(base).dot(ray.cross(base)) <= 1e-12 * ray.dot(ray) * base.dot(base)
    {
        return None;
    }
    Some((corner + ray * (d / length)).to_array())
}

// An authored polyline can also be a freehand stroke. Check every sample,
// coplanarity and directed sweep before using a circumcircle for inference.
fn circular_end(points: &[[f64; 3]], last: bool) -> Option<Vec3> {
    let a = Vec3::from_array(points[0]);
    let b = Vec3::from_array(points[points.len() / 2]) - a;
    let c = Vec3::from_array(*points.last()?) - a;
    let n = b.cross(c);
    let nn = n.dot(n);
    if nn <= 1e-16 * b.dot(b) * c.dot(c) {
        return None;
    }
    let center = (c.cross(n) * b.dot(b) + n.cross(b) * c.dot(c)) * (0.5 / nn);
    let radius = center.dot(center).sqrt();
    let normal = geometry::direction(n.to_array())?;
    let tolerance = (radius * 1e-6).clamp(1e-8, 0.00005);
    let mut sweep = 0.;
    let mut previous = center * -1.;
    for &p in &points[1..] {
        let radial = Vec3::from_array(p) - a - center;
        if radial.dot(normal).abs() > tolerance
            || (radial.dot(radial).sqrt() - radius).abs() > tolerance
        {
            return None;
        }
        let turn = previous
            .cross(radial)
            .dot(normal)
            .atan2(previous.dot(radial));
        if turn <= 0. {
            return None;
        }
        sweep += turn;
        if sweep >= std::f64::consts::TAU {
            return None;
        }
        previous = radial;
    }
    geometry::direction(if last { previous } else { center * -1. }.to_array())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fillet_uses_world_setback_and_radius_only_on_circle_preserving_planes() {
        let mut corner = ArcCorner {
            edges: [0, 1],
            face: 0,
            minimum: 0.2,
            origin: [0.; 3],
            ends: [[1., 0., 0.], [0., 1., 0.]],
            placement: formo_api::Placement {
                frame: formo_api::Frame([[0., 2., 0.], [2., 0., 0.], [0., 0., 3.]]),
                origin: [4., 0., 0.],
            },
        };
        assert!(corner.equal_leg([4., 0.3, 0.]).is_none());
        let start = [4., 0.5, 0.];
        let end = corner.equal_leg(start).unwrap();
        let (path, radius) = corner.sample(corner.setback(start), 8).unwrap();
        assert_eq!(path[0], start);
        assert_eq!(path[8], end);
        assert!((radius - 0.5).abs() < 1e-12);
        corner.placement.frame.0[0][1] = 1.;
        corner.ends = [[1., 1., 0.], [1., -1., 0.]];
        assert!(corner.sample(0.5, 8).is_none());
    }

    #[test]
    fn arc_hint_checks_every_sample_and_both_ends_of_a_tilted_major_arc() {
        let points = (0..=12)
            .map(|i| {
                let a = std::f64::consts::FRAC_PI_8 * f64::from(i);
                [3. + a.cos(), 4. + 0.6 * a.sin(), 5. + 0.8 * a.sin()]
            })
            .collect::<Vec<_>>();
        for (end, expected) in [(false, [1., 0., 0.]), (true, [0., -0.6, -0.8])] {
            let radial = circular_end(&points, end).unwrap();
            assert!(radial.dot(Vec3::from_array(expected)) > 1. - 1e-12);
        }
        for i in [1, 4, 9, 11] {
            let mut kink = points.clone();
            // Move radially. At the top of the arc a shift along X alone
            // changes the radius only to second order.
            for (j, center) in [3., 4., 5.].into_iter().enumerate() {
                kink[i][j] += 0.001 * (points[i][j] - center);
            }
            assert!(circular_end(&kink, false).is_none());
            let mut lifted = points.clone();
            lifted[i][1] += 0.0008;
            lifted[i][2] -= 0.0006;
            assert!(circular_end(&lifted, true).is_none());
        }
    }

    #[test]
    fn arc_hint_rejects_flat_retraced_and_unordered_strokes() {
        assert!(circular_end(&[[0.; 3], [1.; 3], [2.; 3]], true).is_none());
        let points = [[1., 0., 0.], [0., 1., 0.], [-1., 0., 0.], [0., -1., 0.]];
        let mut reverse = points;
        reverse.reverse();
        assert!(circular_end(&reverse, true).is_some());
        let mut unordered = points;
        unordered.swap(1, 2);
        assert!(circular_end(&unordered, false).is_none());
        assert!(circular_end(&[points[0], points[1], points[2], points[1]], true).is_none());
    }
}
