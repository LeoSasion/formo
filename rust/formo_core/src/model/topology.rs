// SPDX-License-Identifier: GPL-3.0-or-later
//! A scoped read of the original editable graph. Do not use the tessellated
//! analysis surface or infer incidence from a closed-solid assumption.
mod connectivity;
pub(super) mod pieces;
mod diagnosis;
pub(super) use diagnosis::{diagnose, SkinCache};
mod intersections;
mod sections;
pub(super) mod solids;
mod volume;
pub(super) use connectivity::neighborhoods;
pub(super) use intersections::{collinear, IntersectionBudget};
pub use intersections::{SnapLine, StrokeSight};
pub(super) use sections::SectionBudget;
mod edit;
pub(super) mod circular;
pub(super) use edit::{bevel, fold, follow, imprint};
pub(super) mod join;
mod lineage;
mod linked;
pub(super) mod subset;
pub(super) use linked::connected_vertices;
mod offset;
mod opening;
pub(super) use opening::{edit_controls, rectangle_rim};
pub use opening::{Opening, Panel, Rim};
mod pull;
mod scaling;
mod seam;
use super::{fail, geometry::Mesh, Result};
use formo_api::{Failure, MeshTopology};
pub(super) use lineage::{
    apply, apply_for_placements, apply_tracked, copied_circle, copied_wire, handle, resolve, restore, surface_target,
    transfer_vertices, Mutation, Snapshot,
};
pub(super) use offset::isolated;
pub use opening::EditControls;
pub(super) use pull::{pull_target, verify_arc_walls};
pub use seam::{Divider, Dividers};

fn has_depth(graph: &MeshTopology) -> bool {
    graph.points.iter().any(|p| p[2] != graph.points[0][2])
}

fn parametric_wall(graph: &MeshTopology) -> bool {
    graph.faces.iter().any(|f| f.len() > 1 || f[0].len() > 4)
        && has_depth(graph)
        && super::geometry::orthogonal_profile(&graph.points, &graph.edges)
}

// Independent flat profiles use Extrude. Keep the same eligibility for drawing
// hints and writes, including compact prisms read back from FM.
fn compact_pull_source(graph: &MeshTopology) -> bool {
    has_depth(graph) && graph.faces.iter().all(|f| f.len() == 1) && !parametric_wall(graph)
}

pub(super) fn check_source(
    edit: &formo_api::TopologyEdit,
    explicit: bool,
    graph: &MeshTopology,
    scoped_profile: bool,
) -> Result<()> {
    use formo_api::TopologyEdit as Edit;
    // Keep editable orthogonal prisms with openings parametric. Planar
    // profiles with holes and ordinary boxes still support a face division.
    let protected = !explicit
        && match edit {
            // Extrude is a root placement edit. An observed member or
            // component instead needs a definition-local cap with lineage.
            // Limit that route to verified, isolated planar profiles.
            Edit::PullFace { face, .. }
                if !compact_pull_source(graph)
                    && !(scoped_profile
                        && !has_depth(graph)
                        && graph.faces.get(*face).is_some_and(|rings| {
                            isolated(
                                graph.faces.len(),
                                graph.edges.len(),
                                rings.iter().map(Vec::len),
                            )
                        })) =>
            {
                return fail(
                    "pull_scope",
                    "Use extrusion for a flat profile or resize the prism.",
                );
            }
            Edit::MoveOpeningEdge { .. } | Edit::MovePartitionEdge { .. } => true,
            Edit::Bevel { .. }
            | Edit::RoundCorner { .. }
            | Edit::MoveElement { .. }
            | Edit::MoveConnected { .. }
            | Edit::MoveElements { .. }
            | Edit::MoveWithFolds { .. }
            | Edit::CopyWithin { .. }
            | Edit::RotateWithin { .. }
            | Edit::RotateElements { .. } | Edit::RotateWithFolds { .. }
            | Edit::EraseElements { .. }
            | Edit::ReverseFaces { .. }
            | Edit::StyleEdges { .. }
            | Edit::SetHidden { .. }
            | Edit::InsetRectangle { .. }
            | Edit::OffsetFace { .. }
            | Edit::InsetLoop { .. }
            | Edit::InsetCircle { .. }
            | Edit::CutFace { .. }
            | Edit::CutAcross { .. }
            | Edit::SplitFace { .. } => {
                (matches!(edit, Edit::InsetRectangle { .. })
                    && graph.faces.iter().any(|f| f.len() > 1))
                    || parametric_wall(graph)
            }
            _ => false,
        };
    if protected && matches!(edit, Edit::ReverseFaces { .. }) {
        return fail(
            "parametric_wall",
            "Reversing these faces would disable parametric wall editing.",
        );
    }
    if protected && matches!(edit, Edit::EraseElements { .. }) {
        return fail(
            "parametric_detach",
            "This local edit would break a parametric solid. Select the whole object instead.",
        );
    }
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
    if mesh.pictures().is_some() {
        return fail("reference_image", "Pictures have no editable topology.");
    }
    local_wire(&mesh.wire())
}

/// Validate scaled definition coordinates once per immutable projection.
/// Contact and winding checks use the original directed graph, without
/// rebuilding the shared mesh or allocating new topology identities.
pub(in crate::model) fn check_instance_scale(
    wire: &super::geometry::WireMesh,
    factors: [f64; 3],
) -> Result<()> {
    let mut mesh = local_wire(wire)?;
    let original = connectivity::SurfaceGraph::read(&mesh)?;
    let guard = scaling::Guard::read(&original, Some(factors), None)?;
    let mut requested = Vec::with_capacity(mesh.points.len());
    for p in &mut mesh.points {
        let exact = std::array::from_fn(|i| p[i] * factors[i]);
        requested.push(exact);
        *p = super::geometry::precise_point(exact, "Scaled component coordinates lose precision.")?;
    }
    let stored = connectivity::SurfaceGraph::read(&mesh)?;
    linked::validate_shell(&stored, &requested)?;
    guard.check(&mesh, &Default::default())
}

pub(super) fn local_wire(wire: &super::geometry::WireMesh) -> Result<MeshTopology> {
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
