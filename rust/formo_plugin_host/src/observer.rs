// SPDX-License-Identifier: GPL-3.0-or-later
//! Deliver committed pages outside model execution. The only input to a
//! callback is a validated, read-only result. Its output cannot plan a write.
use super::{
    encode_call, invalid, Call, Entry, Execution, ExecutionKind, Failure, Registry, Response,
    CALL_FUEL,
};
use formo_api::{Action, Outcome, PluginResult, Reply, Request, VERSION};
use formo_plugin_api::observer::EventPage;
pub use formo_plugin_api::observer::EventQuery;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

fn denied() -> Failure {
    Failure::new(
        "permission",
        "An observer can only read a committed event page.",
    )
}

impl Execution<'_> {
    /// Used by CLI, MCP and one-off workbench queries. The event page is
    /// retained in the reply so recipients can resume even when it is empty.
    pub(super) fn observe(
        self,
        check: &dyn Fn() -> Result<(), Failure>,
        execute: impl FnOnce(Request) -> Result<Reply, Failure>,
    ) -> Result<Reply, Failure> {
        let query = serde_json::from_value(self.invocation.arguments).map_err(|_| {
            Failure::new(
                "plugin_arguments",
                "Supply an event cursor and optional filter.",
            )
        })?;
        deliver(
            self.guest,
            (self.spec, self.output),
            self.entry,
            query,
            self.invocation.base,
            check,
            execute,
        )
    }
}

fn deliver(
    guest: &super::Guest,
    (spec, schema): (&formo_plugin_api::CommandSpec, &jsonschema::Validator),
    entry: Entry,
    query: EventQuery,
    base: Option<String>,
    check: &dyn Fn() -> Result<(), Failure>,
    execute: impl FnOnce(Request) -> Result<Reply, Failure>,
) -> Result<Reply, Failure> {
    drop(guest.require_loaded()?);
    let mut request = Request::new(Action::Query);
    let since = query.since.clone();
    let limit = query.limit;
    request.base = base.clone();
    request.steps.push(query.into_step());
    let mut reply = execute(request)?;
    check()?;
    drop(guest.require_loaded()?);
    if !reply.ok {
        if reply.version != VERSION
            || reply.error.is_none()
            || !reply.events.is_empty()
            || !reply.results.is_empty()
            || reply.plugin.is_some()
        {
            return Err(invalid());
        }
        return Ok(reply);
    }
    let [Outcome::Changes { items, next, more }] = reply.results.as_slice() else {
        return Err(invalid());
    };
    if reply.version != VERSION
        || reply.document_id.is_empty()
        || reply.revision.is_empty()
        || reply.error.is_some()
        || !reply.events.is_empty()
        || reply.plugin.is_some()
        || base.is_some_and(|rev| rev != reply.revision)
        || items.len() > limit
        || next.is_empty()
        || *more != (next != &reply.revision)
        || (next == &since && (*more || !items.is_empty()))
        || items
            .iter()
            .any(|event| !matches!(event.action, Action::Apply | Action::Undo | Action::Redo))
    {
        return Err(invalid());
    }
    if items.is_empty() {
        return Ok(reply);
    }
    let mut references = 0;
    let mut definitions = 0;
    let mut seen = std::collections::HashSet::with_capacity(items.len());
    for (index, event) in items.iter().enumerate() {
        if event.revision.is_empty()
            || event.revision == since
            || !seen.insert(&event.revision)
            || (event.revision == *next && index + 1 != items.len())
            || (*more && event.revision == reply.revision)
        {
            return Err(invalid());
        }
        references += event.changes.reference_count();
        definitions += event.changes.definitions.len();
        if references > formo_api::MAX_EVENT_REFERENCES
            || definitions > formo_api::MAX_EVENT_DEFINITIONS
        {
            return Err(invalid());
        }
    }
    // An older guest can silently ignore an unknown field on Changes and
    // miscount released objects. Reject the whole matching page before the
    // callback. Registration has already checked the two exact schemas.
    if items.iter().any(|e| !e.changes.reparentings.is_empty())
        && spec.input_schema != EventQuery::schema_with_reparentings()
    {
        return Err(Failure::new(
            "resync_required",
            "Refresh the document. This observer cannot read multiple parent changes.",
        ));
    }
    let page = EventPage {
        document_id: reply.document_id.clone(),
        revision: reply.revision.clone(),
        since,
        next: next.clone(),
        more: *more,
        items: items.clone(),
    };
    let bytes = encode_call(Call::Observe {
        command: spec.name.clone(),
        entry,
        page,
    })?;
    // Only the committed page can add fuel. The journal cap also bounds
    // the total callback budget, independent of the requested page length.
    let work = (references + definitions).min(formo_api::MAX_EVENT_REFERENCES);
    let budget = CALL_FUEL + work as u64 * 6144;
    let response = guest.exchange_checked(&bytes, budget, check)?.response;
    check()?;
    drop(guest.require_loaded()?);
    let data = match response {
        Response::Notification { output } if schema.is_valid(&output) => output,
        Response::Notification { .. } => {
            return Err(Failure::new(
                "plugin_output",
                "Invalid notification payload.",
            ))
        }
        Response::Error { error } => return Err(error),
        _ => return Err(denied()),
    };
    reply.plugin = Some(PluginResult {
        command: format!("{}.{}", guest.manifest.id, spec.name),
        source_revision: reply.revision.clone(),
        data,
    });
    Ok(reply)
}

/// Keep this handle on the owning thread while a callback runs elsewhere.
#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);

impl Cancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn check(&self) -> Result<(), Failure> {
        if self.0.load(Ordering::Acquire) {
            Err(Failure::new(
                "cancelled",
                "This operation is no longer active.",
            ))
        } else {
            Ok(())
        }
    }
}

pub struct Subscription<'a> {
    registry: &'a Registry,
    entry: Entry,
    name: String,
    document: String,
    query: EventQuery,
    stop: Cancellation,
}

pub struct Notice {
    pub next: String,
    pub more: bool,
    pub matched: usize,
    pub notification: Option<PluginResult>,
}

impl Registry {
    /// The caller owns the session and must supply its live read grant again
    /// on each delivery. No guest callback runs during registration.
    pub fn subscribe(
        &self,
        entry: Entry,
        name: &str,
        document: &str,
        query: EventQuery,
    ) -> Result<Subscription<'_>, Failure> {
        let &(i, j) = self.names.get(name).ok_or_else(denied)?;
        let guest = &self.guests[i];
        let spec = &guest.manifest.commands[j];
        if spec.execution != ExecutionKind::Observer || !spec.entries.contains(&entry) {
            return Err(denied());
        }
        drop(guest.require_loaded()?);
        if document.is_empty()
            || !guest.contracts[j]
                .input
                .is_valid(&serde_json::to_value(&query).map_err(|_| invalid())?)
        {
            return Err(Failure::new(
                "plugin_arguments",
                "Supply a document and valid event options.",
            ));
        }
        Ok(Subscription {
            registry: self,
            entry,
            name: name.to_owned(),
            document: document.to_owned(),
            query,
            stop: Cancellation::default(),
        })
    }
}

impl Subscription<'_> {
    pub fn cancellation(&self) -> Cancellation {
        self.stop.clone()
    }
    pub fn since(&self) -> &str {
        &self.query.since
    }

    /// Scan at most one bounded page per call. The host decides when to
    /// request another. Advance only after the observer and grants succeed.
    pub fn poll(
        &mut self,
        document: &str,
        revision: &str,
        read: bool,
        execute: impl FnOnce(Request) -> Result<Reply, Failure>,
    ) -> Result<Notice, Failure> {
        self.stop.check()?;
        if !read || self.document != document || revision.is_empty() {
            self.stop.cancel();
            return Err(denied());
        }
        let (i, j) = self.registry.names[&self.name];
        let guest = &self.registry.guests[i];
        let reply = deliver(
            guest,
            (
                &guest.manifest.commands[j],
                guest.contracts[j].output.as_ref().ok_or_else(invalid)?,
            ),
            self.entry,
            self.query.clone(),
            Some(revision.to_owned()),
            &|| self.stop.check(),
            |request| {
                self.stop.check()?;
                let reply = execute(request)?;
                self.stop.check()?;
                if reply.ok && reply.document_id != self.document {
                    self.stop.cancel();
                    return Err(denied());
                }
                Ok(reply)
            },
        )?;
        self.stop.check()?;
        if !reply.ok {
            return Err(reply.error.unwrap_or_else(invalid));
        }
        let [Outcome::Changes { next, more, items }] = reply.results.as_slice() else {
            return Err(invalid());
        };
        drop(guest.require_loaded()?);
        self.query.since = next.clone();
        Ok(Notice {
            next: next.clone(),
            more: *more,
            matched: items.len(),
            notification: reply.plugin,
        })
    }
}

impl Drop for Subscription<'_> {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}
