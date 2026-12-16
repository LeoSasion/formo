// SPDX-License-Identifier: GPL-3.0-or-later
//! Filters select complete transactions. A cursor always advances across
//! the inspected window, including transactions excluded by the filter.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The trusted dispatch route. No client, credential or plugin-supplied ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EventOrigin {
    Model,
    Menu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EventAction {
    Apply,
    Undo,
    Redo,
}

/// Transaction-level invalidation hints, independent of the direction
/// in which an undoable change is replayed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EventTopic {
    Objects,
    Geometry,
    Topology,
    Definitions,
    Placements,
    Materials,
    Layers,
    DocumentData,
    Resources,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct EventFilter {
    /// Match any topic. Omit a dimension to leave it unrestricted.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = 9))]
    pub topics: Vec<EventTopic>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = 3))]
    pub actions: Vec<EventAction>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = 2))]
    pub origins: Vec<EventOrigin>,
    /// Directly created, updated or removed top-level object IDs. No scan
    /// of indirect material users, layer members or embedded instances.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = 256))]
    pub ids: Vec<String>,
}
