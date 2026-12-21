// SPDX-License-Identifier: GPL-3.0-or-later
//! A displaced panel is recoverable from the original edges alone.
//! Follow its walls back to the original supporting edges. Never infer an edit
//! from bounding boxes or the last tool used before saving the document.
use super::super::connectivity::translation;
use super::{coplanar, plane, same_seam, Region, SurfaceGraph, Vec3};

pub(super) struct Island {
    pub face: usize,
    /// None while a separate panel is flush with its enclosing cap.
    pub level: Option<f64>,
}

pub(super) struct Extension {
    /// Corresponds one-for-one to the current cap, in the cap's own winding.
    pub rims: Vec<Vec<usize>>,
    pub islands: Vec<Island>,
    pub walls: Vec<usize>,
    pub level: f64,
}

impl SurfaceGraph<'_> {
    pub(super) fn extension(&self, face: usize) -> Option<Region> {
        let mesh = self.mesh;
        let cap = mesh.faces.get(face)?.first()?;
        if cap.iter().any(|&i| self.corners.degree(i) != 3) {
            return None;
        }
        let sides = self.side_walls(face, 0)?;
        let host = self.inner_host(face, &sides);
        let rim = sides.vertices;
        let mut walls = sides.walls;

        // Use the original seam to recover the axis. Re-fitting a rounded
        // moving cap after every stroke could accumulate a lateral drift.
        let (origin, normal, _) = plane(&mesh.points, &rim).ok()?;
        if plane(&mesh.points, cap).ok()?.1.dot(normal) <= 0. {
            return None;
        }
        let p = |i: usize| Vec3::from_array(mesh.points[i]);
        let level = translation(p, &rim, cap, normal)?;
        let (adjacent, patch) = if let Some((host, _)) = host {
            let base = &mesh.faces[host];
            if !base
                .iter()
                .all(|r| coplanar(&mesh.points, origin, normal, r))
                || plane(&mesh.points, &base[0]).ok()?.1.dot(normal) <= 0.
            {
                return None;
            }
            (vec![host], None)
        } else {
            let partition = self.partition(&rim, &sides.far, origin, normal, Some(level))?;
            (Vec::new(), Some(partition))
        };
        // A closed stroke on the cap may leave complete, separately
        // selectable islands. A later pull of the surrounding surface
        // keeps each island in place, stretching only its side walls.
        let mut rims = vec![rim];
        let mut islands = Vec::new();
        let mut uses = &self.corners.face(face)[cap.len()..];
        for (index, hole) in mesh.faces[face].iter().enumerate().skip(1) {
            let (row, tail) = uses.split_at(hole.len());
            uses = tail;
            let floor = |ring: &[usize], seam: &[formo_api::EdgeUse]| {
                let peer = self.twin(seam[0])?;
                let [other] = mesh.faces[peer.face].as_slice() else {
                    return None;
                };
                if peer.ring != 0
                    || peer.face == face
                    || !same_seam(other, ring)
                    || !seam
                        .iter()
                        .all(|&u| self.twin(u).is_some_and(|n| n.face == peer.face))
                    || plane(&mesh.points, other).ok()?.1.dot(normal) <= 0.
                {
                    return None;
                }
                Some(peer.face)
            };
            patch.as_ref()?;
            let (seat, inner) = if hole.iter().all(|&i| self.corners.degree(i) == 2) {
                let id = floor(hole, row)?;
                (
                    hole.clone(),
                    Island {
                        face: id,
                        level: None,
                    },
                )
            } else {
                if hole.iter().any(|&i| self.corners.degree(i) != 3) {
                    return None;
                }
                let strip = self.side_walls(face, index)?;
                let id = floor(&strip.vertices, &strip.far)?;
                let dz = translation(p, &strip.vertices, hole, normal)?;
                walls.extend(strip.walls);
                (
                    strip.vertices,
                    Island {
                        face: id,
                        level: Some(dz),
                    },
                )
            };
            if !coplanar(&mesh.points, p(seat[0]), normal, &seat) {
                return None;
            }
            rims.push(seat);
            islands.push(inner);
        }
        walls.sort_unstable();
        if walls.windows(2).any(|w| w[0] == w[1]) {
            return None;
        }

        Some(Region {
            origin,
            normal,
            free: false,
            adjacent,
            extension: Some(Extension {
                rims,
                walls,
                level,
                islands,
            }),
            patch,
        })
    }
}
