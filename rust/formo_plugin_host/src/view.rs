// SPDX-License-Identifier: GPL-3.0-or-later
//! A transient feed is local to a live viewport host. It never takes a
//! model executor or a model cursor and cannot return a command to run.
use super::{
    invalid,
    live::{denied, Callback},
    Call, Cancellation, Entry, ExecutionKind, Failure, Registry,
};
pub use formo_api::viewport::ViewKey;
pub use formo_plugin_api::view::{
    ActiveTool, Cursor, Environment, Fields, Scene, Selection, Topic, ViewEvent, ViewFilter,
    MAX_SELECTION, VERSION,
};
use serde_json::Value;

pub struct ViewSubscription<'a> {
    callback: Callback<'a>,
    document: String,
    session: u64,
    filter: ViewFilter,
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
        self.desktop_observers(entry, ExecutionKind::ViewObserver, "formo/view", VERSION)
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
        if !filter.topics.iter().all(|t| granted.contains(t)) {
            return Err(denied());
        }
        if document.is_empty() || document.len() > 256 || session == 0 || !filter.valid() {
            return Err(Failure::new(
                "plugin_arguments",
                "Supply a live document and non-repeating view topics.",
            ));
        }
        Ok(ViewSubscription {
            callback: self.callback(entry, name, ExecutionKind::ViewObserver)?,
            document: document.into(),
            session,
            filter,
            last: None,
            sequence: 0,
        })
    }
}

impl ViewSubscription<'_> {
    pub fn cancellation(&self) -> Cancellation {
        self.callback.cancellation()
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
            self.cancellation().cancel();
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
        self.callback.check()?;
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
        let output = self.callback.notify(|command| Call::View {
            command,
            event: Box::new(event),
        })?;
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
