// SPDX-License-Identifier: GPL-3.0-or-later
//! Topology references are scoped to one occurrence, its definition and an
//! observed version of that graph. A write also requires the document base.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MeshHandle {
    /// Root first, then all child UIDs. Never a renderer index.
    pub path: Vec<String>,
    /// Opaque identity of the observed definition, including shared state.
    pub owner: String,
    /// Fingerprint of the ordered graph and its most recent edit.
    pub stamp: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ElementKind {
    Vertex,
    Edge,
    Face,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Element {
    pub kind: ElementKind,
    pub index: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Relation {
    pub source: Element,
    /// Empty for removal. More than one candidate requires a choice.
    pub targets: Vec<usize>,
}

/// Editing a component requires an explicit choice. A nested occurrence
/// cannot grant permission to edit its definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ComponentScope {
    /// Detach this top-level occurrence and edit only its private copy.
    Instance,
    /// Edit exactly this many writable top-level uses of one definition.
    Definition {
        #[schemars(range(min = 1, max = 8192))]
        expected: usize,
    },
}

/// Sparse correspondence between two versions of the same definition.
/// Entries absent from relations retain their ordinal. Counts are V, E, F.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TopologyChange {
    pub before: String,
    pub after: String,
    /// Digest of the destination graph, including ordered loops and edge flags.
    pub graph: String,
    pub input: [usize; 3],
    pub output: [usize; 3],
    pub relations: Vec<Relation>,
    /// Binding between the two observed owner IDs and the occurrence
    /// detached in this edit. Absent when the owner ID did not change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    Unique,
    Ambiguous,
    Removed,
    Stale,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct ElementMatch {
    pub source: Element,
    pub state: Resolution,
    pub targets: Vec<usize>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VertexPosition {
    pub vertex: usize,
    /// Absolute local position in request units.
    pub point: [f64; 3],
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TopologyEdit {
    /// Strictly between 0 and 1, measured along the ordered edge.
    SplitEdge { edge: usize, parameter: f64 },
    /// Insert an interior diagonal between two existing outer-loop vertices.
    SplitFace { face: usize, vertices: [usize; 2] },
    /// Remove a shared seam between two coplanar, consistently wound faces.
    MergeFaces { edge: usize },
    /// Reverse complete faces, including hole loops. Keep the first corner of each loop.
    ReverseFaces {
        #[schemars(length(min = 1, max = 8192))]
        faces: Vec<usize>,
    },
    /// Move a set of points together, then check every affected ring.
    MoveVertices {
        #[schemars(length(min = 1, max = 8192))]
        positions: Vec<VertexPosition>,
    },
}
