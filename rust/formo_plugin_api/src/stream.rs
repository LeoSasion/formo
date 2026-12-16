// SPDX-License-Identifier: GPL-3.0-or-later
//! Continuous viewport protocol. Wire descriptors only: no pixels, GPU
//! objects, renderer, plugin entry point or implicit permission.
use crate::viewport::{ImageResult, PixelFormat, Projection, SceneVersions, ViewSnapshot};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 1;

/// Only a leased handle is exercised by the offline host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Exchange {
    Handle,
    SharedBuffer,
    Chunks,
    Gpu,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Capabilities {
    pub version: u32,
    pub projections: Vec<Projection>,
    pub formats: Vec<PixelFormat>,
    pub exchange: Vec<Exchange>,
    pub max_dimension: u32,
    pub max_bytes: u64,
    pub adaptive: bool,
    pub scene_deltas: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    /// Reduced resolution and sampling may be used while navigating.
    Interactive,
    /// Stable framing permits progressive refinement.
    Progressive,
}

/// Invalidation domains, never new grants. Model changes must include
/// indirect effects, including dependencies shared by many occurrences.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScenePart {
    Definitions,
    Placements,
    Materials,
    Textures,
    Lights,
    Visibility,
    Section,
    Environment,
    Sunlight,
    Appearance,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SceneSync {
    /// Read the current authorized subset. Also used on gaps or cache loss.
    Snapshot,
    /// No scene read. Only the view and quality changed.
    Reuse,
    /// Read only the affected authorized dependencies from the target
    /// revision. An empty list can advance a verified unaffected revision.
    Delta {
        from_revision: String,
        previous: SceneVersions,
        affected: Vec<ScenePart>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FramePlan {
    pub version: u32,
    pub stream: u64,
    pub snapshot: ViewSnapshot,
    /// Lower bound for this request. Sequence remains increasing across
    /// quality changes and retries of the same viewport version.
    pub first_sequence: u64,
    pub quality: Quality,
    pub scene: SceneSync,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StreamFrame {
    pub version: u32,
    pub stream: u64,
    pub image: ImageResult,
}
