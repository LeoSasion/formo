// SPDX-License-Identifier: GPL-3.0-or-later
//! Pairwise intersections on the original graph, without tessellation.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Indices address the returned occurrence table and that occurrence's
/// ordered graph. Guide endpoints are world positions in request units.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum IntersectionOperand {
    Edge {
        target: usize,
        index: usize,
    },
    Face {
        target: usize,
        index: usize,
    },
    Segment {
        points: [[f64; 3]; 2],
    },
    /// Unbounded in both directions.
    Line {
        points: [[f64; 3]; 2],
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum IntersectionIssue {
    NonPlanar,
    Precision,
}

/// One result per pair. Coordinates are world metres. Linear components
/// include the original polygon boundary and exclude the interior of holes.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PairIntersection {
    Disjoint,
    CoincidentLines,
    Linear {
        /// Isolated contacts, excluding endpoints of returned segments.
        points: Vec<[f64; 3]>,
        /// Closed intervals.
        segments: Vec<[[f64; 3]; 2]>,
    },
    /// Positive-area regions only. Each region has one outer ring followed
    /// by its holes. The plane projection uses a local integer grid.
    PlanarOverlap {
        regions: Vec<Vec<Vec<[f64; 3]>>>,
        area_m2: f64,
        grid_m: f64,
        /// Dropped world coordinate (0, 1 or 2).
        projection_axis: usize,
    },
    Indeterminate {
        reason: IntersectionIssue,
    },
}
