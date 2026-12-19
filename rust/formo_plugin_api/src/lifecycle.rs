// SPDX-License-Identifier: GPL-3.0-or-later
//! Observe the lifetime of one authorized root document binding. A change
//! of scope never grants access to the document or context that replaces it.
use super::*;

pub const VERSION: u32 = 1;

/// Only Attached is nonterminal. New subscriptions use independent guest state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// The current root document when this subscription started.
    Attached,
    /// The project remains open but is no longer active.
    Switched,
    /// Document content or identity was replaced within the same session.
    Replaced,
    /// The active project or its application window was closed.
    Closed,
    /// The user entered a nested editing context.
    LeftRoot,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentFilter {
    #[schemars(range(min = 1, max = 1))]
    pub version: u32,
    #[schemars(length(min = 1, max = 5))]
    pub phases: Vec<Phase>,
}
impl DocumentFilter {
    pub fn schema() -> Value {
        schemars::schema_for!(Self).to_value()
    }
    pub fn valid(&self) -> bool {
        self.version == VERSION
            && (1..=5).contains(&self.phases.len())
            && self
                .phases
                .iter()
                .enumerate()
                .all(|(i, p)| !self.phases[..i].contains(p))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentKey {
    pub document: String,
    /// Opaque local session identity. Never an address, path or credential.
    pub session: u64,
    /// Last displayed model revision when the event was issued.
    pub revision: String,
}

impl DocumentKey {
    pub fn valid(&self) -> bool {
        self.session != 0
            && [&self.document, &self.revision]
                .into_iter()
                .all(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentEvent {
    pub version: u32,
    pub key: DocumentKey,
    pub phase: Phase,
}

pub trait DocumentObserver {
    type Output: Serialize + JsonSchema;
    const NAME: &'static str;
    const DESCRIPTION: &'static str;
    fn observe(event: DocumentEvent) -> Result<Self::Output, Failure>;

    #[doc(hidden)]
    fn spec() -> CommandSpec {
        CommandSpec {
            name: Self::NAME.into(),
            description: Self::DESCRIPTION.into(),
            execution: ExecutionKind::DocumentObserver,
            entries: vec![Entry::Workbench],
            permissions: vec![Capability::DocumentLifecycle],
            input_schema: DocumentFilter::schema(),
            output_schema: Some(schemars::schema_for!(Self::Output).to_value()),
            tool: None,
        }
    }

    #[doc(hidden)]
    fn handle(event: DocumentEvent) -> Response {
        super::observer::notification(Self::observe(event))
    }
}
