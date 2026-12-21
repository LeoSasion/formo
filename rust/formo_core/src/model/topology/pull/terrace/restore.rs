// SPDX-License-Identifier: GPL-3.0-or-later
//! Follow the current panels through the *actual* side edges. A side
//! can carry several stations at either end. The whole fan must account
//! for every station before this walk authorizes an edit.
use super::{ridge::Link, EdgeUse, SurfaceGraph, Vec3};

pub(super) struct Walk {
    pub rim: Vec<usize>,
    pub feet: Vec<EdgeUse>,
    pub walls: Vec<usize>,
    pub links: Vec<Link>,
}

impl SurfaceGraph<'_> {
    pub(super) fn ordered(&self, u: EdgeUse) -> [usize; 2] {
        let mut out = self.mesh.edges[u.edge];
        if u.reversed {
            out.reverse();
        }
        out
    }

    /// A side strip has two transverse edges. Between them both vertical
    /// runs may contain multiple stations belonging to other panels.
    /// This is only a candidate. The column walk proves every such split.
    pub(super) fn across_band(&self, wall: EdgeUse) -> Option<([usize; 2], EdgeUse)> {
        let [ring] = self.mesh.faces[wall.face].as_slice() else {
            return None;
        };
        if wall.ring != 0 || ring.len() < 4 {
            return None;
        }
        if ring.len() == 4 {
            return self.across_quad(wall);
        }
        let p = |i: usize| self.mesh.points[ring[(wall.corner + i) % ring.len()]];
        let mut a = 2;
        let mut b = ring.len() - 1;
        while a + 1 < b && super::on_spine(p(1), p(a + 1), p(a)) {
            a += 1;
        }
        while a + 1 < b && super::on_spine(p(0), p(b - 1), p(b)) {
            b -= 1;
        }
        if a + 1 != b {
            return None;
        }
        let far = self.corners.face(wall.face)[(wall.corner + a) % ring.len()];
        Some((self.ordered(far), far))
    }

    /// Read only this loop. Match the complete walk of each immediate
    /// neighbor separately. Distant panels never require a second scene.
    pub(super) fn walk_panel(&self, face: usize, initial: Option<Vec3>) -> Option<Walk> {
        let [ring] = self.mesh.faces[face].as_slice() else {
            return None;
        };
        let mut joints = vec![None; ring.len()];
        let normal = match initial {
            Some(axis) => axis,
            None => super::plane(&self.mesh.points, ring).ok()?.1,
        };
        let mut links = Vec::new();
        let mut walls = Vec::new();
        let edges = self.corners.face(face);
        for &u in edges {
            let link = match initial {
                Some(normal) => self.new_link(u, normal),
                None => match self.uses[u.edge].len() {
                    2 => self.ridge(u, normal),
                    3 => Some(self.ridge(u, normal)?),
                    _ => return None,
                },
            };
            let Some(link) = link else { continue };
            if initial.is_none() {
                walls.push(link.wall.face);
                walls.extend(link.upper());
            }
            joints[u.corner] = Some((link.seam, link.foot));
            links.push(link);
        }
        if initial.is_some() {
            return Some(Walk {
                rim: ring.clone(),
                feet: edges.to_vec(),
                walls,
                links,
            });
        }
        let mut rim = Vec::with_capacity(ring.len());
        let mut feet = Vec::with_capacity(ring.len());
        let mut next = None;
        for &u in edges {
            let ([a, b], foot) = if let Some(shared) = joints[u.corner] {
                shared
            } else {
                let side = self.twin(u)?;
                walls.push(side.face);
                self.across_band(side)?
            };
            if next.is_some_and(|v| v != a) {
                return None;
            }
            rim.push(a);
            feet.push(foot);
            next = Some(b);
        }
        if next != rim.first().copied() {
            return None;
        }
        walls.sort_unstable();
        if walls.windows(2).any(|w| w[0] == w[1]) {
            return None;
        }
        Some(Walk {
            rim,
            feet,
            walls,
            links,
        })
    }
}
