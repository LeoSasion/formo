// SPDX-License-Identifier: GPL-3.0-or-later
//! Follow an original ring through directed side faces. The same walk
//! relates a moving cap to its support and the two skins of a through cut.
use super::SurfaceGraph;
use crate::model::topology::pull::same_seam;
use sculta_core::math::Vec3;

pub(in crate::model::topology) struct Strip {
    pub face: usize,
    pub ring: usize,
    /// Far vertices and side faces in source-loop order.
    pub vertices: Vec<usize>,
    pub walls: Vec<usize>,
}

pub(in crate::model::topology) struct Walls {
    pub vertices: Vec<usize>,
    pub walls: Vec<usize>,
    pub far: Vec<formo_api::EdgeUse>,
}

impl SurfaceGraph<'_> {
    // The same walk is used before deciding whether the rim is a hole
    // of one host or a series of outer edges belonging to several faces.
    pub(in crate::model::topology) fn side_walls(&self, face: usize, ring: usize) -> Option<Walls> {
        let count = self.mesh.faces[face][ring].len();
        let mut vertices = Vec::with_capacity(count);
        let mut walls = Vec::with_capacity(count);
        let mut far = Vec::with_capacity(count);
        let mut next = None;
        for &u in self.corners.face(face).iter().filter(|u| u.ring == ring) {
            let wall = self.twin(u)?;
            let ([a, b], foot) = self.across_quad(wall)?;
            if next.is_some_and(|i| i != a) {
                return None;
            }
            vertices.push(a);
            next = Some(b);
            walls.push(wall.face);
            far.push(foot);
        }
        if next != vertices.first().copied() {
            return None;
        }
        Some(Walls {
            vertices,
            walls,
            far,
        })
    }

    pub(in crate::model::topology) fn inner_host(
        &self,
        face: usize,
        sides: &Walls,
    ) -> Option<(usize, usize)> {
        let mut target = None;
        for &foot in &sides.far {
            let host = self.twin(foot)?;
            if host.ring == 0
                || host.face == face
                || *target.get_or_insert((host.face, host.ring)) != (host.face, host.ring)
            {
                return None;
            }
        }
        let (face, ring) = target?;
        same_seam(&self.mesh.faces[face][ring], &sides.vertices).then_some((face, ring))
    }

    pub(in crate::model::topology) fn strip(&self, face: usize, ring: usize) -> Option<Strip> {
        let sides = self.side_walls(face, ring)?;
        let (face, ring) = self.inner_host(face, &sides)?;
        Some(Strip {
            face,
            ring,
            vertices: sides.vertices,
            walls: sides.walls,
        })
    }
}

/// Find one translation consistent with every stored corner of both rings.
pub(in crate::model::topology) fn translation(
    p: impl Fn(usize) -> Vec3,
    rim: &[usize],
    cap: &[usize],
    normal: Vec3,
) -> Option<f64> {
    // Measure the feasible translation axis by axis. A fitted dot
    // product may exceed one coordinate's file tolerance even when
    // all three rounded coordinates came from a valid first stroke.
    let mut lo = f64::NEG_INFINITY;
    let mut hi = f64::INFINITY;
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for (&a, &b) in rim.iter().zip(cap) {
        let delta = p(b) - p(a);
        let d = delta.dot(normal);
        min = min.min(d);
        max = max.max(d);
        for (x, axis) in delta.to_array().into_iter().zip(normal.to_array()) {
            if axis == 0. {
                if x.abs() >= 0.00005 {
                    return None;
                }
                continue;
            }
            let left = (x - 0.00005) / axis;
            let right = (x + 0.00005) / axis;
            lo = lo.max(left.min(right));
            hi = hi.min(left.max(right));
        }
    }
    if !(min > 0.0001 || max < -0.0001) || lo >= hi {
        return None;
    }
    let projected = (min + max) * 0.5;
    let level = if lo < projected && projected < hi {
        projected
    } else {
        (lo + hi) * 0.5
    };
    Some(level)
}
