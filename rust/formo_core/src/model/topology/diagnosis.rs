// SPDX-License-Identifier: GPL-3.0-or-later
//! Original skin incidence, before tessellation or coplanar merging.
use super::{invalid, MeshTopology, Result, Snapshot};
use crate::model::{
    analysis::Reuse,
    geometry::{Mesh, Orientation, WireMesh},
};
use crate::skin::{incidence::EdgeIssues, Interior};
use formo_api::SkinDiagnosis;
use std::sync::{Arc, Weak};

struct Source {
    wire: Weak<WireMesh>,
    last_edit: Option<String>,
}

struct Report {
    cost: usize,
    stamp: String,
    findings: SkinDiagnosis,
}

/// Native definitions have immutable wire identity. No workbench scene
/// flags, live handles or placements are retained here.
#[derive(Default)]
pub(in crate::model) struct SkinCache(Reuse<Source, Report>);

impl SkinCache {
    #[cfg(test)]
    pub(in crate::model) fn contains(&self, owner: &str) -> bool {
        self.0
            .find(owner, Orientation::default(), |_| true)
            .is_some()
    }

    pub(in crate::model) fn read(
        &self,
        owner: &str,
        mesh: &Mesh,
        remaining: &mut usize,
    ) -> Result<(String, SkinDiagnosis)> {
        let source = mesh.projection_source();
        let edit = mesh
            .history()
            .and_then(|rows| rows.last())
            .map(|row| row.after.as_str());
        // Local edge incidence does not depend on the placement's axes.
        // An attribute edit can retain the wire but advance the graph stamp.
        let local = Orientation::default();
        if let Some(wire) = &source {
            if let Some(report) = self.0.find(owner, local, |k| {
                k.wire.ptr_eq(wire) && k.last_edit.as_deref() == edit
            }) {
                *remaining = remaining
                    .checked_sub(report.cost)
                    .ok_or_else(super::topology_limit)?;
                return Ok((report.stamp.clone(), report.findings.clone()));
            }
        }
        let before = *remaining;
        let (stamp, findings) = diagnose(Snapshot::new(mesh)?, Vec::new(), remaining)?;
        if let Some(wire) = source {
            let cost = before - *remaining;
            self.0.insert_with(owner, local, cost, || {
                (
                    Source {
                        wire,
                        last_edit: edit.map(str::to_owned),
                    },
                    Arc::new(Report {
                        cost,
                        stamp: stamp.clone(),
                        findings: findings.clone(),
                    }),
                )
            });
        }
        Ok((stamp, findings))
    }
}

pub(in crate::model) fn diagnose(
    mesh: Snapshot,
    partitions: Vec<usize>,
    remaining: &mut usize,
) -> Result<(String, SkinDiagnosis)> {
    super::charge(&mesh.graph, remaining)?;
    Ok((mesh.stamp(), inspect_skin(mesh.graph, partitions)?))
}

fn inspect_skin(mut mesh: MeshTopology, partitions: Vec<usize>) -> Result<SkinDiagnosis> {
    let faces = mesh.faces.len();
    let mut source = Vec::new();
    if !partitions.is_empty() {
        if partitions.last().is_some_and(|&i| i >= faces)
            || partitions.windows(2).any(|w| w[0] >= w[1])
        {
            return Err(invalid());
        }
        // The stamp is already fixed. Compact this private projection only
        // and put matching indices back in the source graph's address space.
        let mut skip = partitions.iter().copied().peekable();
        let mut i = 0;
        mesh.faces.retain(|_| {
            let include = skip.next_if_eq(&i).is_none();
            if include {
                source.push(i);
            }
            i += 1;
            include
        });
    }
    let mut internal = Interior::new(&mesh.faces);
    let mut uses = vec![[0_u32; 2]; mesh.edges.len()];
    let degree = mesh.visit_edges(|step| {
        uses[step.edge][usize::from(step.reversed)] += 1;
        internal.visit(step.face, step.edge);
    })?;
    let (mut duplicate_faces, mut internal_walls) = internal.finish();
    if !partitions.is_empty() {
        for i in duplicate_faces.iter_mut().chain(&mut internal_walls) {
            *i = source[*i];
        }
    }
    let mut out = SkinDiagnosis {
        faces,
        edges: mesh.edges.len(),
        duplicate_faces,
        internal_walls,
        partitions,
        xy_cycles: faces == 0
            && !mesh.edges.is_empty()
            && mesh.points.len() <= 512
            && degree.iter().all(|&n| n == 2)
            && mesh.points.iter().all(|p| p[2] == 0.)
            && mesh.soft.is_empty()
            && mesh.hidden.is_empty()
            && mesh.curved.is_empty(),
        ..Default::default()
    };
    let mut issues = EdgeIssues::default();
    for (i, [a, b]) in uses.into_iter().enumerate() {
        issues.record(i, (a + b) as usize);
        if a + b == 2 && a != b {
            out.same_direction.push(i);
        }
    }
    out.loose = issues.loose;
    out.boundary = issues.boundary;
    out.non_manifold = issues.non_manifold;
    Ok(out)
}
