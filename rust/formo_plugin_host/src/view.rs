// SPDX-License-Identifier: GPL-3.0-or-later
//! A transient feed is local to a live viewport host. It never takes a
//! model executor or a model cursor and cannot return a command to run.
use super::{
    encode_call, invalid, Call, Cancellation, Entry, ExecutionKind, Failure, Guest, GuestInstance,
    Registry, Response, ABI_VERSION, CALL_FUEL,
};
pub use formo_api::viewport::ViewKey;
pub use formo_plugin_api::view::{
    ActiveTool, Cursor, Environment, Fields, Scene, Selection, Topic, ViewEvent, ViewFilter,
    MAX_SELECTION, VERSION,
};
use serde_json::{json, Value};

fn denied() -> Failure {
    Failure::new(
        "permission",
        "The live view or requested topics are not authorized.",
    )
}

pub struct ViewSubscription<'a> {
    guest: &'a Guest,
    command: usize,
    instance: GuestInstance,
    document: String,
    session: u64,
    filter: ViewFilter,
    stop: Cancellation,
    last: Option<(ViewKey, Fields)>,
    sequence: u64,
}

#[derive(Debug)]
pub struct ViewNotice {
    pub key: ViewKey,
    pub sequence: u64,
    pub snapshot: bool,
    pub changed: Vec<Topic>,
    pub output: Value,
}

impl Registry {
    /// Kept out of the model tool list. The console owns the subscription.
    pub fn view_observers(&self, entry: Entry) -> impl Iterator<Item = Value> + '_ {
        self.commands(entry)
            .filter(|(_, spec)| spec.execution == ExecutionKind::ViewObserver)
            .map(|(name, spec)| {
                json!({
                    "name":name,"description":spec.description,"inputSchema":spec.input_schema,
                    "outputSchema":spec.output_schema,
                    "_meta":{"formo/execution":spec.execution,"formo/permissions":spec.permissions,
                    "formo/abi":ABI_VERSION,"formo/view":VERSION,"formo/entries":spec.entries}
                })
            })
    }

    /// Instantiate once per subscription, after validating the filter and
    /// the trusted host's grant. No plugin-supplied model or view identity.
    pub fn subscribe_view(
        &self,
        entry: Entry,
        name: &str,
        document: &str,
        session: u64,
        filter: ViewFilter,
        granted: &[Topic],
    ) -> Result<ViewSubscription<'_>, Failure> {
        let &(i, j) = self.names.get(name).ok_or_else(denied)?;
        let guest = &self.guests[i];
        let spec = &guest.manifest.commands[j];
        if spec.execution != ExecutionKind::ViewObserver
            || !spec.entries.contains(&entry)
            || !filter.topics.iter().all(|t| granted.contains(t))
        {
            return Err(denied());
        }
        if document.is_empty() || document.len() > 256 || session == 0 || !filter.valid() {
            return Err(Failure::new(
                "plugin_arguments",
                "Supply a live document and non-repeating view topics.",
            ));
        }
        let instance = GuestInstance::new(&guest.module()?, CALL_FUEL)?;
        drop(guest.require_loaded()?);
        Ok(ViewSubscription {
            guest,
            command: j,
            instance,
            document: document.into(),
            session,
            filter,
            stop: Cancellation::default(),
            last: None,
            sequence: 0,
        })
    }
}

impl ViewSubscription<'_> {
    pub fn cancellation(&self) -> Cancellation {
        self.stop.clone()
    }

    /// Each delivery must be accompanied by the current live grant. The
    /// owner can force a fresh snapshot after suppressing a stale result.
    pub fn poll(
        &mut self,
        key: ViewKey,
        current: Fields,
        granted: &[Topic],
        resync: bool,
    ) -> Result<Option<ViewNotice>, Failure> {
        let result = self.deliver(key, current, granted, resync);
        if result.is_err() {
            self.stop.cancel();
        }
        result
    }

    fn deliver(
        &mut self,
        key: ViewKey,
        current: Fields,
        granted: &[Topic],
        resync: bool,
    ) -> Result<Option<ViewNotice>, Failure> {
        self.stop.check()?;
        drop(self.guest.require_loaded()?);
        if key.document != self.document
            || key.session != self.session
            || !self.filter.topics.iter().all(|t| granted.contains(t))
        {
            return Err(denied());
        }
        if !key.valid() || !current.valid_for(&self.filter) {
            return Err(invalid());
        }
        let same = self
            .last
            .as_ref()
            .filter(|(old, _)| old.viewport == key.viewport);
        if same.is_some_and(|(old, prior)| {
            key.view_version < old.view_version
                || (key.view_version == old.view_version && current.camera != prior.camera)
        }) {
            return Err(Failure::new(
                "conflict",
                "Out-of-order or inconsistent viewport version.",
            ));
        }
        let snapshot = resync || same.is_none();
        let changed: Vec<_> = self
            .filter
            .topics
            .iter()
            .copied()
            .filter(|t| snapshot || same.is_none_or(|(_, prior)| current.differs(prior, *t)))
            .collect();
        if changed.is_empty() {
            self.last = Some((key, current));
            return Ok(None);
        }
        let sequence = self.sequence.checked_add(1).ok_or_else(invalid)?;
        let event = ViewEvent {
            version: VERSION,
            key: key.clone(),
            sequence,
            snapshot,
            changed: changed.clone(),
            current: current.clone(),
        };
        let bytes = encode_call(Call::View {
            command: self.guest.manifest.commands[self.command].name.clone(),
            event: Box::new(event),
        })?;
        self.stop.check()?;
        let response = self.instance.exchange(&bytes, CALL_FUEL)?.response;
        self.stop.check()?;
        drop(self.guest.require_loaded()?);
        let schema = self.guest.contracts[self.command]
            .output
            .as_ref()
            .ok_or_else(invalid)?;
        let output = match response {
            Response::Notification { output }
                if output.to_string().len() <= 16 * 1024 && schema.is_valid(&output) =>
            {
                output
            }
            Response::Notification { .. } => {
                return Err(Failure::new(
                    "plugin_output",
                    "Invalid or oversized view notification.",
                ))
            }
            Response::Error { error } => return Err(error),
            _ => return Err(denied()),
        };
        self.stop.check()?;
        self.last = Some((key.clone(), current));
        self.sequence = sequence;
        Ok(Some(ViewNotice {
            key,
            sequence,
            snapshot,
            changed,
            output,
        }))
    }
}

impl Drop for ViewSubscription<'_> {
    fn drop(&mut self) {
        self.stop.cancel()
    }
}
