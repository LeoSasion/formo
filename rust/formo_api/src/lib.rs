// SPDX-License-Identifier: GPL-3.0-or-later
//! Versioned data contract. Keep host permissions, Qt/Python and engine internals
//! out of this crate. All lengths in replies are in metres.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 1;
pub const MAX_STEPS: usize = 256;
pub const MAX_REQUEST_BYTES: usize = 1_048_576;
pub const MAX_PAGE: usize = 100;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Query,
    Validate,
    Preview,
    Apply,
    Undo,
    Redo,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    #[default]
    M,
    Mm,
    Cm,
    In,
    Ft,
}

impl Unit {
    pub fn metres(self) -> f64 {
        match self {
            Self::M => 1.,
            Self::Mm => 0.001,
            Self::Cm => 0.01,
            Self::In => 0.0254,
            Self::Ft => 0.3048,
        }
    }
}

/// Query with empty steps to obtain the current revision. For every write,
/// copy that revision into base. A recipe can never grant itself access.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Request {
    #[schemars(range(min = 1, max = 1))]
    pub version: u32,
    pub action: Action,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default)]
    pub unit: Unit,
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub steps: Vec<Step>,
}

impl Request {
    pub fn new(action: Action) -> Self {
        Self {
            version: VERSION,
            action,
            base: None,
            unit: Unit::M,
            steps: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum Target {
    /// Stable, document-local group identifier.
    Id { id: String },
    /// An earlier creation in this recipe, named with "as".
    Ref {
        #[serde(rename = "ref")]
        alias: String,
    },
}

fn page_size() -> usize {
    50
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    /// An isolated XY face. Origin is the lower left corner.
    Rectangle {
        #[serde(rename = "as", default)]
        alias: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        origin: [f64; 3],
        size: [f64; 2],
    },
    /// An isolated, outward-facing solid. Origin is the minimum XYZ corner.
    Box {
        #[serde(rename = "as", default)]
        alias: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        origin: [f64; 3],
        size: [f64; 3],
    },
    /// Extrude an earlier rectangle in this batch along +Z without changing its ID.
    Extrude {
        target: Target,
        height: f64,
    },
    /// Update a translation-only placement. Never edit a shared prototype.
    Translate {
        target: Target,
        delta: [f64; 3],
    },
    Rename {
        target: Target,
        name: String,
    },
    /// Create a new named RGB paint. Existing resources are never overwritten.
    DefineMaterial {
        name: String,
        rgb: [u8; 3],
    },
    /// Apply an existing document material to the group, preserving face paint.
    Paint {
        target: Target,
        material: String,
    },
    Get {
        target: Target,
    },
    Measure {
        target: Target,
    },
    List {
        #[serde(default)]
        offset: usize,
        #[serde(default = "page_size")]
        #[schemars(range(min = 1, max = 100))]
        limit: usize,
    },
    Materials {
        #[serde(default)]
        offset: usize,
        #[serde(default = "page_size")]
        #[schemars(range(min = 1, max = 100))]
        limit: usize,
    },
}

impl Step {
    pub fn writes(&self) -> bool {
        !matches!(
            self,
            Self::Get { .. } | Self::List { .. } | Self::Measure { .. } | Self::Materials { .. }
        )
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Object {
    pub id: String,
    pub name: String,
    pub layer: Option<String>,
    pub material: Option<String>,
    /// Metres, only present for supported translation-only placements.
    pub translation: Option<[f64; 3]>,
    pub editable: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Material {
    pub name: String,
    pub rgb: Option<[u8; 3]>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Measurement {
    pub vertices: usize,
    pub edges: usize,
    pub faces: usize,
    /// Axis-aligned world-space minimum and maximum in metres.
    pub bounds: [[f64; 3]; 2],
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    Object { object: Object },
    Objects { total: usize, items: Vec<Object> },
    Measurement { id: String, geometry: Measurement },
    Material { material: Material },
    Materials { total: usize, items: Vec<Material> },
}

/// One event per accepted transaction, never emitted for a dry run.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Changes {
    pub created: Vec<String>,
    pub updated: Vec<String>,
    pub removed: Vec<String>,
    pub materials_added: Vec<String>,
    pub materials_removed: Vec<String>,
}

impl Changes {
    pub fn inverse(&self) -> Self {
        Self {
            created: self.removed.clone(),
            updated: self.updated.clone(),
            removed: self.created.clone(),
            materials_added: self.materials_removed.clone(),
            materials_removed: self.materials_added.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Event {
    pub action: Action,
    pub revision: String,
    pub changes: Changes,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Failure {
    pub code: String,
    pub message: String,
    /// Zero-based, when the error belongs to a specific step.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<usize>,
}

impl Failure {
    pub fn new(code: &str, message: &str) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            step: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Reply {
    pub version: u32,
    pub ok: bool,
    pub document_id: String,
    pub revision: String,
    pub unit: Unit,
    pub results: Vec<Outcome>,
    pub events: Vec<Event>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Failure>,
}

impl Reply {
    pub fn empty(document_id: &str, revision: &str) -> Self {
        Self {
            version: VERSION,
            ok: true,
            document_id: document_id.into(),
            revision: revision.into(),
            unit: Unit::M,
            results: vec![],
            events: vec![],
            error: None,
        }
    }

    pub fn failed(mut self, error: Failure) -> Self {
        self.ok = false;
        self.error = Some(error);
        self.events.clear();
        self.results.clear();
        self
    }
}

pub fn request_schema() -> serde_json::Value {
    serde_json::to_value(schemars::schema_for!(Request)).expect("static request schema")
}

pub fn reply_schema() -> serde_json::Value {
    serde_json::to_value(schemars::schema_for!(Reply)).expect("static reply schema")
}
