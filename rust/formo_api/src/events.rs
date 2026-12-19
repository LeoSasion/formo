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

/// One conservative invalidation per affected top-level component key.
/// A split can affect both the previous key and the new key. Flags apply
/// in both history directions. No nested identities or mesh data are sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DefinitionChange {
    pub prototype_id: String,
    /// The local shape was created or replaced.
    pub geometry: bool,
    /// Recheck the family, including newly attached assemblies and forks.
    pub membership: bool,
    /// Existing placement state changed without changing its family.
    pub placement: bool,
}

/// Snapshot of an occurrence selection. Any matching key invalidates the
/// selection. Refresh the keys when membership or assignments change.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct EventDependencies {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = 256))]
    pub roots: Vec<String>,
    /// Shared geometry and membership only. Peer placement edits are local.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = 256))]
    pub definitions: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = 256))]
    pub materials: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = 256))]
    pub layers: Vec<String>,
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
    /// Match any affected component prototype_id, including a prior owner.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = 256))]
    pub definitions: Vec<String>,
    /// Union of direct and indirect dependencies from read_dependencies.
    /// Like other fields this condition intersects the rest of the filter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub affected: Option<EventDependencies>,
}
