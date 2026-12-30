// SPDX-License-Identifier: GPL-3.0-or-later
//! Observe committed records on demand. The host constructs the only read,
//! owns the cursor, and never interprets a notification as a model command.
use super::*;

const EVENT_PAGE: &str = "x-formo-event-page";
const MULTIPLE_PARENTS: u64 = 2;

pub(super) fn declare_reparentings(schema: &mut Value) {
    schema[EVENT_PAGE] = Value::from(MULTIPLE_PARENTS);
}

impl CommandSpec {
    /// An absent annotation selects the legacy page. None rejects an unknown version.
    #[doc(hidden)]
    pub fn multiple_parent_changes(&self) -> Option<bool> {
        match self.input_schema.get(EVENT_PAGE) {
            None => Some(false),
            Some(version) if version.as_u64() == Some(MULTIPLE_PARENTS) => Some(true),
            Some(_) => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EventQuery {
    #[schemars(length(min = 1, max = 256))]
    pub since: String,
    #[serde(default = "event_page_size")]
    #[schemars(range(min = 1, max = 64))]
    pub limit: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<Box<EventFilter>>,
}

impl EventQuery {
    pub fn schema() -> Value {
        schemars::schema_for!(Self).to_value()
    }

    /// A schema annotation, not an extra query argument. Hosts that only
    /// recognize the original observer contract reject this declaration.
    pub fn schema_with_reparentings() -> Value {
        let mut schema = Self::schema();
        declare_reparentings(&mut schema);
        schema
    }

    pub fn into_step(self) -> Step {
        Step::ChangesSince {
            since: self.since,
            limit: self.limit,
            filter: self.filter,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventPage {
    pub document_id: String,
    /// Current head of this open session, possibly newer than next.
    pub revision: String,
    pub since: String,
    pub next: String,
    pub more: bool,
    /// Complete transactions in commit order. With a filter, the last
    /// matching transaction need not coincide with the outgoing cursor.
    pub items: Vec<Event>,
}

pub trait Observer {
    type Output: Serialize + JsonSchema;
    const NAME: &'static str;
    const DESCRIPTION: &'static str;
    const ENTRIES: &'static [Entry];
    /// Opt in only when the observer accounts for every parent change in
    /// a transaction. Legacy observers must resync on such a page.
    const MULTIPLE_PARENT_CHANGES: bool = false;

    fn observe(entry: Entry, page: EventPage) -> Result<Self::Output, Failure>;

    #[doc(hidden)]
    fn spec() -> CommandSpec {
        CommandSpec {
            name: Self::NAME.into(),
            execution: ExecutionKind::Observer,
            description: Self::DESCRIPTION.into(),
            entries: Self::ENTRIES.to_vec(),
            permissions: vec![Capability::ModelRead],
            input_schema: if Self::MULTIPLE_PARENT_CHANGES {
                EventQuery::schema_with_reparentings()
            } else {
                EventQuery::schema()
            },
            output_schema: Some(schemars::schema_for!(Self::Output).to_value()),
            tool: None,
        }
    }

    #[doc(hidden)]
    fn handle(entry: Entry, page: EventPage) -> Response {
        notification(Self::observe(entry, page))
    }
}

pub(super) fn notification<T: Serialize>(result: Result<T, Failure>) -> Response {
    match result.and_then(|value| {
        serde_json::to_value(value)
            .map_err(|_| Failure::new("plugin_output", "Cannot encode the observer notification."))
    }) {
        Ok(output) => Response::Notification { output },
        Err(error) => Response::Error { error },
    }
}

// The observer-only module must not need a decoder for any modeling command.
#[doc(hidden)]
pub fn dispatch_observer(bytes: &[u8], handler: impl FnOnce(Call) -> Response) -> Vec<u8> {
    #[derive(Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
    enum Callback {
        Describe,
        Document {
            command: String,
            event: lifecycle::DocumentEvent,
        },
        View {
            command: String,
            event: Box<view::ViewEvent>,
        },
        Observe {
            command: String,
            entry: Entry,
            page: EventPage,
        },
    }
    let call = match serde_json::from_slice::<Callback>(bytes) {
        Ok(Callback::Describe) => Some(Call::Describe),
        Ok(Callback::Document { command, event }) => Some(Call::Document { command, event }),
        Ok(Callback::View { command, event }) => Some(Call::View { command, event }),
        Ok(Callback::Observe {
            command,
            entry,
            page,
        }) => Some(Call::Observe {
            command,
            entry,
            page,
        }),
        Err(_) => None,
    };
    super::encode_response(call, handler)
}
