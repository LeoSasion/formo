// SPDX-License-Identifier: GPL-3.0-or-later
//! Borrow the exact outer chain from the picked occurrence. Endpoints and
//! angle alone cannot tell whether a visible line belongs to this face.
use super::{DISPLAY_TOLERANCE_M, Failure, PickSource, Result, geometry, rectangle_edit};
use crate::model::{explicit::boundary, geometry::Point, topology};
use formo_api::TopologyEdit;
use sculta_core::math::Vec3;
use std::collections::HashMap;

/// Visibility evidence for one stored interval in one immutable occurrence.
/// Keep the order of authored splits even if a triangle spans several of them.
pub struct BorderContact {
    source: PickSource,
    face: usize,
    normal: Vec3,
    positions: HashMap<usize, (usize, f64)>,
    walls: Vec<Option<usize>>,
}

impl BorderContact {
    /// True denotes the host, false an incident wall. The interval follows
    /// the caller's first side. Clipping retains the triangle ordinal but
    /// must never grant coverage of an original, no longer visible segment.
    pub fn triangle(&self, index: usize, shown: [[f32; 3]; 3]) -> Option<(bool, [f64; 2])> {
        let tri = self.source.triangles.get(index)?;
        let host = tri.face == self.face;
        let [a, b, c] = tri.vertices;
        for [p, q, r] in [[a, b, c], [b, c, a], [c, a, b]] {
            let (Some(&(i, u)), Some(&(j, v))) = (self.positions.get(&p), self.positions.get(&q))
            else {
                continue;
            };
            let range = [u.min(v).max(0.), u.max(v).min(1.)];
            if i == j || range[0] >= range[1] {
                continue;
            }
            let world = [p, q, r].map(|id| {
                self.source
                    .placement
                    .transform_point(self.source.wire.points[id])
            });
            let vertices = shown.map(|p| Vec3::from_array(p.map(f64::from)));
            if (vertices[1] - vertices[0])
                .cross(vertices[2] - vertices[0])
                .len()
                <= 1e-12
                || !world.iter().all(|&p| {
                    let rendered = p.map(|x| x as f32);
                    shown.contains(&rendered)
                        && (Vec3::from_array(p) - Vec3::from_array(rendered.map(f64::from))).len()
                            < DISPLAY_TOLERANCE_M
                })
            {
                return None;
            }
            if !host {
                let delta = Vec3::from_array(world[2]) - Vec3::from_array(world[0]);
                if delta.dot(self.normal).abs() <= DISPLAY_TOLERANCE_M
                    || !self.walls[i.min(j)..i.max(j)]
                        .iter()
                        .all(|&f| f == Some(tri.face))
                {
                    return None;
                }
            }
            return Some((host, range));
        }
        None
    }
}

impl PickSource {
    /// Returns the stored world perimeter, with the shared interval first.
    /// None keeps the arbitrary-plane, strict-interior loop path available.
    pub fn rotated_border(
        &self,
        face: usize,
        corners: [Point; 4],
        preview: [Point; 4],
        bearing: Option<Point>,
    ) -> Result<Option<[Point; 4]>> {
        let TopologyEdit::InsetRectangle {
            corners: diagonal, ..
        } = rectangle_edit(&self.placement, face, corners)
        else {
            return Ok(None);
        };
        let Some((rim, _)) = topology::rectangle_rim(&self.wire, face, diagonal, |i| {
            !self.edge_attributes(i).is_some_and(|a| a.protected)
        })?
        else {
            return Ok(None);
        };
        let precision = || Failure::new("precision", "Keep the four corners on the picked border.");
        // A tiny typed angle can disappear when the cursor is stored as f32.
        // Only reduce a parallel or perpendicular base to a diagonal.
        if let Some(requested) = bearing {
            let direction = geometry::direction(requested).ok_or_else(precision)?;
            let aligned = [1, 3].into_iter().any(|end| {
                let axis = std::array::from_fn(|k| if rim[end][k] == rim[0][k] { 0. } else { 1. });
                let world = self.placement.frame.apply(axis);
                let tolerance = if world.contains(&1.) || world.contains(&-1.) {
                    0.
                } else {
                    8. * f64::EPSILON
                };
                Vec3::from_array(world).cross(direction).len() <= tolerance
            });
            if !aligned {
                return Err(precision());
            }
        }
        let world = rim.map(|point| self.placement.transform_point(point));
        // Host winding and the dial can reverse the order independently.
        // Match each corner once, including the displayed stored position.
        for points in [corners, preview] {
            let mut used = [false; 4];
            for p in world {
                let shown = Vec3::from_array(p.map(|v| f64::from(v as f32)));
                let i = points
                    .iter()
                    .position(|&q| {
                        let target = Vec3::from_array(q);
                        (Vec3::from_array(p) - target).len() < DISPLAY_TOLERANCE_M
                            && (shown - target).len() < DISPLAY_TOLERANCE_M
                    })
                    .ok_or_else(precision)?;
                if std::mem::replace(&mut used[i], true) {
                    return Err(precision());
                }
            }
        }
        Ok(Some(world))
    }

    /// Resolve the same first side as rotated_border, in either direction.
    /// Visibility is decided by the viewport, never by this query alone.
    pub fn border_contact(&self, face: usize, rim: [Point; 4]) -> Option<BorderContact> {
        let diagonal = [rim[0], rim[2]].map(|p| self.placement.local_point(p));
        let (corners, chain) = topology::rectangle_rim(&self.wire, face, diagonal, |i| {
            !self.edge_attributes(i).is_some_and(|a| a.protected)
        })
        .ok()??;
        let [a, b, c, d] = corners.map(|p| self.placement.transform_point(p));
        let (start, end) = if rim == [a, b, c, d] {
            (corners[0], corners[1])
        } else if rim == [b, a, d, c] {
            (corners[1], corners[0])
        } else {
            return None;
        };
        let axis = (0..3).find(|&k| start[k] != end[k])?;
        let outer = self.wire.faces.get(face)?;
        let points = &self.wire.points;
        let n = outer.len();
        let start_index = n + outer.iter().position(|&v| v == chain[0])?;
        let end_index = start_index + chain.len() - 1;
        let (mut first, mut last) = (start_index, end_index);
        let along = |i: usize| points[outer[i % n]][axis];
        let sign = (corners[1][axis] - corners[0][axis]).signum();
        let continues = |i: usize| {
            let p = points[outer[(i + 1) % n]];
            let q = points[outer[i % n]];
            (along(i + 1) - along(i)) * sign > 0. && (0..3).all(|k| k == axis || p[k] == q[k])
        };
        // A reused endpoint can lie inside a longer triangulated side.
        // Extend only along this very ring, stopping at the first bend.
        while last - first + 1 < n && continues(first - 1) {
            first -= 1;
        }
        while last - first + 1 < n && continues(last) {
            last += 1;
        }
        let positions: HashMap<_, _> = (first..=last)
            .map(|i| {
                let t = (along(i) - start[axis]) / (end[axis] - start[axis]);
                // A triangle may span past the requested chain. Its wall
                // must own precisely the intersected original intervals.
                let slot = i.clamp(start_index, end_index) - start_index;
                (outer[i % n], (slot, t))
            })
            .collect();
        let mut walls = vec![None; chain.len() - 1];
        // Only the opposite use of every original edge qualifies. A
        // diagonal, another coplanar patch or a third face is not a wall.
        for (id, ring) in self.wire.faces.iter().enumerate() {
            if id == face {
                continue;
            }
            let rings = std::iter::once(ring).chain(self.wire.holes_at(id));
            for (hole, [u, v]) in rings
                .enumerate()
                .flat_map(|(r, ring)| boundary(ring).map(move |edge| (r != 0, edge)))
            {
                let (Some(&(i, _)), Some(&(j, _))) = (positions.get(&u), positions.get(&v)) else {
                    continue;
                };
                if i.abs_diff(j) != 1 || chain[i] != u || chain[j] != v {
                    continue;
                }
                if hole || i < j || walls[j].replace(id).is_some() {
                    return None;
                }
            }
        }
        Some(BorderContact {
            source: self.clone(),
            face,
            normal: Vec3::from_array(self.face_view(face)?.1),
            positions,
            walls,
        })
    }
}
