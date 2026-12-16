// SPDX-License-Identifier: GPL-3.0-or-later
//! Public, typed references for document libraries and portable .iglib files.
//! The payload remains opaque to the host.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_BUNDLE_BYTES: usize = 131_072;
pub const MAX_RESOURCES: usize = 128;

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ResourceConflict {
    #[default]
    Error,
    Skip,
    Replace,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ResourceRef {
    /// Owner and local type, separated by a colon.
    pub type_key: String,
    pub resource_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// Keep this flat on the wire to match the portable version 1 manifest.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ResourceDependency {
    pub type_key: String,
    pub resource_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Resource {
    #[serde(rename = "ref")]
    pub reference: ResourceRef,
    #[serde(default)]
    pub dependencies: Vec<ResourceDependency>,
    pub data_base64: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
pub struct ResourceInfo {
    #[serde(rename = "ref")]
    pub reference: ResourceRef,
    pub dependencies: Vec<ResourceDependency>,
    /// Original payload size in bytes.
    pub bytes: usize,
}
