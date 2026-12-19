// SPDX-License-Identifier: GPL-3.0-or-later
//! Scoped geometry results. Positions and distances use world metres.
//! References bind to the document, revision and the exact step's geometry.
use super::MeshHandle;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_SURFACE_HITS: usize = 1024;

pub const fn hits_per_ray() -> usize {
    4
}

/// Shared by all probes in one step. The path includes the root.
/// Request a stamp for subsequent resolution against an edited graph.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct SurfaceTarget {
    pub path: Vec<String>,
    pub owner: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp: Option<String>,
}

impl SurfaceTarget {
    pub fn mesh_handle(&self) -> Option<MeshHandle> {
        Some(MeshHandle {
            stamp: self.stamp.clone()?,
            path: self.path.clone(),
            owner: self.owner.clone(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct SurfaceHit {
    /// Index in this step's target table, never a durable ID.
    pub target: usize,
    /// Original face, not the triangulated piece used for intersection.
    pub face: usize,
    pub point: [f64; 3],
    pub normal: [f64; 3],
    pub distance_m: f64,
    /// Side of incidence. Absent on nearest-point queries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub front: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct RayStack {
    /// Number of distinct (occurrence, face) pairs before truncation.
    pub total: usize,
    pub hits: Vec<SurfaceHit>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct NearestSurface {
    /// Number of equally near distinct faces, including the chosen hit.
    pub ties: usize,
    pub hit: SurfaceHit,
}

/// Why an attempted solid relation could not be established.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SolidIssue {
    LooseEdges,
    NonManifold,
    OpenShell,
    MultipleShells,
    Degenerate,
    Winding,
    NoUsableVolume,
    Uncertain,
}

/// Boundary carries an original surface reference within the selected band.
/// No inside/outside result is inferred for a non-solid target.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PointRelation {
    Inside,
    Outside,
    Boundary { nearest: NearestSurface },
    Indeterminate { reason: SolidIssue },
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct PointLocations {
    /// One entry per placement in the step's target order.
    pub relations: Vec<PointRelation>,
}
