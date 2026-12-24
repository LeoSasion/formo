// SPDX-License-Identifier: GPL-3.0-or-later
//! Rust plugin SDK for recipes and query-driven extensions.
//! A plugin cannot choose the action, revision, document, file or host grant.
mod extension;
pub mod lifecycle;
mod mesh_packet;
pub mod observer;
pub mod stream;
pub mod view;
#[doc(hidden)]
pub use observer::dispatch_observer;
pub mod provider;
pub mod tool;
pub use extension::{Context, Extension, ExtensionResult, Next, Snapshot};
pub use formo_api::viewport;
pub use formo_api::{
    event_page_size, hits_per_ray, page_size, render_size, Action, AssemblyPart, Axis,
    BoundaryPair, BoundaryPoint, BoundsFilter, BoundsRelation, Changes, ClearanceTargets,
    ComponentScope, ContourMeasure, CutContour, CutMeasures, CutPlane, CutPoint, CutSegment,
    CylinderEstimate, DefinitionChange, EdgeUse, EditTargets, Element, ElementKind, ElementMatch,
    Event, EventAction, EventDependencies, EventEntry, EventFilter, EventOrigin, EventSource,
    EventTopic, FaceFilter, Failure, FeatureReport, Frame, IntersectionIssue, IntersectionOperand,
    MeshHandle, MeshInstance, MeshTopology, MirrorAxis, ModelRay, NearestSurface, Neighborhood,
    Object, ObjectEdit, ObjectFilter, OriginFilter, Outcome, PairIntersection, ParentChange,
    Placement, PlacementGrid, PlaneCut, PlaneEstimate, PlaneMeasures, PlaneOutput, PlaneSection,
    PointLocations, PointRelation, PreviewTargets, PreviewView, PullLevel, PullStop, RayHit, RayStack,
    RecordSchema, RecordUpdate, Relation, Resolution, Resource, ResourceConflict,
    ResourceDependency, ResourceInfo, ResourceRef, RotationAxis, SnapFeature, SnapHit, SolidIssue,
    Step, StepRepresentation, SurfaceHit, SurfaceTarget, Target, ThicknessEstimate, TopologyChange,
    TopologyEdit, Unit, VertexPosition, WorkPlane, MAX_BUNDLE_BYTES, MAX_CREATED,
    MAX_GROUP_MEMBERS, MAX_OBJECT_EDITS, MAX_RAYS, MAX_RESOURCES, MAX_SNAP_EDGES, MAX_SNAP_POINTS,
    MAX_STEPS, MAX_SURFACE_HITS,
};
pub use formo_api::{
    EdgeAttributes, FaceAttributes, MeshAttributes, MeshProperties, SkinDiagnosis, TextureMap,
};
#[doc(hidden)]
pub use mesh_packet::write_call;
use schemars::JsonSchema;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;

/// The host and the guest must agree on both independent versions.
/// v3 requires scale-aware placement inverses and explicit reparented members.
pub const ABI_VERSION: u32 = 3;
pub const MODEL_VERSION: u32 = formo_api::VERSION;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionKind {
    /// Plan produces a model recipe.
    Recipe,
    /// Start and Resume read snapshots and produce a typed result.
    Extension,
    /// Observe consumes only committed events and cannot issue model steps.
    Observer,
    /// Only the workbench may supply authorized transient fields.
    ViewObserver,
    /// Workbench document attachment and terminal notifications only.
    DocumentObserver,
    /// Tool events collect the arguments of the same headless Plan.
    Tool,
}

impl ExecutionKind {
    pub fn is_desktop_observer(self) -> bool {
        matches!(self, Self::ViewObserver | Self::DocumentObserver)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Entry {
    Workbench,
    Cli,
    Mcp,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    ModelRead,
    /// View observers require separate explicit authorization per topic.
    ViewRead,
    /// Independent of document data, geometry queries and live view fields.
    DocumentLifecycle,
    ModelWrite,
    ResourceWrite,
    /// Read or write the declaring module's public document record only.
    DocumentData,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct CommandSpec {
    pub name: String,
    pub execution: ExecutionKind,
    pub description: String,
    pub entries: Vec<Entry>,
    pub permissions: Vec<Capability>,
    pub input_schema: Value,
    /// Additional plugin data inside the shared model reply. Required only
    /// for Extension and observers. Recipe and Tool return the standard model reply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
    /// Interactive protocol and activation settings, required only for Tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<tool::ToolContract>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub abi_version: u32,
    pub model_version: u32,
    pub id: String,
    pub commands: Vec<CommandSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<provider::ProviderSpec>,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub unit: Unit,
    pub steps: Vec<Step>,
}

impl CommandSpec {
    /// Enforce the declared upper bound on every returned step. The host
    /// checks its own independent grant when it executes the recipe.
    pub fn permits(&self, entry: Entry, recipe: &Recipe) -> bool {
        self.permits_for("", entry, recipe)
    }

    /// The host supplies the ID from the loaded manifest, never the input.
    /// Without a manifest no document-data step is allowed.
    pub fn permits_for(&self, owner: &str, entry: Entry, recipe: &Recipe) -> bool {
        !matches!(
            self.execution,
            ExecutionKind::Observer | ExecutionKind::ViewObserver | ExecutionKind::DocumentObserver
        ) && self.entries.contains(&entry)
            && self.permissions.contains(&Capability::ModelRead)
            && recipe.steps.iter().all(|s| {
                (!s.writes() || self.permissions.contains(&Capability::ModelWrite))
                    && (!s.writes_resources()
                        || self.permissions.contains(&Capability::ResourceWrite))
                    && s.data_owner().is_none_or(|plugin| {
                        plugin == owner
                            && formo_api::valid_plugin_name(owner)
                            && self.permissions.contains(&Capability::DocumentData)
                    })
            })
    }
}

/// Serialized guest boundary. No private Rust layout, document pointers or native ABI.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Call {
    Describe,
    Plan {
        command: String,
        arguments: Value,
    },
    Start {
        command: String,
        context: Context,
        arguments: Value,
    },
    Tool {
        command: String,
        context: tool::ToolContext,
        input: tool::ToolInput,
    },
    Provider {
        name: String,
        context: tool::ToolContext,
        input: provider::ProviderInput,
    },
    Observe {
        command: String,
        entry: Entry,
        page: observer::EventPage,
    },
    Document {
        command: String,
        event: lifecycle::DocumentEvent,
    },
    View {
        command: String,
        event: Box<view::ViewEvent>,
    },
    Resume {
        command: String,
        context: Context,
        state: Value,
        snapshot: Snapshot,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Response {
    Manifest { manifest: Manifest },
    Recipe { recipe: Recipe },
    Tool { output: tool::ToolOutput },
    Provider { output: provider::ProviderOutput },
    Notification { output: Value },
    Read { recipe: Recipe, state: Value },
    Finish { recipe: Recipe, output: Value },
    Error { error: Failure },
}

/// A typed command. One guest may expose multiple named commands using
/// `export_plugin!(id, CommandA, CommandB)`.
pub trait Command {
    type Arguments: DeserializeOwned + JsonSchema;
    const NAME: &'static str;
    const DESCRIPTION: &'static str;
    const ENTRIES: &'static [Entry];
    const PERMISSIONS: &'static [Capability];

    fn plan(args: Self::Arguments) -> Result<Recipe, Failure>;

    fn spec() -> CommandSpec {
        CommandSpec {
            name: Self::NAME.to_owned(),
            execution: ExecutionKind::Recipe,
            description: Self::DESCRIPTION.to_owned(),
            entries: Self::ENTRIES.to_vec(),
            permissions: Self::PERMISSIONS.to_vec(),
            // The schema already owns its JSON value. Serializing it again
            // spent guest fuel rebuilding the same maps and strings.
            input_schema: schemars::schema_for!(Self::Arguments).to_value(),
            output_schema: None,
            tool: None,
        }
    }

    fn handle(arguments: Value) -> Response {
        planned::<Self>(serde_json::from_value(arguments))
    }
}

fn planned<C: Command + ?Sized>(args: serde_json::Result<C::Arguments>) -> Response {
    let args =
        args.map_err(|_| Failure::new("plugin_arguments", "Check the command input schema."));
    match args.and_then(C::plan) {
        Ok(recipe) => Response::Recipe { recipe },
        Err(error) => Response::Error { error },
    }
}

#[cfg(any(target_arch = "wasm32", test))]
#[doc(hidden)]
pub fn plan_json<C: Command>(arguments: &str) -> Response {
    planned::<C>(serde_json::from_str(arguments))
}

#[doc(hidden)]
pub fn dispatch(bytes: &[u8], handler: impl FnOnce(Call) -> Response) -> Vec<u8> {
    encode_response(mesh_packet::read_call(bytes), handler)
}

#[doc(hidden)]
pub fn dispatch_recipe(bytes: &[u8], handler: impl FnOnce(Call) -> Response) -> Vec<u8> {
    encode_response(recipe_call(bytes), handler)
}

/// In a recipe plugin's build.rs, generate the exact response from the same
/// command definitions. Only use for target-independent declarations.
#[cfg(not(target_arch = "wasm32"))]
pub fn build_recipe_manifest(handler: fn(Call) -> Response) -> std::io::Result<()> {
    let response = handler(Call::Describe);
    let Response::Manifest { manifest } = &response else {
        return Err(std::io::Error::other("Expected a recipe plugin manifest."));
    };
    if !manifest.providers.is_empty()
        || manifest.commands.is_empty()
        || manifest
            .commands
            .iter()
            .any(|s| s.execution != ExecutionKind::Recipe)
    {
        return Err(std::io::Error::other(
            "Only recipe commands can use prebuilt_recipes.",
        ));
    }
    let output = std::env::var_os("OUT_DIR")
        .ok_or_else(|| std::io::Error::other("Use this helper from a Cargo build script."))?;
    let data = serde_json::to_vec(&response)?;
    if data.len() > formo_api::MAX_REQUEST_BYTES {
        return Err(std::io::Error::other("Manifest response exceeds one MiB."));
    }
    std::fs::write(
        std::path::PathBuf::from(output).join("formo-manifest-v3.json"),
        data,
    )
}

/// A recipe-only WASM can decode arguments directly into the command's
/// type. Avoid buffering a tagged enum, building a Value tree, and then
/// walking that tree a second time for the same arguments.
#[cfg(any(target_arch = "wasm32", test))]
#[doc(hidden)]
pub fn dispatch_prebuilt_recipe(
    bytes: &[u8],
    handler: impl FnOnce(&str, &str) -> Response,
    manifest: &[u8],
) -> Vec<u8> {
    use serde_json::value::RawValue;
    // Distinguish a missing member from explicit null, including on Describe.
    fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
        d: D,
    ) -> Result<Option<T>, D::Error> {
        T::deserialize(d).map(Some)
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Kind {
        Describe,
        Plan,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Envelope<'a> {
        kind: Kind,
        #[serde(default, deserialize_with = "present")]
        command: Option<String>,
        #[serde(default, borrow, deserialize_with = "present")]
        arguments: Option<&'a RawValue>,
    }
    let decoded = bytes
        .iter()
        .find(|b| !b.is_ascii_whitespace())
        .filter(|&&b| b == b'{')
        .and_then(|_| serde_json::from_slice::<Envelope<'_>>(bytes).ok());
    match decoded {
        Some(Envelope {
            kind: Kind::Describe,
            command: None,
            arguments: None,
        }) => manifest.to_vec(),
        Some(Envelope {
            kind: Kind::Plan,
            command: Some(name),
            arguments: Some(raw),
        }) => serde_json::to_vec(&handler(&name, raw.get())).expect("plugin response"),
        _ => encode_response(None, |_| unreachable!()),
    }
}

fn recipe_call(bytes: &[u8]) -> Option<Call> {
    // A recipe-only guest has no reason to decode arbitrary query results.
    #[derive(Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
    enum RecipeCall {
        Describe,
        Plan { command: String, arguments: Value },
    }
    match serde_json::from_slice::<RecipeCall>(bytes) {
        Ok(RecipeCall::Describe) => Some(Call::Describe),
        Ok(RecipeCall::Plan { command, arguments }) => Some(Call::Plan { command, arguments }),
        _ => None,
    }
}

#[doc(hidden)]
pub fn dispatch_tool(bytes: &[u8], handler: impl FnOnce(Call) -> Response) -> Vec<u8> {
    // Tools that have no query extensions receive small input events, never
    // snapshots. Avoid linking all model outcome decoders into those guests.
    #[derive(Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
    enum Input {
        Describe,
        Plan {
            command: String,
            arguments: Value,
        },
        Tool {
            command: String,
            context: tool::ToolContext,
            input: tool::ToolInput,
        },
        Provider {
            name: String,
            context: tool::ToolContext,
            input: provider::ProviderInput,
        },
    }
    let call = match serde_json::from_slice::<Input>(bytes) {
        Ok(Input::Describe) => Some(Call::Describe),
        Ok(Input::Plan { command, arguments }) => Some(Call::Plan { command, arguments }),
        Ok(Input::Tool {
            command,
            context,
            input,
        }) => Some(Call::Tool {
            command,
            context,
            input,
        }),
        Ok(Input::Provider {
            name,
            context,
            input,
        }) => Some(Call::Provider {
            name,
            context,
            input,
        }),
        Err(_) => None,
    };
    encode_response(call, handler)
}

fn encode_response(call: Option<Call>, handler: impl FnOnce(Call) -> Response) -> Vec<u8> {
    let answer = match call {
        Some(call) => handler(call),
        None => Response::Error {
            error: Failure::new("plugin_call", "Invalid plugin call."),
        },
    };
    serde_json::to_vec(&answer).expect("plugin response")
}

/// The host bounds memory, fuel and packet sizes. Tools, providers and desktop
/// observers reuse an instance within their own lifetime. Plan starts fresh.
/// The returned u64 contains (pointer << 32) | byte_length.
#[macro_export]
macro_rules! export_plugin {
    ($id:literal, prebuilt_recipes = [$($cmd:ty),+ $(,)?] $(,)?) => {
        $crate::export_plugin!(@export dispatch_prebuilt_recipe, $id, [$($cmd),+], [], []);
        #[cfg(target_arch = "wasm32")]
        fn __formo_prebuilt_plan(command: &str, arguments: &str) -> $crate::Response {
            match command {
                $(<$cmd as $crate::Command>::NAME => $crate::plan_json::<$cmd>(arguments),)+
                _ => $crate::Response::Error {
                    error: $crate::Failure::new("plugin_command", "No such command for this protocol.")
                },
            }
        }
    };
    (@dispatch $data:ident, dispatch_prebuilt_recipe) => {
        $crate::dispatch_prebuilt_recipe($data, super::__formo_prebuilt_plan,
            include_bytes!(concat!(env!("OUT_DIR"), "/formo-manifest-v3.json")))
    };
    (@dispatch $data:ident, $dispatch:ident) => {
        $crate::$dispatch($data, super::handle)
    };
    ($id:literal, $($cmd:ty),+ $(,)?) => {
        $crate::export_plugin!(@export dispatch_recipe, $id, [$($cmd),+], [], []);
    };
    ($id:literal, recipes = [$($cmd:ty),* $(,)?], extensions = [$($ext:ty),+ $(,)?] $(,)?) => {
        $crate::export_plugin!(@export dispatch, $id, [$($cmd),*], [$($ext),+], []);
    };
    ($id:literal, recipes = [$($cmd:ty),* $(,)?], extensions = [], tools = [$($tool:ty),+ $(,)?] $(,)?) => {
        $crate::export_plugin!(@export dispatch_tool, $id, [$($cmd),*], [], [$($tool),+]);
    };
    ($id:literal, recipes = [$($cmd:ty),* $(,)?], extensions = [$($ext:ty),* $(,)?], tools = [$($tool:ty),+ $(,)?] $(,)?) => {
        $crate::export_plugin!(@export dispatch, $id, [$($cmd),*], [$($ext),*], [$($tool),+]);
    };
    ($id:literal, providers = [$($provider:ty),+ $(,)?] $(,)?) => {
        $crate::export_plugin!(@export dispatch_tool, $id, [], [], [], [$($provider),+]);
    };
    ($id:literal, recipes = [$($cmd:ty),* $(,)?], extensions = [$($ext:ty),* $(,)?], tools = [$($tool:ty),* $(,)?], providers = [$($provider:ty),+ $(,)?] $(,)?) => {
        $crate::export_plugin!(@export dispatch, $id, [$($cmd),*], [$($ext),*], [$($tool),*], [$($provider),+]);
    };
    (@export $dispatch:ident, $id:literal, [$($cmd:ty),*], [$($ext:ty),*], [$($tool:ty),*]) => {
        $crate::export_plugin!(@export $dispatch, $id, [$($cmd),*], [$($ext),*], [$($tool),*], []);
    };
    ($id:literal, observers = [$($observer:ty),+ $(,)?] $(,)?) => {
        $crate::export_plugin!(@export dispatch_observer, $id, [], [], [], [], [$($observer),+]);
    };
    ($id:literal, recipes = [$($cmd:ty),* $(,)?], extensions = [$($ext:ty),* $(,)?], tools = [$($tool:ty),* $(,)?], providers = [$($provider:ty),* $(,)?], observers = [$($observer:ty),+ $(,)?] $(,)?) => {
        $crate::export_plugin!(@export dispatch, $id, [$($cmd),*], [$($ext),*], [$($tool),*], [$($provider),*], [$($observer),+]);
    };
    (@export $dispatch:ident, $id:literal, [$($cmd:ty),*], [$($ext:ty),*], [$($tool:ty),*], [$($provider:ty),*]) => {
        $crate::export_plugin!(@export $dispatch, $id, [$($cmd),*], [$($ext),*], [$($tool),*], [$($provider),*], []);
    };
    ($id:literal, views = [$($view:ty),+ $(,)?] $(,)?) => {
        $crate::export_plugin!($id, observers = [], views = [$($view),+]);
    };
    ($id:literal, observers = [$($observer:ty),* $(,)?], views = [$($view:ty),+ $(,)?] $(,)?) => {
        $crate::export_plugin!(@export dispatch_observer, $id, [], [], [], [], [$($observer),*], [$($view),+]);
    };
    ($id:literal, recipes = [$($cmd:ty),* $(,)?], extensions = [$($ext:ty),* $(,)?], tools = [$($tool:ty),* $(,)?], providers = [$($provider:ty),* $(,)?], observers = [$($observer:ty),* $(,)?], views = [$($view:ty),+ $(,)?] $(,)?) => {
        $crate::export_plugin!(@export dispatch, $id, [$($cmd),*], [$($ext),*], [$($tool),*], [$($provider),*], [$($observer),*], [$($view),+]);
    };
    (@export $dispatch:ident, $id:literal, [$($cmd:ty),*], [$($ext:ty),*], [$($tool:ty),*], [$($provider:ty),*], [$($observer:ty),*]) => {
        $crate::export_plugin!(@export $dispatch, $id, [$($cmd),*], [$($ext),*], [$($tool),*], [$($provider),*], [$($observer),*], []);
    };
    ($id:literal, documents = [$($doc:ty),+ $(,)?] $(,)?) => {
        $crate::export_plugin!($id, observers = [], views = [], documents = [$($doc),+]);
    };
    ($id:literal, observers = [$($observer:ty),* $(,)?], views = [$($view:ty),* $(,)?], documents = [$($doc:ty),+ $(,)?] $(,)?) => {
        $crate::export_plugin!(@export dispatch_observer, $id, [], [], [], [], [$($observer),*], [$($view),*], [$($doc),+]);
    };
    ($id:literal, recipes = [$($cmd:ty),* $(,)?], extensions = [$($ext:ty),* $(,)?], tools = [$($tool:ty),* $(,)?], providers = [$($provider:ty),* $(,)?], observers = [$($observer:ty),* $(,)?], views = [$($view:ty),* $(,)?], documents = [$($doc:ty),+ $(,)?] $(,)?) => {
        $crate::export_plugin!(@export dispatch, $id, [$($cmd),*], [$($ext),*], [$($tool),*], [$($provider),*], [$($observer),*], [$($view),*], [$($doc),+]);
    };
    (@export $dispatch:ident, $id:literal, [$($cmd:ty),*], [$($ext:ty),*], [$($tool:ty),*], [$($provider:ty),*], [$($observer:ty),*], [$($view:ty),*]) => {
        $crate::export_plugin!(@export $dispatch, $id, [$($cmd),*], [$($ext),*], [$($tool),*], [$($provider),*], [$($observer),*], [$($view),*], []);
    };
    (@export $dispatch:ident, $id:literal, [$($cmd:ty),*], [$($ext:ty),*], [$($tool:ty),*], [$($provider:ty),*], [$($observer:ty),*], [$($view:ty),*], [$($doc:ty),*]) => {
        pub fn handle(call: $crate::Call) -> $crate::Response {
            match call {
                $crate::Call::Describe => $crate::Response::Manifest {
                    manifest: $crate::Manifest {
                        abi_version: $crate::ABI_VERSION,
                        model_version: $crate::MODEL_VERSION,
                        id: $id.into(),
                        providers: vec![$(<$provider as $crate::provider::PointerProvider>::spec(),)*],
                        commands: vec![$(<$cmd as $crate::Command>::spec(),)* $(<$ext as $crate::Extension>::spec(),)* $(<$tool as $crate::tool::Tool>::tool_spec(),)* $(<$observer as $crate::observer::Observer>::spec(),)* $(<$view as $crate::view::ViewObserver>::spec(),)* $(<$doc as $crate::lifecycle::DocumentObserver>::spec(),)*],
                    }
                },
                other => __formo_action(other),
            }
        }

        // A prebuilt WASM module can omit the schema generator entirely.
        #[allow(unused_variables)]
        fn __formo_action(call: $crate::Call) -> $crate::Response {
            let unknown = || $crate::Response::Error {
                error: $crate::Failure::new("plugin_command", "No such command for this protocol.")
            };
            match call {
                $crate::Call::Describe => unknown(),
                $crate::Call::Plan { command, arguments } => match command.as_str() {
                    $(<$cmd as $crate::Command>::NAME => <$cmd as $crate::Command>::handle(arguments),)*
                    $(<$tool as $crate::Command>::NAME => <$tool as $crate::Command>::handle(arguments),)*
                    _ => unknown(),
                },
                $crate::Call::Observe { command, entry, page } => match command.as_str() {
                    $(<$observer as $crate::observer::Observer>::NAME => <$observer as $crate::observer::Observer>::handle(entry,page),)*
                    _ => unknown(),
                },
                $crate::Call::Document { command, event } => match command.as_str() {
                    $(<$doc as $crate::lifecycle::DocumentObserver>::NAME => <$doc as $crate::lifecycle::DocumentObserver>::handle(event),)*
                    _ => unknown(),
                },
                $crate::Call::View { command, event } => match command.as_str() {
                    $(<$view as $crate::view::ViewObserver>::NAME => <$view as $crate::view::ViewObserver>::handle(*event),)*
                    _ => unknown(),
                },
                $crate::Call::Tool { command, context, input } => match command.as_str() {
                    $(<$tool as $crate::Command>::NAME => {
                        std::thread_local! {
                            static SLOT: $crate::tool::Session<<$tool as $crate::tool::Tool>::State>
                                = const { $crate::tool::Session::new(None) };
                        }
                        SLOT.with(|slot| <$tool as $crate::tool::Tool>::handle_input(context,input,slot))
                    },)*
                    _ => unknown(),
                },
                $crate::Call::Provider { name, context, input } => match name.as_str() {
                    $(<$provider as $crate::provider::PointerProvider>::NAME => {
                        std::thread_local! {
                            static SLOT: $crate::tool::Session<<$provider as $crate::provider::PointerProvider>::State>
                                = const { $crate::tool::Session::new(None) };
                        }
                        SLOT.with(|slot| <$provider as $crate::provider::PointerProvider>::handle_input(context,input,slot))
                    },)*
                    _ => unknown(),
                },
                $crate::Call::Start { command, context, arguments } => match command.as_str() {
                    $(<$ext as $crate::Extension>::NAME => <$ext as $crate::Extension>::begin(context, arguments),)*
                    _ => unknown(),
                },
                $crate::Call::Resume { command, context, state, snapshot } => match command.as_str() {
                    $(<$ext as $crate::Extension>::NAME => <$ext as $crate::Extension>::advance(context, state, snapshot),)*
                    _ => unknown(),
                },
            }
        }

        #[cfg(target_arch = "wasm32")]
        mod abi_v3 {
            thread_local! {
                static DATA: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
            }

            #[no_mangle]
            pub extern "C" fn formo_input_v3(len: u32) -> u32 {
                DATA.with_borrow_mut(|data| {
                    data.resize(len as usize, 0);
                    data.as_mut_ptr() as u32
                })
            }

            #[no_mangle]
            pub extern "C" fn formo_call_v3() -> u64 {
                DATA.with_borrow_mut(|data| {
                    *data = $crate::export_plugin!(@dispatch data, $dispatch);
                    ((data.as_ptr() as u64) << 32) | data.len() as u64
                })
            }
        }
    };
}

#[cfg(test)]
mod manifest_tests {
    use super::*;

    #[test]
    fn prebuilt_response_only_handles_a_valid_describe() {
        let data = br#"{"kind":"manifest"}"#;
        let dispatch = |input| {
            dispatch_prebuilt_recipe(
                input,
                |name, args| {
                    assert_eq!(name, "report");
                    assert_eq!(args, "{}");
                    Response::Error {
                        error: Failure::new("plan", "planned"),
                    }
                },
                data,
            )
        };
        assert_eq!(dispatch(br#"{ "kind": "describe" }"#), data);
        for input in [
            br#"{"kind":"start"}"#.as_slice(),
            br#"{"kind":"other"}"#,
            br#"{"kind":"describe","arguments":null}"#,
            br#"{"kind":"describe","command":null}"#,
            br#"{"kind":"describe","extra":1}"#,
            br#"{"kind":"describe","kind":"describe"}"#,
            br#"{"kind":"plan","arguments":{}}"#,
            br#"{"kind":"plan","command":"report"}"#,
            br#"{"kind":"plan","command":"report","arguments":{},"arguments":{}}"#,
            br#"["describe"]"#,
            b"null",
        ] {
            let value: Value = serde_json::from_slice(&dispatch(input)).unwrap();
            assert_eq!(value["error"]["code"], "plugin_call");
        }
        let planned: Value = serde_json::from_slice(&dispatch(
            br#"{"kind":"plan","command":"report","arguments":{}}"#,
        ))
        .unwrap();
        assert_eq!(planned["error"]["code"], "plan");
    }
}
