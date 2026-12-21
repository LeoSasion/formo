// SPDX-License-Identifier: GPL-3.0-or-later
//! A workbench-only source of suggestions for a tool owned by another plugin.
//! The host supplies the pointer. A provider cannot synthesize a model target,
//! change the real hit, receive keyboard input or submit a recipe.
use super::{
    tool::{Handle, Point, Pointer, PointerPhase, Session, ToolContext},
    *,
};

pub const PROVIDER_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    Pick,
    Snap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    PointerRead,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderSpec {
    pub name: String,
    pub description: String,
    pub provider_version: u32,
    pub entry: Entry,
    pub access: Access,
    pub features: Vec<Feature>,
    pub options: Value,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub coalesce_moves: bool,
}

/// Only the host assigns the qualified provider name. The local ID has
/// meaning to this provider during this interaction, never to the model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suggestion {
    pub provider: String,
    pub id: String,
    pub world: Point,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Candidates {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub picks: Vec<Handle>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub snaps: Vec<Handle>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProviderInput {
    Activate {
        options: Value,
        features: Vec<Feature>,
    },
    Sample {
        sequence: u64,
        phase: PointerPhase,
        pointer: Box<Pointer>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderOutput {
    pub sequence: u64,
    pub candidates: Candidates,
}

pub trait PointerProvider {
    const NAME: &'static str;
    const DESCRIPTION: &'static str;
    const FEATURES: &'static [Feature];
    /// Set only for providers that can skip intermediate motion samples.
    /// A provider that tracks a stroke or accumulates distance needs them all.
    const COALESCE_MOVES: bool = false;
    type Options: DeserializeOwned + JsonSchema;
    type State: 'static;

    /// A binding may select a subset of the declared features.
    fn activate(
        context: &ToolContext,
        options: Self::Options,
        features: &[Feature],
    ) -> Result<Self::State, Failure>;

    /// The incoming pointer contains the original host hit and inference.
    /// Return at most 64 candidates of each granted kind in preference order.
    fn sample(
        context: &ToolContext,
        state: &mut Self::State,
        phase: PointerPhase,
        pointer: &Pointer,
    ) -> Result<Candidates, Failure>;

    #[doc(hidden)]
    fn spec() -> ProviderSpec {
        ProviderSpec {
            name: Self::NAME.to_owned(),
            description: Self::DESCRIPTION.to_owned(),
            provider_version: PROVIDER_VERSION,
            entry: Entry::Workbench,
            access: Access::PointerRead,
            features: Self::FEATURES.to_vec(),
            options: schemars::schema_for!(Self::Options).to_value(),
            coalesce_moves: Self::COALESCE_MOVES,
        }
    }

    #[doc(hidden)]
    fn handle_input(
        context: ToolContext,
        input: ProviderInput,
        slot: &Session<Self::State>,
    ) -> Response {
        let run = || {
            let closed = || Failure::new("tool_closed", "Activate the pointer provider again.");
            let previous = slot.take();
            let (sequence, state, candidates) = match (previous, input) {
                (None, ProviderInput::Activate { options, features }) => {
                    let options = serde_json::from_value(options).map_err(|_| {
                        Failure::new("plugin_arguments", "Check the pointer provider options.")
                    })?;
                    (
                        1,
                        Self::activate(&context, options, &features)?,
                        Candidates::default(),
                    )
                }
                (
                    Some((bound, expected, mut state)),
                    ProviderInput::Sample {
                        sequence,
                        phase,
                        pointer,
                    },
                ) if bound == context && sequence == expected => {
                    let next = sequence.checked_add(1).ok_or_else(closed)?;
                    let candidates = Self::sample(&context, &mut state, phase, &pointer)?;
                    (next, state, candidates)
                }
                _ => return Err(closed()),
            };
            slot.set(Some((context, sequence, state)));
            Ok(ProviderOutput {
                sequence,
                candidates,
            })
        };
        match run() {
            Ok(output) => Response::Provider { output },
            Err(error) => Response::Error { error },
        }
    }
}
