// SPDX-License-Identifier: GPL-3.0-or-later
//! A scoped read of the original editable graph. Do not use the tessellated
//! analysis surface or infer incidence from a closed-solid assumption.
mod connectivity;
mod diagnosis;
pub(super) use diagnosis::{diagnose, SkinCache};
mod intersections;
mod sections;
mod volume;
pub(super) use connectivity::neighborhoods;
pub(super) use intersections::IntersectionBudget;
pub use intersections::StrokeSight;
pub(super) use sections::SectionBudget;
mod edit;
mod lineage;
mod linked;
mod offset;
mod opening;
pub(super) use opening::edit_controls;
pub use opening::{Opening, Panel, Rim};
mod pull;
mod scaling;
mod seam;
use super::{fail, geometry::Mesh, Result};
use formo_api::{Failure, MeshTopology};
pub(super) use lineage::{
    apply, handle, resolve, restore, surface_target, transfer_vertices, Mutation, Snapshot,
};
pub(super) use offset::isolated;
pub use opening::EditControls;
pub(super) use pull::pull_target;
pub use seam::{Divider, Dividers};

pub(super) fn check_source(
    edit: &formo_api::TopologyEdit,
    explicit: bool,
    graph: &MeshTopology,
) -> Result<()> {
    if !explicit && matches!(edit, formo_api::TopologyEdit::PullFace { .. }) {
        return fail("pull_scope", "Use extrusion for a compact planar profile.");
    }
    use formo_api::TopologyEdit as Edit;
    // Keep editable orthogonal prisms with openings parametric. Planar
    // profiles with holes and ordinary boxes still support a face division.
    let protected = !explicit
        && match edit {
            Edit::MoveOpeningEdge { .. } | Edit::MovePartitionEdge { .. } => true,
            Edit::MoveElement { .. }
            | Edit::InsetRectangle { .. }
            | Edit::InsetLoop { .. }
            | Edit::CutFace { .. }
            | Edit::CutAcross { .. }
            | Edit::SplitFace { .. } => {
                let has_holes = graph.faces.iter().any(|f| f.len() > 1);
                (matches!(edit, Edit::InsetRectangle { .. }) && has_holes)
                    || ((has_holes || graph.faces.iter().any(|f| f[0].len() > 4))
                        && graph.points.iter().any(|p| p[2] != graph.points[0][2])
                        && super::geometry::orthogonal_profile(&graph.points, &graph.edges))
            }
            _ => false,
        };
    if protected {
        return fail(
            "opening_scope",
            "Use resize_prism to keep the parametric wall editable.",
        );
    }
    Ok(())
}

fn invalid() -> Failure {
    Failure::new("geometry", "Cannot read a consistent indexed mesh.")
}

/// FM and workbench builders allocate vertices on first use in the edge list.
/// Translate every original face ring to those same ordinals.
pub(super) fn local(mesh: &Mesh) -> Result<MeshTopology> {
    local_wire(&mesh.wire())
}

fn local_wire(wire: &super::geometry::WireMesh) -> Result<MeshTopology> {
    let mut ranks = vec![usize::MAX; wire.points.len()];
    let mut out = MeshTopology {
        points: Vec::with_capacity(ranks.len()),
        edges: Vec::with_capacity(wire.edges.len()),
        faces: Vec::with_capacity(wire.faces.len()),
        ..Default::default()
    };
    for (i, pair) in wire.edges.iter().enumerate() {
        let mut row = [0, 0];
        for (j, &id) in pair.iter().enumerate() {
            let rank = ranks.get_mut(id).ok_or_else(invalid)?;
            if *rank == usize::MAX {
                *rank = out.points.len();
                out.points.push(wire.points[id]);
            }
            row[j] = *rank;
        }
        out.edges.push(row);
        let flags = wire.flags(i);
        if flags & 1 != 0 {
            out.soft.push(i);
        }
        if flags & 2 != 0 {
            out.hidden.push(i);
        }
        if wire.edge_roles.get(i).is_some_and(|&r| r != 0) {
            out.curved.push(i);
        }
    }
    if out.points.len() != ranks.len() {
        return Err(invalid());
    }
    for (i, outer) in wire.faces.iter().enumerate() {
        let rings = std::iter::once(outer).chain(wire.holes_at(i));
        out.faces.push(
            rings
                .map(|ring| ring.iter().map(|&id| ranks[id]).collect())
                .collect(),
        );
    }
    Ok(out)
}

/// Charge each definition once in the same reply. No inference of solidity:
/// free edges, repeated faces and non-manifold incidence are useful input.
pub(super) fn charge(data: &MeshTopology, remaining: &mut usize) -> Result<()> {
    let n = data.points.len();
    let ne = data.edges.len();
    let corners = data.faces.iter().flatten().map(Vec::len).sum::<usize>();
    let cost = n + 2 * ne + corners;
    if n > 8192 || ne > 32768 || data.faces.len() > 8192 || corners > 32768 {
        return Err(topology_limit());
    }
    let next = remaining.checked_sub(cost).ok_or_else(topology_limit)?;
    if n == 0
        || data
            .points
            .iter()
            .flatten()
            .any(|v| !v.is_finite() || v.abs() > 1e9)
        || data.edges.iter().flatten().any(|&i| i >= n)
        || data.faces.iter().any(Vec::is_empty)
        || data
            .faces
            .iter()
            .flatten()
            .any(|r| r.len() < 3 || r.iter().any(|&i| i >= n))
        || [&data.soft, &data.hidden, &data.curved]
            .into_iter()
            .flatten()
            .any(|&i| i >= ne)
    {
        return Err(invalid());
    }
    *remaining = next;
    Ok(())
}

pub(super) fn topology_limit() -> Failure {
    Failure::new("limit", "Request a smaller selection of mesh definitions.")
}
