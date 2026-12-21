// SPDX-License-Identifier: GPL-3.0-or-later
//! Move an original edge in a pair of through loops. The four affected
//! vertices travel along their own adjacent supports. No implicit joining,
//! edge replacement or transfer to a nearby occurrence is permitted.
use super::super::{
    connectivity::{translation, Strip},
    volume,
};
use super::{
    gap, plane, precise_point, size, unsupported, MeshTopology, Result, Rim, SurfaceGraph,
    VertexPosition, PRECISION, WELD,
};
use crate::{
    model::{explicit::plane_axes, profile},
    planar::{self, XY},
};
use formo_api::{EdgeUse, Failure, MeshAttributes};
use sculta_core::math::{Aabb, Vec3};

/// Always solve in one frame, even when the user picked the opposite
/// edge. Stored coordinates on the two skins can round differently.
struct Through<'a> {
    mesh: &'a MeshTopology,
    host: usize,
    ring: usize,
    far: Strip,
    normal: Vec3,
    axis: Vec3,
}

impl<'a> Through<'a> {
    fn read(g: &SurfaceGraph<'a>, host: usize, ring: usize) -> Option<Self> {
        let mesh = g.mesh;
        let far = g.strip(host, ring)?;
        let (_, normal, _) = plane(&mesh.points, &mesh.faces[host][0]).ok()?;
        let (_, other, _) = plane(&mesh.points, &mesh.faces[far.face][0]).ok()?;
        let tilt = normal.cross(other);
        if normal.dot(other) >= 0.
            || tilt.dot(tilt) > 1e-10
            || !g.oriented(host)
            || !g.oriented(far.face)
        {
            return None;
        }
        // First try the supports. Small, rounded insets can have their
        // own measurable tilt. A through stroke used the original panel
        // axis, which may be recovered from either stored hole loop.
        let front = &mesh.faces[host][ring];
        let accepts = |axis| {
            translation(
                |i| Vec3::from_array(mesh.points[i]),
                front,
                &far.vertices,
                axis,
            )
            .is_some_and(|d| d < -WELD)
        };
        let axis = [normal, other * -1.]
            .into_iter()
            .find(|&axis| accepts(axis))
            .or_else(|| {
                [front.as_slice(), far.vertices.as_slice()]
                    .into_iter()
                    .filter_map(|r| plane(&mesh.points, r).ok().map(|(_, n, _)| n * -1.))
                    .find(|&axis| axis.dot(normal) > 0. && accepts(axis))
            })?;
        Some(Self {
            mesh,
            host,
            ring,
            far,
            normal,
            axis,
        })
    }

    fn point(&self, i: usize) -> Vec3 {
        Vec3::from_array(self.mesh.points[i])
    }

    fn front(&self) -> &[usize] {
        &self.mesh.faces[self.host][self.ring]
    }

    fn is_through(&self, p: impl Fn(usize) -> Vec3) -> bool {
        translation(p, self.front(), &self.far.vertices, self.axis).is_some_and(|d| d < -WELD)
    }

    fn grip(&self, g: &SurfaceGraph<'_>, u: EdgeUse) -> Option<Rim> {
        let ring = self.front();
        let n = ring.len();
        let i = u.corner;
        let prev = (i + n - 1) % n;
        let next = (i + 1) % n;
        for k in [i, next] {
            for id in [ring[k], self.far.vertices[k]] {
                if g.corners.degree(id) != 3 {
                    return None;
                }
            }
        }
        let wall = g.twin(u)?;
        let (_, opposite) = g.across_quad(wall)?;
        let a = self.point(ring[i]);
        let b = self.point(ring[next]);
        // Hole winding leaves the host material to the left.
        let outward = self.normal.cross(b - a).normalized();
        // A small fitting residual on a very short neighbor can amplify
        // significantly. Solve against each of the four original lines.
        let rate = |tangent| super::super::connectivity::travel_rate(tangent, outward);
        let speeds = |ids: &[usize]| {
            let mut rates = [
                rate(self.point(ids[prev]) - self.point(ids[i]))?,
                rate(self.point(ids[(next + 1) % n]) - self.point(ids[next]))?,
            ];
            if u.reversed {
                rates.swap(0, 1);
            }
            Some(rates)
        };
        let travel = [speeds(ring)?, speeds(&self.far.vertices)?];
        Some(Rim {
            edges: [u.edge, opposite.edge],
            supports: [[self.host, wall.face], [self.far.face, wall.face]],
            flip_back: u.reversed != opposite.reversed,
            outward: outward.to_array(),
            travel,
        })
    }

    /// Require the original order along all three affected support lines.
    /// Area alone cannot distinguish a valid smaller profile from a corner
    /// that crossed its neighbor and formed a new simple polygon.
    fn check(
        &self,
        g: &SurfaceGraph<'_>,
        positions: &[VertexPosition],
        corner: usize,
    ) -> Result<()> {
        let point = |v| {
            positions
                .iter()
                .find(|a| a.vertex == v)
                .map_or_else(|| self.point(v), |a| Vec3::from_array(a.point))
        };
        if !self.is_through(point) {
            return Err(unsupported());
        }
        let front = self.front();
        let origin = self.point(front[0]);
        let [u, v] = plane_axes(origin, self.axis, self.point(front[1]));
        let xy = |p: Vec3| {
            let d = p - origin;
            [d.dot(u), d.dot(v)]
        };
        let project = |ring: &[usize]| ring.iter().map(|&i| xy(self.point(i))).collect::<Vec<_>>();
        let mut bounds = Aabb::empty();
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        let mut sweeps = Vec::new();
        for (face, own, ring) in [
            (self.host, self.ring, front),
            (self.far.face, self.far.ring, self.far.vertices.as_slice()),
        ] {
            let n = ring.len();
            let j = (corner + 1) % n;
            for k in [(corner + n - 1) % n, corner, j] {
                let a = ring[k];
                let b = ring[(k + 1) % n];
                let direction = (self.point(b) - self.point(a)).normalized();
                if (point(b) - point(a)).dot(direction) <= WELD {
                    return Err(size());
                }
            }
            let before = project(ring);
            let after: Vec<_> = ring
                .iter()
                .map(|&i| {
                    for vertex in [self.point(i), point(i)] {
                        bounds.include(vertex);
                        let z = (vertex - origin).dot(self.normal);
                        low = low.min(z);
                        high = high.max(z);
                    }
                    xy(point(i))
                })
                .collect();
            if profile::checked_area(&after).map_err(|_| size())? >= 0.
                || volume::near(&after, &after, WELD, true)
            {
                return Err(size());
            }
            let sweep = [before[corner], before[j], after[j], after[corner]];
            for k in 0..n {
                if k != corner
                    && k != j
                    && (k + 1) % n != corner
                    && planar::outlines_meet(&sweep, &[before[k], before[(k + 1) % n]], 1e-12)
                {
                    return Err(size());
                }
            }
            // A hole or a notch can lie wholly inside the proposed void.
            for (h, other) in self.mesh.faces[face].iter().enumerate() {
                if h == own {
                    continue;
                }
                let outline = project(other);
                let inside = |r: &[XY], x| planar::inside::<Failure>(r, x, |_, _| Ok(false));
                if planar::outlines_meet(&sweep, &outline, 1e-12)
                    || planar::outlines_meet(&after, &outline, 1e-12)
                    || volume::near(&after, &outline, WELD, false)
                    || volume::near(&outline, &after, WELD, false)
                    || inside(&outline, after[0])? != (h == 0)
                    || inside(&after, outline[0])?
                {
                    return Err(if h == 0 { size() } else { gap() });
                }
            }
            // Unchanged air inside the aperture is allowed to contain
            // independent geometry. Only consume the moving strip.
            sweeps.push(sweep.to_vec());
        }
        let bias = Vec3::from_array([WELD; 3]);
        bounds.min = bounds.min - bias;
        bounds.max += bias;
        let contact = |rings: &[Vec<usize>]| -> Result<bool> {
            let height = |i: &usize| (self.point(*i) - origin).dot(self.normal);
            if rings.iter().flatten().all(|i| height(i) < low - WELD)
                || rings.iter().flatten().all(|i| height(i) > high + WELD)
            {
                return Ok(false);
            }
            let other = rings.iter().map(|r| project(r)).collect::<Vec<_>>();
            for shape in &sweeps {
                if volume::overlaps(std::slice::from_ref(shape), &other, true, WELD)? {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        let walls = self
            .far
            .walls
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>();
        for (at, rings) in self.mesh.faces.iter().enumerate() {
            if at != self.host
                && at != self.far.face
                && !walls.contains(&at)
                && volume::meets_face(&bounds, &self.mesh.points, rings)?
                && contact(rings)?
            {
                return Err(unsupported());
            }
        }
        for (edge, uses) in self.mesh.edges.iter().zip(&g.uses) {
            if uses.is_empty()
                && volume::meets_segment(&bounds, edge.map(|v| self.mesh.points[v]))
                && contact(&[edge.to_vec()])?
            {
                return Err(unsupported());
            }
        }
        Ok(())
    }
}

pub(super) fn hints(g: &SurfaceGraph<'_>, rims: &mut Vec<Rim>, blocked: &mut Vec<usize>) {
    for (face, rings) in g.mesh.faces.iter().enumerate() {
        for ring in 1..rings.len() {
            if let Some(cut) = Through::read(g, face, ring).filter(|c| c.host < c.far.face) {
                for u in g.ring(face, ring) {
                    if let Some(grip) = cut.grip(g, u) {
                        rims.push(grip);
                    } else if let Some((_, other)) = g.twin(u).and_then(|wall| g.across_quad(wall))
                    {
                        blocked.extend([u.edge, other.edge]);
                    }
                }
            }
        }
    }
}

pub(super) fn shifted(
    g: &SurfaceGraph<'_>,
    entry: EdgeUse,
    distance: f64,
    attrs: &MeshAttributes,
) -> Result<Vec<VertexPosition>> {
    let wall = g.mate(entry)?;
    let (_, other) = g.across_quad(wall).ok_or_else(unsupported)?;
    let opposite = g.mate(other)?;
    if opposite.ring == 0 {
        return Err(unsupported());
    }
    let u = if entry.face < opposite.face {
        entry
    } else {
        opposite
    };
    let cut = Through::read(g, u.face, u.ring).ok_or_else(unsupported)?;
    let grip = cut.grip(g, u).ok_or_else(unsupported)?;
    grip.visible(g.mesh, attrs)?;
    let mut moved = Vec::with_capacity(4);
    for (side, edge) in grip.edges.into_iter().enumerate() {
        let mut vertices = g.mesh.edges[edge];
        if side == 1 && grip.flip_back {
            vertices.reverse();
        }
        for (vertex, rate) in vertices.into_iter().zip(grip.travel[side]) {
            let point = (cut.point(vertex) + Vec3::from_array(rate) * distance).to_array();
            moved.push(VertexPosition { vertex, point });
        }
    }
    cut.check(g, &moved, u.corner)?;
    for pos in &mut moved {
        pos.point = precise_point(pos.point, PRECISION)?;
        let delta = Vec3::from_array(pos.point) - cut.point(pos.vertex);
        if (delta.dot(Vec3::from_array(grip.outward)) - distance).abs() >= 0.00005 {
            return crate::model::fail("precision", PRECISION);
        }
    }
    cut.check(g, &moved, u.corner)?;
    Ok(moved)
}
