// SPDX-License-Identifier: GPL-3.0-or-later
//! A sliding divider consumes a strip from one side of the sheet. Its
//! final outline alone cannot detect e.g. a small hole entirely inside it.
use super::super::volume;
use super::{other, precision, unsupported, Slide, SurfaceGraph, VertexPosition, GAP, TOL};
use crate::{
    model::{explicit::plane_axes, profile, Result},
    planar::XY,
    segment::Projection,
};
use formo_api::Failure;
use sculta_core::{
    bvh4::Bvh4,
    math::{Aabb, Vec3},
};
use std::collections::HashMap;

fn stopped() -> Failure {
    Failure::new(
        "partition_clearance",
        "Keep the swept strip clear of corners, edges, holes and unrelated faces.",
    )
}

const PAD: f64 = GAP + TOL;
/// Usually only the divider strip moves. A small offset in the original
/// point or in the rounded result can also pivot the two supports. Include
/// their full swept triangles, even outside the strip.
struct Region {
    bounds: Aabb,
    outline: Vec<XY>,
    // Fixed pivot, sliding vertex, and the two directions from the pivot.
    rail: Option<(usize, usize, [Vec3; 2])>,
}
impl Region {
    fn new(points: &[Vec3], flat: impl Fn(Vec3) -> XY) -> Self {
        let mut bounds = Aabb::empty();
        for &p in points {
            bounds.include(p);
        }
        let pad = Vec3::from_array([PAD; 3]);
        bounds.min = bounds.min - pad;
        bounds.max += pad;
        Self {
            bounds,
            outline: points.iter().copied().map(flat).collect(),
            rail: None,
        }
    }
    fn touches(&self, other: &[Vec<XY>]) -> Result<bool> {
        volume::overlaps(std::slice::from_ref(&self.outline), other, true, PAD)
    }
}

/// Index the moving patches, not a second copy of all the document edges.
struct Sweep {
    patches: Vec<Region>,
    tree: Option<Bvh4>,
}
impl Sweep {
    fn new(patches: Vec<Region>) -> Self {
        let tree = (patches.len() > 1).then(|| {
            Bvh4::build(
                patches.len(),
                |i| patches[i].bounds,
                |i| patches[i].bounds.center(),
            )
        });
        Self { patches, tree }
    }
    fn check(&self, bounds: &Aabb, mut test: impl FnMut(&Region) -> Result<bool>) -> Result<()> {
        let mut check = |r: &Region| {
            if r.bounds.overlaps(bounds, 0.) && test(r)? {
                return Err(stopped());
            }
            Ok(())
        };
        let Some(tree) = &self.tree else {
            return check(&self.patches[0]);
        };
        let mut result = Ok(());
        tree.for_each_aabb_overlap(bounds, 0., |leaf| {
            for &i in leaf {
                if result.is_err() {
                    return;
                }
                result = check(&self.patches[i as usize]);
            }
        });
        result
    }
}

impl Slide {
    pub(super) fn check(
        &self,
        g: &SurfaceGraph<'_>,
        distance: f64,
        positions: &[VertexPosition],
    ) -> Result<()> {
        let m = g.mesh;
        let old = |i| Vec3::from_array(m.points[i]);
        let changed: HashMap<_, _> = positions
            .iter()
            .map(|p| (p.vertex, Vec3::from_array(p.point)))
            .collect();
        if changed.len() != positions.len() {
            return Err(unsupported());
        }
        let new = |i| changed.get(&i).copied().unwrap_or_else(|| old(i));
        let [a, b] = self.chain.ends();
        let origin = self.origin;
        let [axis, across] = plane_axes(old(a), self.normal, old(b));
        let flat = |p: Vec3| -> XY {
            let d = p - origin;
            [d.dot(axis), d.dot(across)]
        };
        let segment = Projection::new(new(a).to_array(), new(b).to_array());
        let main = Region::new(&[old(a), old(b), new(b), new(a)], flat);
        profile::checked_area(&main.outline).map_err(|_| stopped())?;
        let mut patches = vec![main];
        let mut last = f64::NEG_INFINITY;
        for s in &self.chain.stations {
            let v = s.vertex;
            let p = old(v);
            let q = new(v);
            if ((q - p).dot(self.direction) - distance).abs() >= TOL
                || (q - origin).dot(self.normal).abs() >= TOL
                || segment.off2(q.to_array()) >= TOL * TOL
            {
                return Err(precision());
            }
            let at = (q - origin).dot(axis);
            if at - last <= GAP {
                return Err(stopped());
            }
            last = at;
            if let Some(edges) = s.rails {
                let [u, w] = edges.map(|e| other(g, e, v));
                if changed.contains_key(&u) || changed.contains_key(&w) {
                    return Err(unsupported());
                }
                for i in [u, w] {
                    let fixed = old(i);
                    if !super::super::intersections::collinear(
                        [fixed.to_array(), p.to_array()],
                        q.to_array(),
                    ) {
                        let mut patch = Region::new(&[fixed, p, q], flat);
                        patch.rail =
                            Some((i, v, [(p - fixed).normalized(), (q - fixed).normalized()]));
                        patches.push(patch);
                    }
                    let toward = fixed - p;
                    if (old(i) - q).dot(toward.normalized()) <= GAP {
                        return Err(stopped());
                    }
                }
                if Projection::new(m.points[u], m.points[w]).off2(q.to_array()) >= TOL * TOL {
                    return Err(precision());
                }
            }
        }
        let sweep = Sweep::new(patches);
        // Every fixed edge is significant, including holes, wires and edges
        // of other faces. A rail incident to this station is allowed to meet
        // it, but not to rotate across a different edge at its fixed end.
        for &[u, v] in &m.edges {
            let moved = [changed.contains_key(&u), changed.contains_key(&v)];
            if moved == [true, true] || (sweep.tree.is_none() && moved.contains(&true)) {
                continue;
            }
            let line = [old(u), old(v)];
            let Some(near) = volume::height_band(
                line,
                line.map(|p| (p - origin).dot(self.normal)),
                [-PAD, PAD],
            ) else {
                continue;
            };
            let mut bounds = Aabb::empty();
            bounds.include(near[0]);
            bounds.include(near[1]);
            sweep.check(&bounds, |region| {
                if let Some((pivot, station, [from, to])) = region.rail {
                    if [u, v].contains(&station) {
                        return Ok(false);
                    }
                    if [u, v].contains(&pivot) {
                        let dir = (old(if u == pivot { v } else { u }) - old(pivot)).normalized();
                        let angle = from.dot(to) - 1e-12;
                        return Ok(dir.dot(from) >= angle && dir.dot(to) >= angle);
                    }
                } else if moved.contains(&true) {
                    return Ok(false);
                }
                if !volume::meets_segment(&region.bounds, near.map(|p| p.to_array())) {
                    return Ok(false);
                }
                region.touches(&[near.map(flat).to_vec()])
            })?;
        }
        for (face, rings) in m.faces.iter().enumerate() {
            if self.faces.contains(&face) {
                for (i, ring) in rings.iter().enumerate() {
                    let xy = ring.iter().map(|&v| flat(new(v))).collect::<Vec<_>>();
                    let area = profile::checked_area(&xy).map_err(|_| stopped())?;
                    if (area > 0.) != (i == 0) {
                        return Err(stopped());
                    }
                }
                continue;
            }
            let mut bounds = Aabb::empty();
            for &i in rings.iter().flatten() {
                bounds.include(old(i));
            }
            let mut projected = None;
            sweep.check(&bounds, |region| {
                // The shared pivot is a legal contact. Its incident edges
                // were checked above, and the far side is in the main strip.
                if region
                    .rail
                    .is_some_and(|(pivot, _, _)| rings.iter().any(|r| r.contains(&pivot)))
                    || !volume::meets_face(&region.bounds, &m.points, rings)?
                {
                    return Ok(false);
                }
                let height = |i: &usize| (old(*i) - origin).dot(self.normal);
                if rings.iter().flatten().all(|i| height(i) > PAD)
                    || rings.iter().flatten().all(|i| height(i) < -PAD)
                {
                    return Ok(false);
                }
                let other = projected.get_or_insert_with(|| {
                    rings
                        .iter()
                        .map(|r| r.iter().map(|&i| flat(old(i))).collect())
                        .collect::<Vec<_>>()
                });
                region.touches(other)
            })?;
        }
        Ok(())
    }
}
