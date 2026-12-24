// SPDX-License-Identifier: GPL-3.0-or-later
//! A straight subdivision need not share a complete loop with one face.
//! Recover a patch from original edge uses, never from a whole-object shape.
use super::{coplanar, plane, same_seam, Region, SurfaceGraph, Vec3};
use formo_api::EdgeUse;
use std::collections::HashSet;

/// Only candidates for original boundary contacts. Sweep validation must
/// still check the complete projected outline of each supporting neighbor.
pub(super) struct Partition {
    pub base: Option<usize>,
    pub free: bool,
    pub forward: bool,
    pub neighbors: Vec<EdgeUse>,
    pub joins: Vec<super::terrace::Join>,
}

impl SurfaceGraph<'_> {
    pub(super) fn partition_region(&self, face: usize, arc: bool) -> Option<Region> {
        let mesh = self.mesh;
        let rings = mesh.faces.get(face)?;
        if !arc && rings.len() != 1 {
            return None;
        }
        let ring = rings.first()?;
        let uses = &self.corners.face(face)[..ring.len()];
        if !uses.iter().any(|u| self.uses[u.edge].len() == 2) {
            return None;
        }
        let (origin, normal, _) = plane(&mesh.points, ring).ok()?;
        let mut patch = self.partition_around(ring, uses, origin, normal, None, &[], false)?;
        self.complete_corners(&mut patch, face, ring, origin, normal, 0.)?;
        let adjacent = if rings.len() == 1 {
            Vec::new()
        } else {
            if !patch.free || !patch.joins.is_empty() {
                return None;
            }
            self.flush_rings(face, true)?.adjacent
        };
        Some(Region {
            origin,
            normal,
            free: patch.free,
            adjacent,
            extension: None,
            patch: Some(patch),
        })
    }

    /// `uses` describes either the selected outer ring or the corresponding
    /// feet of its side walls, in cap order. Subtract only a proven, intact
    /// retained base. An isolated box has no neighboring panels left over.
    /// Each proved shared wall takes the place of a coplanar
    /// neighbor. Recover the base and all other contacts as usual.
    pub(super) fn partition_around(
        &self,
        rim: &[usize],
        uses: &[EdgeUse],
        origin: Vec3,
        normal: Vec3,
        level: Option<f64>,
        shared: &[usize],
        check_base_holes: bool,
    ) -> Option<Partition> {
        let mesh = self.mesh;
        if !coplanar(&mesh.points, origin, normal, rim) {
            return None;
        }
        // Every foot may already be shared. Its wall can belong to
        // either side, so read the base direction from the panel rim.
        let first = *uses.first()?;
        let mut base = None;
        let mut reversed = false;
        if level.is_some() {
            for other in self.adjacent(first) {
                // Only extension() verifies all inner walls against their
                // original base loops. A terrace walk cannot assume them.
                let rings = &mesh.faces[other.face];
                if other.ring != 0 || !check_base_holes && rings.len() != 1 {
                    continue;
                }
                let ring = &rings[0];
                if ring.len() != rim.len() {
                    continue;
                }
                let opposite = ring[other.corner] != rim[0];
                let matched = if opposite {
                    same_seam(ring, rim)
                } else {
                    let mut order = ring.clone();
                    order.reverse();
                    same_seam(&order, rim)
                };
                if matched {
                    if base.replace(other.face).is_some() {
                        return None;
                    }
                    reversed = opposite;
                }
            }
        }
        let mut neighbors = Vec::new();
        let mut free = false;
        let mut forward = (!shared.is_empty()).then_some(true);
        for &u in uses {
            if !self.ordinary(u.edge) {
                return None;
            }
            if shared.binary_search(&u.edge).is_ok() {
                continue;
            }
            let mut outside = self.adjacent(u).filter(|n| Some(n.face) != base);
            let Some(n) = outside.next() else {
                free = true;
                continue;
            };
            if n.ring != 0 || outside.next().is_some() {
                return None;
            }
            let same = n.reversed != u.reversed;
            if *forward.get_or_insert(same) != same {
                return None;
            }
            neighbors.push(n);
        }
        // A standalone prism has no coplanar neighbors. Its entire rim
        // must belong to one reversed base, with no extra incident edges.
        // This is a continuation only, never a fresh partition or a cut.
        let forward = match forward {
            Some(direction) => direction,
            None if reversed
                && rim.iter().all(|&v| self.corners.degree(v) == 3)
                && uses.iter().all(|&u| self.twin(u).map(|n| n.face) == base) =>
            {
                true
            }
            None => return None,
        };
        if let Some(h) = level {
            // With a free boundary the base was left facing into the
            // sheet and an inward pull reversed the cap, not its peers.
            if (free && (base.is_none() || !reversed || h <= 0.)) || (!free && reversed) {
                return None;
            }
        }
        if !(forward || free && level.is_some()) {
            return None;
        }
        let mut checked = HashSet::new();
        for n in &neighbors {
            if checked.insert(n.face) && !self.on_sheet(n.face, origin, normal, forward) {
                return None;
            }
        }
        Some(Partition {
            base,
            free,
            forward,
            neighbors,
            joins: Vec::new(),
        })
    }

    pub(super) fn on_sheet(&self, face: usize, origin: Vec3, normal: Vec3, forward: bool) -> bool {
        let rings = &self.mesh.faces[face];
        let points = &self.mesh.points;
        let sign = if forward { 1. } else { -1. };
        rings.iter().all(|r| coplanar(points, origin, normal, r))
            && plane(points, &rings[0]).is_ok_and(|(_, n, _)| n.dot(normal) * sign > 1. - 5e-11)
    }
}

/// Traverse only the coplanar corner fan connected through the original
/// sheet edges. A disconnected face sharing a vertex is still an obstacle.
impl Partition {
    pub(super) fn contacts(
        &self,
        graph: &SurfaceGraph<'_>,
        region: &Region,
        ring: &[usize],
    ) -> HashSet<(usize, usize)> {
        // The seam has been proved by both walks. A third panel at
        // either endpoint may be reached from just one of the two feet.

        let rim: HashSet<_> = ring
            .iter()
            .chain(self.joins.iter().flat_map(|j| &j.rim))
            .copied()
            .collect();
        let mut reaches = HashSet::new();
        for &first in self
            .neighbors
            .iter()
            .chain(self.joins.iter().flat_map(|j| &j.neighbors))
        {
            for v in graph.mesh.edges[first.edge] {
                let mut u = first;
                while reaches.insert((v, u.face)) {
                    let Some(edge) = graph.around(u, v) else {
                        break;
                    };
                    if graph.mesh.edges[edge.edge].iter().all(|w| rim.contains(w)) {
                        break;
                    }
                    let Some(other) = graph.twin(edge) else { break };
                    if other.ring != 0
                        || !graph.on_sheet(other.face, region.origin, region.normal, self.forward)
                    {
                        break;
                    }
                    u = other;
                }
            }
        }
        reaches
    }
}

/// Test the whole neighboring face, including its holes and every corner
/// away from the shared seam. Test midpoints as well: a chord between
/// two shared vertices can cross the interior without a proper crossing.
pub(super) fn separate(
    source_ids: &[usize],
    source: &[crate::planar::XY],
    ids: &[Vec<usize>],
    other: &[Vec<crate::planar::XY>],
    face: usize,
    allowed: &HashSet<(usize, usize)>,
    gap: f64,
) -> crate::model::Result<bool> {
    use super::super::volume::contains;
    use crate::planar::{segments_meet, XY};
    use crate::segment::Projection;
    let point = |[x, y]: XY| [x, y, 0.];
    let middle = |[p, q]: [XY; 2]| [(p[0] + q[0]) * 0.5, (p[1] + q[1]) * 0.5];
    let close = |segment: [XY; 2], p: XY| {
        Projection::new(point(segment[0]), point(segment[1])).off2(point(p)) <= gap * gap
    };
    let mut shared = false;
    let mut same_edges = HashSet::new();
    for i in 0..source.len() {
        let at = [i, (i + 1) % source.len()];
        let edge = at.map(|k| source_ids[k]);
        let a = at.map(|k| source[k]);
        let mut seam = false;
        for (r, ring) in other.iter().enumerate() {
            for j in 0..ring.len() {
                let at = [j, (j + 1) % ring.len()];
                let peer = at.map(|k| ids[r][k]);
                let b = at.map(|k| ring[k]);
                let mut common = 0;
                for k in 0..2 {
                    if peer.contains(&edge[k]) {
                        if r != 0 || !allowed.contains(&(edge[k], face)) {
                            return Ok(false);
                        }
                        common += 1;
                        shared = true;
                    } else if close(b, a[k]) {
                        return Ok(false);
                    }
                    if !edge.contains(&peer[k]) && close(a, b[k]) {
                        return Ok(false);
                    }
                }
                if common == 2 {
                    seam = true;
                    same_edges.insert(j);
                }
                if common == 0 && segments_meet(a, b, 1e-12) {
                    return Ok(false);
                }
            }
        }
        if !seam && contains(other, middle(a))? {
            return Ok(false);
        }
    }
    if !shared || same_edges.len() == source.len() {
        return Ok(false);
    }
    // With disjoint boundaries, one sample in every nonshared edge also
    // rules out an overlapping wedge or a neighbor wrapping around a hole.
    for (r, ring) in other.iter().enumerate() {
        for j in 0..ring.len() {
            if r == 0 && same_edges.contains(&j) {
                continue;
            }
            let p = middle([ring[j], ring[(j + 1) % ring.len()]]);
            if crate::planar::inside::<formo_api::Failure>(source, p, |_, _| Ok(false))? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
