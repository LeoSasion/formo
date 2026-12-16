// SPDX-License-Identifier: GPL-3.0-or-later
//! A tool collects the arguments of a public command. The host owns its
//! lifetime, the input stream, the document revision and the only write.
use super::*;
use serde::de::DeserializeOwned;

pub type Point = [f64; 3];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolContext {
    pub document_id: String,
    pub revision: String,
    /// Stable group IDs from the root to the active editing context.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub command: bool,
}

impl Modifiers {
    fn empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerPhase {
    Move,
    Press,
    Release,
    Click,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PickKind {
    Group,
    Face,
    Edge,
    Other,
}

/// The actual object under the pointer, independent of the inference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pick {
    /// A host selection key. A face or edge key is not a placement ID.
    pub key: String,
    pub kind: PickKind,
    /// Present when the host can resolve a complete placement path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InferenceKind {
    Plane,
    Close,
    Endpoint,
    Midpoint,
    Edge,
    Face,
    FaceCenter,
    CircleCenter,
    Quadrant,
    Tangent,
    Origin,
    GuidePoint,
    GuideLine,
    FromPoint,
    Intersection,
    Axis,
    Custom,
}

/// Model coordinates and lengths always use metres here, regardless of display units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputPoint {
    pub world: Point,
    pub normal: Point,
    pub kind: InferenceKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Pick>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge: Option<[Point; 2]>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Pointer {
    /// Logical pixels in the viewport.
    pub screen: [f64; 2],
    #[serde(skip_serializing_if = "Modifiers::empty")]
    pub modifiers: Modifiers,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ray: Option<ModelRay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hit: Option<Pick>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point: Option<InputPoint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ToolEvent {
    Pointer {
        phase: PointerPhase,
        sample: Box<Pointer>,
    },
    Key {
        key: String,
        pressed: bool,
        modifiers: Modifiers,
    },
    Text {
        text: String,
    },
    /// A host-parsed, precise length. Use Text for free-form input.
    Length {
        metres: f64,
    },
    Confirm,
    Cancel,
    Deactivate,
}

impl ToolEvent {
    pub fn pointer(phase: PointerPhase, sample: Pointer) -> Self {
        Self::Pointer {
            phase,
            sample: Box::new(sample),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Handle {
    pub id: String,
    pub world: Point,
}

/// Temporary geometry. Neither the overlay nor handles enter model history.
/// Handles are hit targets, snaps are point inference candidates only.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Feedback {
    pub prompt: String,
    pub segments: Vec<[Point; 2]>,
    pub handles: Vec<Handle>,
    pub snaps: Vec<Handle>,
}

pub enum Update<S, A> {
    Continue(S, Feedback),
    /// Arguments for this tool's own Command, never raw edits.
    Commit(A),
    Cancel,
}

pub type ToolResult<T> = Result<Update<<T as Tool>::State, <T as Command>::Arguments>, Failure>;

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ToolInput {
    Activate { options: Value },
    Event { state: Value, event: ToolEvent },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ToolOutput {
    Continue { state: Value, feedback: Feedback },
    Commit { arguments: Value },
    Cancel,
}

/// The same type implements Command for the workbench, CLI and MCP. Only
/// the workbench drives this optional interactive input layer.
pub trait Tool: Command
where
    Self::Arguments: Serialize,
{
    type Options: DeserializeOwned + JsonSchema;
    type State: Serialize + DeserializeOwned;

    fn activate(context: &ToolContext, options: Self::Options) -> ToolResult<Self>;
    fn event(context: &ToolContext, state: Self::State, event: ToolEvent) -> ToolResult<Self>;

    #[doc(hidden)]
    fn tool_spec() -> CommandSpec {
        let mut spec = Self::spec();
        spec.execution = ExecutionKind::Tool;
        spec.tool_options = Some(schemars::schema_for!(Self::Options).to_value());
        spec
    }

    #[doc(hidden)]
    fn handle_input(context: ToolContext, input: ToolInput) -> Response {
        let next = match input {
            ToolInput::Activate { options } => serde_json::from_value(options)
                .map_err(|_| Failure::new("plugin_arguments", "Check the tool options."))
                .and_then(|opts| Self::activate(&context, opts)),
            ToolInput::Event { state, event } => serde_json::from_value(state)
                .map_err(|_| Failure::new("plugin_state", "Cannot resume this tool."))
                .and_then(|state| Self::event(&context, state, event)),
        };
        let output = match next {
            Ok(Update::Continue(state, feedback)) => {
                serde_json::to_value(state).map(|state| ToolOutput::Continue { state, feedback })
            }
            Ok(Update::Commit(args)) => {
                serde_json::to_value(args).map(|arguments| ToolOutput::Commit { arguments })
            }
            Ok(Update::Cancel) => Ok(ToolOutput::Cancel),
            Err(error) => return Response::Error { error },
        };
        match output {
            Ok(output) => Response::Tool { output },
            Err(_) => Response::Error {
                error: Failure::new("plugin_output", "Cannot encode the tool output."),
            },
        }
    }
}
