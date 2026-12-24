// SPDX-License-Identifier: GPL-3.0-or-later
//! Scaling and linked movement must preserve orientation and the incidence used by
//! subsequent edits. Check the stored graph, not the intended f64 positions.
use super::{connectivity::SurfaceGraph, fail, opening, seam, MeshTopology, Result};
use crate::{
    model::{explicit::plane, geometry::Point},
    skin::volume::SignedVolume,
};
use formo_api::MeshAttributes;
use sculta_core::math::Vec3;

pub(super) struct Guard {
    scaled: bool,
    normals: Vec<Vec3>,
    shells: Vec<(usize, bool)>,
    controls: opening::Retained,
    dividers: Vec<Vec<usize>>,
    hinge: Vec<usize>,
}

fn dividers(g: &SurfaceGraph<'_>, attrs: Option<&MeshAttributes>) -> Vec<Vec<usize>> {
    let protected = opening::protected_vertices(g.mesh, attrs);
    seam::hints(g, &protected)
        .available
        .into_iter()
        .map(|chain| chain.edges.into_iter().map(|(edge, _)| edge).collect())
        .collect()
}

/// Check every coherently wound closed component separately. A large second
/// shell must not hide inversion of the first. Open and non-manifold parts
/// remain valid editing input, as do disconnected wires.
fn shells(g: &SurfaceGraph<'_>) -> Vec<(usize, bool)> {
    let parts = g.components();
    let mut closed = vec![true; parts.len()];
    for row in &g.uses {
        let Some(&first) = row.first() else { continue };
        let u = g.corners.at(first);
        if row.len() != 2 || g.corners.at(row[1]).reversed == u.reversed {
            closed[parts[u.face]] = false;
        }
    }
    let mut sums = std::collections::BTreeMap::<usize, SignedVolume>::new();
    for (face, &part) in g.mesh.faces.iter().zip(parts) {
        if !closed[part] {
            continue;
        }
        let sum = sums.entry(part).or_default();
        // Holes wind opposite to their outer loop. A signed fan also
        // integrates concave rings without adding any synthetic edges.
        for ring in face {
            for e in ring[1..].windows(2) {
                sum.push([ring[0], e[0], e[1]].map(|v| g.mesh.points[v]));
            }
        }
    }
    sums.into_iter()
        .filter_map(|(i, v)| (v.total != 0.).then_some((i, v.total > 0.)))
        .collect()
}

impl Guard {
    pub(super) fn read(
        g: &SurfaceGraph<'_>,
        factors: Option<Point>,
        attrs: Option<&MeshAttributes>,
    ) -> Result<Self> {
        let mesh = g.mesh;
        let scaled = factors.is_some();
        let factors = factors.unwrap_or([1.; 3]);
        let normals = mesh
            .faces
            .iter()
            .map(|face| {
                let n = plane(&mesh.points, &face[0])?.1.to_array();
                // Inverse transpose for an orientation-preserving diagonal map.
                Ok(Vec3::from_array(std::array::from_fn(|i| n[i] / factors[i])))
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            scaled,
            normals,
            shells: shells(g),
            controls: opening::stored_controls(g),
            hinge: Vec::new(),
            // Moving one vertex can deliberately turn a straight chain into
            // two different directions. Keep the edges and recompute hints.
            dividers: if scaled {
                dividers(g, attrs)
            } else {
                Vec::new()
            },
        })
    }

    // A verified shared edge can change between a sliding divider and a
    // crease. Only complete chains on the fixed axis may change role.
    pub(super) fn hinge(&mut self, edges: Vec<usize>) {
        self.hinge = edges;
    }

    pub(super) fn turn_normals(
        &mut self,
        mesh: &MeshTopology,
        picked: &[bool],
        transform: impl Fn(Point) -> Point,
    ) {
        for (face, n) in mesh.faces.iter().zip(&mut self.normals) {
            if face.iter().flatten().all(|&v| picked[v]) {
                *n = Vec3::from_array(transform(n.to_array()));
            }
        }
    }

    pub(super) fn check(self, mesh: &MeshTopology, attrs: &MeshAttributes) -> Result<()> {
        let g = SurfaceGraph::read(mesh)?;
        for (face, predicted) in mesh.faces.iter().zip(self.normals) {
            let stored = plane(&mesh.points, &face[0])?.1;
            let dot = predicted.dot(stored);
            if !dot.is_finite() || dot <= 0. {
                return fail("precision", "A face would reverse at model precision.");
            }
        }
        if self.shells != shells(&g) {
            return fail(
                "precision",
                "A closed component would collapse or change orientation.",
            );
        }
        self.controls.check_on(&g, attrs, self.scaled, None)?;
        if !self.hinge.is_empty() {
            let off_axis =
                |chain: &&Vec<usize>| !chain.iter().all(|e| self.hinge.binary_search(e).is_ok());
            let current = dividers(&g, Some(attrs));
            if self
                .dividers
                .iter()
                .filter(off_axis)
                .ne(current.iter().filter(off_axis))
            {
                return fail(
                    "opening_controls",
                    "The turn would change another partition chain.",
                );
            }
        } else if !self.dividers.is_empty() && self.dividers != dividers(&g, Some(attrs)) {
            return fail(
                "opening_controls",
                "Scaling would change the editable partition chains.",
            );
        }
        Ok(())
    }
}
