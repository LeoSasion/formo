// SPDX-License-Identifier: GPL-3.0-or-later
//! A bounded sequence of read-only requests followed by one optional edit batch.
//! State belongs to this invocation. Repeated reads never cross document revisions.
use super::*;
use serde::de::DeserializeOwned;

/// These values come from the host, never from command arguments.
#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Context {
    pub entry: Entry,
    pub action: Action,
}

/// Only the answers to this command's most recent read. Lengths are in metres.
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub document_id: String,
    pub revision: String,
    pub results: Vec<Outcome>,
}

/// Ask for another batch, or publish a typed result with optional model steps.
/// The host owns the action, base revision and commit.
pub enum Next<S, T> {
    Read { recipe: Recipe, state: S },
    Finish { recipe: Recipe, output: T },
}

impl<S, T> Next<S, T> {
    pub fn read(steps: Vec<Step>, state: S) -> Self {
        Self::Read {
            recipe: Recipe {
                unit: Unit::M,
                steps,
            },
            state,
        }
    }

    pub fn report(output: T) -> Self {
        Self::finish(output, vec![])
    }

    pub fn finish(output: T, steps: Vec<Step>) -> Self {
        Self::Finish {
            recipe: Recipe {
                unit: Unit::M,
                steps,
            },
            output,
        }
    }
}

pub type ExtensionResult<C> =
    Result<Next<<C as Extension>::State, <C as Extension>::Output>, Failure>;

/// Implement this for algorithms that need model data. The first response must
/// be a read (empty steps request the document identity and revision only).
/// Use a small serializable State for the next callback. Do not keep pointers
/// or rely on globals surviving across calls.
pub trait Extension {
    type Arguments: DeserializeOwned + JsonSchema;
    type State: Serialize + DeserializeOwned;
    type Output: Serialize + JsonSchema;

    const NAME: &'static str;
    const DESCRIPTION: &'static str;
    const ENTRIES: &'static [Entry];
    const PERMISSIONS: &'static [Capability];
    /// Set only when every ChangesSince result handles all parent changes
    /// in a single event, including undo and redo. No extra grant is implied.
    const MULTIPLE_PARENT_CHANGES: bool = false;

    fn start(context: Context, args: Self::Arguments) -> ExtensionResult<Self>;
    fn resume(context: Context, state: Self::State, snapshot: Snapshot) -> ExtensionResult<Self>;

    fn spec() -> CommandSpec {
        let mut input_schema = schemars::schema_for!(Self::Arguments).to_value();
        if Self::MULTIPLE_PARENT_CHANGES {
            input_schema["x-formo-event-page"] = Value::from(2);
        }
        CommandSpec {
            name: Self::NAME.to_owned(),
            execution: ExecutionKind::Extension,
            description: Self::DESCRIPTION.to_owned(),
            entries: Self::ENTRIES.to_vec(),
            permissions: Self::PERMISSIONS.to_vec(),
            input_schema,
            output_schema: Some(schemars::schema_for!(Self::Output).to_value()),
            tool: None,
        }
    }

    #[doc(hidden)]
    fn begin(context: Context, arguments: Value) -> Response {
        let args = serde_json::from_value(arguments)
            .map_err(|_| Failure::new("plugin_arguments", "Check the command input schema."));
        response(args.and_then(|args| Self::start(context, args)))
    }

    #[doc(hidden)]
    fn advance(context: Context, state: Value, snapshot: Snapshot) -> Response {
        let state = serde_json::from_value(state)
            .map_err(|_| Failure::new("plugin_state", "Cannot resume this command."));
        response(state.and_then(|state| Self::resume(context, state, snapshot)))
    }
}

fn response<S: Serialize, T: Serialize>(next: Result<Next<S, T>, Failure>) -> Response {
    let result = match next {
        Ok(Next::Read { recipe, state }) => {
            serde_json::to_value(state).map(|state| Response::Read { recipe, state })
        }
        Ok(Next::Finish { recipe, output }) => {
            serde_json::to_value(output).map(|output| Response::Finish { recipe, output })
        }
        Err(error) => return Response::Error { error },
    };
    result.unwrap_or_else(|_| Response::Error {
        error: Failure::new(
            "plugin_output",
            "Cannot encode the command state or result.",
        ),
    })
}
