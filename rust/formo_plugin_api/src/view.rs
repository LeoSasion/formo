// SPDX-License-Identifier: GPL-3.0-or-later
//! Scoped, transient workbench information. A notification carries the
//! current subscribed fields, never a model edit or a replay cursor.
use super::{
    viewport::{CameraFrame, ViewKey},
    *,
};

pub const VERSION: u32 = 1;
pub const MAX_SELECTION: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    Selection,
    Tool,
    Camera,
    Pointer,
    Scene,
    Environment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewFilter {
    #[schemars(range(min = 1, max = 1))]
    pub version: u32,
    #[schemars(length(min = 1, max = 6))]
    pub topics: Vec<Topic>,
}
impl ViewFilter {
    pub fn schema() -> Value {
        schemars::schema_for!(Self).to_value()
    }
    pub fn valid(&self) -> bool {
        self.version == VERSION
            && (1..=6).contains(&self.topics.len())
            && self
                .topics
                .iter()
                .enumerate()
                .all(|(i, t)| !self.topics[..i].contains(t))
    }
}

/// Display keys are opaque and valid for this view. They are not editable
/// topology handles. If ids.len() < count, only a prefix was delivered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub count: usize,
    pub ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActiveTool {
    pub label: String,
    pub plugin: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    /// Physical window pixels. None outside the focused pane.
    pub point: Option<[f64; 2]>,
    pub primary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub active: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Environment {
    pub edges: bool,
    pub grid: bool,
    pub axes: bool,
    pub monochrome: bool,
    pub sky: Option<bool>,
    pub ground: Option<bool>,
    pub fog: Option<bool>,
    pub shadow_vector: Option<[f32; 3]>,
    pub shadow_darkness: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Fields {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection: Option<Selection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<ActiveTool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<CameraFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pointer: Option<Cursor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene: Option<Scene>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<Environment>,
}

impl Fields {
    pub fn valid_for(&self, filter: &ViewFilter) -> bool {
        let wants = |t| filter.topics.contains(&t);
        let short =
            |s: &String| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control);
        self.selection.is_some() == wants(Topic::Selection)
            && self.tool.is_some() == wants(Topic::Tool)
            && self.camera.is_some() == wants(Topic::Camera)
            && self.pointer.is_some() == wants(Topic::Pointer)
            && self.scene.is_some() == wants(Topic::Scene)
            && self.environment.is_some() == wants(Topic::Environment)
            && self.camera.as_ref().is_none_or(CameraFrame::valid)
            && self.selection.as_ref().is_none_or(|s| {
                s.ids.len() <= s.count.min(MAX_SELECTION) && s.ids.iter().all(short)
            })
            && self
                .tool
                .as_ref()
                .is_none_or(|t| short(&t.label) && t.plugin.as_ref().is_none_or(short))
            && self
                .scene
                .as_ref()
                .is_none_or(|s| s.active.as_ref().is_none_or(short))
            && self.pointer.is_none_or(|p| {
                p.point
                    .map_or(!p.primary, |xy| xy.into_iter().all(f64::is_finite))
            })
            && self.environment.is_none_or(|a| {
                a.shadow_vector
                    .is_none_or(|d| d.into_iter().all(f32::is_finite))
                    && a.shadow_darkness.is_none_or(f32::is_finite)
            })
    }

    pub fn differs(&self, prior: &Self, topic: Topic) -> bool {
        match topic {
            Topic::Selection => self.selection != prior.selection,
            Topic::Tool => self.tool != prior.tool,
            Topic::Camera => self.camera != prior.camera,
            Topic::Pointer => self.pointer != prior.pointer,
            Topic::Scene => self.scene != prior.scene,
            Topic::Environment => self.environment != prior.environment,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewEvent {
    pub version: u32,
    pub key: ViewKey,
    /// Monotone within a subscription, including across pane changes.
    pub sequence: u64,
    /// True for the initial sample and on active-pane replacement.
    pub snapshot: bool,
    pub changed: Vec<Topic>,
    pub current: Fields,
}

pub trait ViewObserver {
    type Output: Serialize + JsonSchema;
    const NAME: &'static str;
    const DESCRIPTION: &'static str;

    fn observe(event: ViewEvent) -> Result<Self::Output, Failure>;

    #[doc(hidden)]
    fn spec() -> CommandSpec {
        CommandSpec {
            name: Self::NAME.into(),
            description: Self::DESCRIPTION.into(),
            execution: ExecutionKind::ViewObserver,
            entries: vec![Entry::Workbench],
            permissions: vec![Capability::ViewRead],
            input_schema: ViewFilter::schema(),
            output_schema: Some(schemars::schema_for!(Self::Output).to_value()),
            tool: None,
        }
    }

    #[doc(hidden)]
    fn handle(event: ViewEvent) -> Response {
        super::observer::notification(Self::observe(event))
    }
}
