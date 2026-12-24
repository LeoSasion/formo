// SPDX-License-Identifier: GPL-3.0-or-later
//! Move whole coordinate planes of an orthogonal extrusion. Every old
//! coordinate maps to exactly one new one in the same order. This keeps
//! splits, opening corners, attributes and dimension anchors on their roles.
use super::{coordinate, fail, Mesh, Result};

const BAD_PLANES: &str = "Supply each distinct local X and Y coordinate once, in increasing order.";

pub(in crate::model) fn orthogonal_profile(points: &[super::Point], edges: &[[usize; 2]]) -> bool {
    edges.iter().all(|&[a, b]| {
        let [u, v, _] = points[a];
        let [p, q, _] = points[b];
        u == p || v == q
    })
}

struct Planes {
    old: Vec<f64>,
    new: Vec<f64>,
}

impl Planes {
    fn new(mut old: Vec<f64>, mut new: Vec<f64>, scale: f64) -> Result<Self> {
        old.sort_unstable_by(f64::total_cmp);
        old.dedup();
        if new.len() != old.len() {
            return fail("profile_planes", BAD_PLANES);
        }
        for v in &mut new {
            let requested = *v * scale;
            *v = coordinate(requested)?;
            if (*v - requested).abs() >= super::DISPLAY_TOLERANCE_M {
                return fail("precision", "A resized profile plane would lose precision.");
            }
        }
        if new.windows(2).any(|pair| pair[0] >= pair[1]) {
            return fail("profile_planes", BAD_PLANES);
        }
        Ok(Self { old, new })
    }

    fn map(&self, v: f64) -> f64 {
        // This is one of the finite coordinates used to construct the table.
        // Treat both signs of zero as one plane, retaining the sign per corner.
        let i = self.old.partition_point(|&u| u < v);
        if v == self.new[i] {
            v
        } else {
            self.new[i]
        }
    }
}

impl Mesh {
    pub(in crate::model) fn resize_prism(
        &mut self,
        x: Vec<f64>,
        y: Vec<f64>,
        height: f64,
        scale: f64,
    ) -> Result<()> {
        if !self.is_solid() || self.has_rims() {
            return fail(
                "not_prism",
                "Choose a box or an orthogonal profile extrusion.",
            );
        }
        let Some(original) = self.wire_mesh.as_deref() else {
            let x = Planes::new(vec![0., self.size[0]], x, scale)?;
            let y = Planes::new(vec![0., self.size[1]], y, scale)?;
            if x.new[0] != 0. || y.new[0] != 0. {
                return fail("profile_planes", "A box starts at its local origin.");
            }
            self.size = Self::cuboid(x.new[1], y.new[1], height * scale)?.size;
            return Ok(());
        };
        if !orthogonal_profile(&original.points, &original.edges) {
            return fail("not_orthogonal", "Each base edge must follow local X or Y.");
        }
        let base = &original.points[..original.points.len() / 2];
        let x = Planes::new(base.iter().map(|p| p[0]).collect(), x, scale)?;
        let y = Planes::new(base.iter().map(|p| p[1]).collect(), y, scale)?;
        if x.old == x.new && y.old == y.new {
            return self.set_height(height * scale);
        }
        let mut next =
            self.remap_profile(original, height * scale, |[u, v]| [x.map(u), y.map(v)])?;
        next.edits = self.edits.clone();
        *self = next;
        Ok(())
    }

    /// Revalidate and triangulate the source loops once. The bottom cap of
    /// a solid uses the reverse of the original planar boundary.
    pub(super) fn remap_profile(
        &self,
        original: &super::WireMesh,
        height: f64,
        map: impl Fn([f64; 2]) -> [f64; 2],
    ) -> Result<Self> {
        let base = &original.points[..original.points.len() / if self.is_solid() { 2 } else { 1 }];
        let ring = |indices: &[usize]| {
            let mut points: Vec<_> = indices
                .iter()
                .map(|&i| {
                    let [u, v, _] = base[i];
                    map([u, v])
                })
                .collect();
            if self.is_solid() {
                points.reverse();
            }
            points
        };
        let mut next = Self::stored_profile(
            ring(&original.faces[0]),
            original.holes_at(0).iter().map(|r| ring(r)).collect(),
            base.iter()
                .enumerate()
                .filter_map(|(i, p)| p[2].is_sign_negative().then_some(i)),
        )?;
        if self.is_solid() {
            next.extrude(height)?;
        } else {
            // A filled wire may list the same boundary in any directed
            // edge order. Reuse that order only on identical indexed loops.
            let flat = std::sync::Arc::make_mut(next.wire_mesh.as_mut().expect("stored profile"));
            if flat.faces == original.faces && flat.holes == original.holes {
                flat.edges.clone_from(&original.edges);
            }
        }
        let rebuilt = next.wire();
        if rebuilt.edges != original.edges
            || rebuilt.faces != original.faces
            || rebuilt.holes != original.holes
        {
            return fail(
                "protected_mesh",
                "Cannot retain the original edge and face identities.",
            );
        }
        Ok(next)
    }
}
