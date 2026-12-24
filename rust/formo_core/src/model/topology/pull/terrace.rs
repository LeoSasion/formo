// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared steps between planar patches. Each contact is proved from one
//! directed common edge and the two complete boundary walks. There are no
//! assumptions about the number or order of other faces on the sheet.
use super::super::{connectivity::translation, edit::visible_face};
use super::{
    extension::Extension, fail, plane, MeshAttributes, Region, Result, SurfaceGraph, Vec3,
};
use formo_api::EdgeUse;
use std::borrow::Cow;
mod fan;
pub(in crate::model::topology) use fan::Junctions;
mod level;
mod relevel;
pub(super) use level::{Attach, Side, Stitch};
pub(super) use relevel::Relevel;
mod restore;
mod ridge;
use ridge::Role;

#[derive(Clone, Copy)]
struct Contact {
    wall: usize,
    flip: bool,
    step: Option<usize>,
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Height {
    Below,
    Flush,
    Above,
}

pub(super) struct Join {
    pub peer: usize,
    pub base: Option<usize>,
    /// One shared foot for a corner, or all feet of a continuous wall strip.
    pub seam: Vec<usize>,
    pub rim: Vec<usize>,
    pub covered: Vec<usize>,
    pub neighbors: Vec<EdgeUse>,
    // The far endpoints are in the same order as the selected edge.
    at: usize,
    ledge: Vec<usize>,
    contacts: Vec<Contact>,
    peer_level: f64,
    current: f64,
}

// Every retained or newly created corner must split the same finite
// spine. Bounds on the three coordinates separately cannot prove that.
fn on_spine(foot: [f64; 3], high: [f64; 3], low: [f64; 3]) -> bool {
    let line = crate::segment::Projection::new(foot, high);
    let t = line.parameter(low);
    t > 0. && t < 1. && line.off2(low) < 0.00005_f64.powi(2)
}

impl Join {
    pub(super) fn lower_span(&self, n: usize) -> impl Iterator<Item = usize> + '_ {
        let count = if self.current > 0. && self.current < self.peer_level {
            self.contacts.len()
        } else {
            0
        };
        (0..count).map(move |i| (self.at + i) % n)
    }

    pub(super) fn pull_level(&self) -> Option<formo_api::PullLevel> {
        let distance_m = self.peer_level - self.current;
        (distance_m.abs() > 0.0001).then_some(formo_api::PullLevel {
            face: self.peer,
            distance_m,
        })
    }

    pub(super) fn check_spines(
        &self,
        mesh: &formo_api::MeshTopology,
        face: usize,
        cap: &[[f64; 3]],
        height: Height,
        normal: Vec3,
        by: f64,
    ) -> Result<()> {
        if height == Height::Flush {
            return Ok(());
        }
        let points = &mesh.points;
        let ring = &mesh.faces[face][0];
        for (i, &other) in self.ledge.iter().enumerate() {
            let at = (self.at + i) % ring.len();
            // A whole-panel fit may shift the height at this endpoint.
            // Check the local gap both as requested and as stored.
            let fixed = Vec3::from_array(points[other]);
            let foot = points[self.seam[i]];
            let local = (fixed - Vec3::from_array(foot)).dot(normal);
            let requested = (Vec3::from_array(points[ring[at]]) - fixed).dot(normal) + by;
            let stored = (Vec3::from_array(cap[at]) - fixed).dot(normal);
            let sign = if height == Height::Above { 1. } else { -1. };
            if sign * (self.current + by - local) <= 0.0001
                || sign * requested <= 0.0001
                || sign * stored <= 0.0001
            {
                return fail("precision", "A shared corner would lose its clearance.");
            }
            let (high, low) = if height == Height::Above {
                (cap[at], points[other])
            } else {
                (points[other], cap[at])
            };
            if !on_spine(foot, high, low) {
                return fail("precision", "A cap corner would leave the adjoining wall.");
            }
        }
        Ok(())
    }

    /// Resolve the contact once, before testing obstacles. A rounded
    /// diagonal displacement can be off by more than the single-axis
    /// bound along its normal. In that case require both exact stored
    /// matches as well as the ordinary per-coordinate precision check.
    pub(super) fn resolve(
        &self,
        points: &[[f64; 3]],
        rim: &[usize],
        normal: Vec3,
        z: f64,
    ) -> Result<Height> {
        let gap = z - self.peer_level;
        let matches = || {
            self.ledge.iter().enumerate().all(|(i, &tip)| {
                let foot = rim[(self.at + i) % rim.len()];
                let exact = Vec3::from_array(points[foot]) + normal * z;
                super::precise_point(exact.to_array(), "The stored ledge is out of range.")
                    .is_ok_and(|stored| stored == points[tip])
            })
        };
        let flush = gap.abs() < 0.00005 - 1e-12 || gap.abs() <= 0.0001 && matches();
        if z <= 0.0001 || gap.abs() <= 0.0001 && !flush {
            return fail(
                "pull_depth",
                "Maintain clearance above the support and between adjoining caps.",
            );
        }
        Ok(if flush {
            Height::Flush
        } else if gap < 0. {
            Height::Below
        } else {
            Height::Above
        })
    }

    fn previous(&self) -> Height {
        if self.current == self.peer_level {
            Height::Flush
        } else if self.current > self.peer_level {
            Height::Above
        } else {
            Height::Below
        }
    }

    // Inserting, moving or retiring an interior station affects the
    // neighboring shoulder. Lowering a high cap just to its peer does not.
    pub(super) fn changes_shoulder(&self, height: Height) -> bool {
        height == Height::Below || self.current > 0. && self.current < self.peer_level
    }

    /// Only a proven corner or the two feet at a seam may reuse old tips.
    /// Set the whole cap from the same translation, including corners
    /// away from the ledge. Otherwise independent rounding can tilt it.
    pub(super) fn level_tips(
        contacts: &[(&Self, Height)],
        points: &[[f64; 3]],
        rim: &[usize],
        normal: Vec3,
    ) -> Result<(Vec<Option<usize>>, Option<f64>)> {
        let mut tips = Vec::new();
        let mut feet = Vec::new();
        let mut fixed = Vec::new();
        for &(join, h) in contacts {
            if h != Height::Flush {
                continue;
            }
            if tips.is_empty() {
                tips.resize(rim.len(), None);
            }
            for (i, &tip) in join.ledge.iter().enumerate() {
                let at = (join.at + i) % rim.len();
                if let Some(previous) = tips[at].replace(tip) {
                    if previous != tip {
                        return fail("pull_scope", "Two ledges disagree at the same corner.");
                    }
                } else if join.current != 0. {
                    feet.push(rim[at]);
                    fixed.push(tip);
                }
            }
        }
        let height = if feet.is_empty() {
            None
        } else {
            let Some(z) = translation(|i| Vec3::from_array(points[i]), &feet, &fixed, normal)
            else {
                return fail(
                    "precision",
                    "The ledges do not admit a common displacement.",
                );
            };
            Some(z)
        };
        Ok((tips, height))
    }

    pub(super) fn attach(&self, height: Height) -> Attach {
        Attach::new(self, height)
    }

    pub(super) fn accessible(&self, g: &SurfaceGraph<'_>, attrs: &MeshAttributes) -> Result<()> {
        for &id in &self.covered {
            visible_face(attrs, id)?;
            if g.corners.face(id).iter().any(|u| !g.ordinary(u.edge)) {
                return fail(
                    "pull_scope",
                    "Use an intact visible wall with straight edges.",
                );
            }
        }
        Ok(())
    }
}

impl SurfaceGraph<'_> {
    pub(super) fn terrace_feet(&self, face: usize) -> Option<Vec<EdgeUse>> {
        Some(self.walk_panel(face, None)?.feet)
    }

    /// Each contact is oriented in the order of the inspected loop.
    /// Prove the selected boundary and its immediate mates once, without
    /// following an arbitrarily long chain to classify a local operation.
    pub(super) fn terrace(&self, face: usize, allow_new: bool) -> Option<Region> {
        let [ring] = self.mesh.faces.get(face)?.as_slice() else {
            return None;
        };
        if ring.iter().any(|&v| self.corners.degree(v) < 2) {
            return None;
        }
        if let Some(region) = self
            .walk_panel(face, None)
            .and_then(|walk| self.restore_panel(face, walk, false))
        {
            return Some(region);
        }
        if !allow_new {
            return None;
        }
        let (_, normal, _) = plane(&self.mesh.points, ring).ok()?;
        self.restore_panel(face, self.walk_panel(face, Some(normal))?, true)
    }

    fn restore_panel(&self, face: usize, own: restore::Walk, fresh: bool) -> Option<Region> {
        if own.links.is_empty()
            && (fresh
                || self.mesh.faces[face][0]
                    .iter()
                    .all(|&v| self.corners.degree(v) == 3)
                    && own.walls.iter().all(|&f| self.mesh.faces[f][0].len() == 4))
        {
            return None;
        }
        let mesh = self.mesh;
        let points = &mesh.points;
        let p = |v| Vec3::from_array(points[v]);
        let panel = |f: usize| &mesh.faces[f][0];
        let mut reference = None;
        let mut height2 = 0.;
        let mut mates = Vec::new();
        let mut visited = std::collections::HashSet::new();
        // Treat all flush contacts of this cap as one translation. A
        // narrow cap may acquire a tiny tilt when written to the file.
        let mut feet = Cow::Borrowed(own.rim.as_slice());
        let mut tips = Cow::Borrowed(panel(face).as_slice());
        let spans = own.spans()?;
        for span in &spans {
            let link = &span[0];
            let id = link.peer.face;
            if id == face || !visited.insert(id) {
                return None;
            }
            let other = self.walk_panel(id, None)?;
            for link in span {
                if fresh {
                    if !other.feet.contains(&link.foot) {
                        return None;
                    }
                } else if !other
                    .links
                    .iter()
                    .any(|r| r.edge == link.peer && r.peer == link.edge && r.wall == link.wall)
                {
                    return None;
                }
            }
            // Keep the established support for a new or level contact.
            // For an existing step, recover from the higher side, as for
            // the two-panel walk. Validate every other rim on that plane.
            if matches!(link.role, Role::Low | Role::New)
                || link.role == Role::Level && link.edge.reversed == link.wall.reversed
            {
                let span = p(link.ledge[0]) - p(link.seam[0]);
                let z2 = span.dot(span);
                if z2 > height2 {
                    height2 = z2;
                    reference = Some(mates.len());
                }
            }
            if link.role == Role::Level {
                feet.to_mut().extend(&other.rim);
                tips.to_mut().extend(panel(id));
            }
            mates.push(other);
        }
        let (anchor, source) =
            reference.map_or((face, &own.rim), |i| (spans[i][0].peer.face, &mates[i].rim));
        let (origin, normal, _) = plane(points, source).ok()?;
        for (id, ring) in std::iter::once((face, &own.rim)).chain(
            spans
                .iter()
                .zip(&mates)
                .map(|(r, w)| (r[0].peer.face, &w.rim)),
        ) {
            if (id != anchor && plane(points, ring).ok()?.1.dot(normal) < 1. - 5e-9)
                || plane(points, panel(id)).ok()?.1.dot(normal) <= 0.
            {
                return None;
            }
        }
        let level = if fresh {
            0.
        } else {
            translation(p, &feet, &tips, normal)?
        };
        if level < 0. {
            return None;
        }
        let patch = |w: &restore::Walk, z, extra: &[ridge::Link]| {
            let mut shared: Vec<_> = w.links.iter().chain(extra).map(|r| r.foot.edge).collect();
            shared.sort_unstable();
            if shared.windows(2).any(|p| p[0] == p[1]) {
                return None;
            }
            self.partition_around(&w.rim, &w.feet, origin, normal, z, &shared, false)
        };
        let mut active = patch(&own, (!fresh).then_some(level), &[])?;
        for (span, mate) in spans.iter().zip(mates) {
            let link = &span[0];
            let peer = link.peer.face;
            let peer_level = if link.role == Role::Level {
                level
            } else {
                let z = translation(p, &mate.rim, panel(peer), normal)?;
                if z < 0. || (z - level).abs() <= 0.0001 || (level > z) != (link.role == Role::High)
                {
                    return None;
                }
                z
            };
            let support = patch(&mate, Some(peer_level), if fresh { span } else { &[] })?;
            let mut seam = vec![link.seam[0]];
            let mut ledge = vec![link.ledge[0]];
            for link in span {
                seam.push(link.seam[1]);
                ledge.push(link.ledge[1]);
                let mut at_foot = vec![link.wall.face];
                if fresh {
                    at_foot.push(face)
                }
                at_foot.extend(active.base);
                at_foot.extend(support.base);
                let uses = &self.uses[link.foot.edge];
                if at_foot.len() != uses.len()
                    || !uses
                        .iter()
                        .all(|&i| at_foot.contains(&self.corners.at(i).face))
                {
                    return None;
                }
            }
            let mut covered = mate.walls;
            covered.push(peer);
            covered.extend(support.base);
            covered.sort_unstable();
            if covered.windows(2).any(|w| w[0] == w[1]) {
                return None;
            }
            active.joins.push(Join {
                peer,
                base: support.base,
                seam,
                rim: mate.rim,
                covered,
                neighbors: support.neighbors,
                at: link.edge.corner,
                ledge,
                contacts: span.iter().map(|l| l.contact()).collect(),
                peer_level,
                current: level,
            });
        }
        self.complete_corners(&mut active, face, &own.rim, origin, normal, level)?;
        if active.joins.is_empty() {
            return None;
        }
        Some(Region {
            origin,
            normal,
            free: fresh && active.free,
            adjacent: Vec::new(),
            extension: (!fresh).then_some(Extension {
                rims: vec![own.rim],
                walls: own.walls,
                level,
                islands: Vec::new(),
            }),
            patch: Some(active),
        })
    }
}
