// SPDX-License-Identifier: GPL-3.0-or-later
//! World-plane intersections on the original graph. Every source index is
//! scoped to the handle at the same target position in the step result.
use super::Element;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CutPlane {
    /// A world point in request units. Returned in metres.
    pub origin: [f64; 3],
    /// Nonzero world direction. Returned as a unit vector.
    pub normal: [f64; 3],
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct CutPoint {
    /// Original vertex in the tolerance band or a strict edge crossing.
    pub source: Element,
    pub point: [f64; 3],
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct CutSegment {
    /// An original in-plane edge or an interior chord of one face.
    pub source: Element,
    /// Directed indices in this cut's point table.
    pub endpoints: [usize; 2],
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct CutContour {
    /// Segment indices in travel order. Follow the stored directions.
    pub segments: Vec<usize>,
    pub length_m: f64,
    /// Oriented algebraic area projected onto the given plane.
    pub signed_area_m2: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct PlaneCut {
    pub points: Vec<CutPoint>,
    pub segments: Vec<CutSegment>,
    pub coplanar_faces: Vec<usize>,
    /// No interior chords inferred for these faces.
    pub ambiguous_faces: Vec<usize>,
    /// Only when every point belongs to one directed, closed chord loop.
    /// This is a graph test. It does not assert solidity or simplicity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contours: Option<Vec<CutContour>>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct PlaneSection {
    pub plane: CutPlane,
    /// One row per occurrence, including empty intersections.
    pub cuts: Vec<PlaneCut>,
}
