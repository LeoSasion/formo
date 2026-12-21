// SPDX-License-Identifier: GPL-3.0-or-later
//! Read the common wall at a three-face ledge. At either end the wall
//! continues down a spine shared by both shoulders. A taller neighbor also
//! continues up a second, shorter wall. No face or vertex order is implied.
use super::{on_spine, Contact, EdgeUse, SurfaceGraph, Vec3};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Role {
    New,
    Level,
    High,
    Low,
}

#[derive(Clone, Copy)]
pub(super) struct Link {
    pub edge: EdgeUse,
    pub peer: EdgeUse,
    pub role: Role,
    pub wall: EdgeUse,
    pub foot: EdgeUse,
    pub seam: [usize; 2],
    pub ledge: [usize; 2],
    step: Option<usize>,
}

impl Link {
    pub fn upper(&self) -> Option<usize> {
        self.step.filter(|_| self.role == Role::High)
    }

    pub fn contact(&self) -> Contact {
        Contact {
            wall: self.wall.face,
            step: self.step,
            // When a level cap is lowered, its old neighbor owns the
            // exposed upper part. Keep the paint on its original sides.
            flip: self.role == Role::Level && self.wall.reversed != self.edge.reversed,
        }
    }
}

impl SurfaceGraph<'_> {
    /// Identify a new contact by the *two* end spines of the existing
    /// neighboring panel. Both must be intact before a first attachment.
    pub(super) fn new_link(&self, edge: EdgeUse, normal: Vec3) -> Option<Link> {
        if !(2..=3).contains(&self.uses[edge.edge].len()) {
            return None;
        }
        let p = |i| Vec3::from_array(self.mesh.points[i]);
        let seam = self.ordered(edge);
        let mut found = None;
        for base in self
            .adjacent(edge)
            .filter(|u| u.ring == 0 && u.reversed != edge.reversed)
        {
            let Some((tips, wall)) = self.across_band(base) else {
                continue;
            };
            let Some(peer) = self.twin(wall) else {
                continue;
            };
            if peer.ring != 0
                // Coarse direction only. A slight support tilt over a
                // tall wall can exceed the coordinate tolerance. The
                // actual translation is checked on the recovered plane.
                || !(0..2).all(|i| {
                    let delta = p(tips[i]) - p(seam[i]);
                    let z = delta.dot(normal);
                    z > 0. && z * z * 2. > delta.dot(delta)
                })
            {
                continue;
            }
            if found.is_some() {
                return None;
            }
            found = Some(Link {
                edge,
                peer,
                role: Role::New,
                wall,
                foot: base,
                seam,
                ledge: tips,
                step: None,
            });
        }
        found
    }

    /// On a tall cap, the three-face edge is one quad below the selected
    /// edge. For a low or level cap it is the selected edge itself.
    pub(super) fn ridge(&self, edge: EdgeUse, normal: Vec3) -> Option<Link> {
        let tall = self.uses[edge.edge].len() == 2;
        let junction = if tall {
            self.across_band(self.twin(edge)?)?.1
        } else {
            edge
        };
        let &[i, j, k] = self.uses[junction.edge].as_slice() else {
            return None;
        };
        let mut rows = [i, j, k].map(|i| self.corners.at(i));
        // Distinguish the wall below the junction by both directed
        // shoulders. Their number of incident faces changes at a corner.
        let p = |i| Vec3::from_array(self.mesh.points[i]);
        let mut below = rows.iter().enumerate().filter_map(|(i, &u)| {
            let (far, _) = self.across_band(u)?;
            let near = self.ordered(u);
            (0..2)
                .all(|k| {
                    let d = p(near[k]) - p(far[1 - k]);
                    let z = d.dot(normal);
                    z > 0. && 2. * z * z > d.dot(d)
                })
                .then_some(i)
        });
        let bottom = below.next()?;
        if below.next().is_some() {
            return None;
        }
        rows.swap(2, bottom);
        let [a, b, wall] = rows;
        if a.ring != 0 || b.ring != 0 || a.reversed == b.reversed {
            return None;
        }
        let (_, foot) = self.across_band(wall)?;
        let feet = |u: EdgeUse| {
            let mut out = self.ordered(foot);
            if u.reversed == wall.reversed {
                out.reverse();
            }
            out
        };
        let mut raised = None;
        for (upper, low) in [(a, b), (b, a)] {
            let Some((tips, cap)) = self.across_band(upper) else {
                continue;
            };
            let Some(high) = self.twin(cap) else { continue };
            let points = &self.mesh.points;
            let middle = self.ordered(upper);
            let base = feet(upper);
            // The far edge of the wall runs opposite its near edge.
            if high.ring == 0
                && (0..2).all(|i| on_spine(points[base[i]], points[tips[1 - i]], points[middle[i]]))
            {
                if raised.is_some() {
                    return None;
                }
                raised = Some((upper, high, low));
            }
        }
        let (role, peer, direct, upper) = if let Some((upper, high, low)) = raised {
            if edge == high {
                (Role::High, low, upper, Some(upper.face))
            } else if edge == low {
                (Role::Low, high, low, Some(upper.face))
            } else {
                return None;
            }
        } else if !tall && (edge == a || edge == b) {
            (Role::Level, if edge == a { b } else { a }, edge, None)
        } else {
            return None;
        };
        let mut ledge = self.ordered(peer);
        ledge.reverse();
        Some(Link {
            edge,
            peer,
            role,
            wall,
            foot,
            seam: feet(direct),
            ledge,
            step: upper,
        })
    }
}
