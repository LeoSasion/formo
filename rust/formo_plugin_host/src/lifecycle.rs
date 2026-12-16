// SPDX-License-Identifier: GPL-3.0-or-later
//! A local subscription has one attachment and at most one terminal event.
//! No model executor, URL, path, view fields or successor document is passed.
use super::{
    invalid,
    live::{denied, Callback},
    Call, Cancellation, Entry, ExecutionKind, Failure, Registry,
};
pub use formo_plugin_api::lifecycle::{DocumentEvent, DocumentFilter, DocumentKey, Phase, VERSION};
use serde_json::Value;

pub struct DocumentSubscription<'a> {
    callback: Callback<'a>,
    document: String,
    session: u64,
    filter: DocumentFilter,
    attached: bool,
}

#[derive(Debug)]
pub struct DocumentNotice {
    pub key: DocumentKey,
    pub phase: Phase,
    pub output: Value,
}

impl Registry {
    pub fn document_observers(&self, entry: Entry) -> impl Iterator<Item = Value> + '_ {
        self.desktop_observers(
            entry,
            ExecutionKind::DocumentObserver,
            "formo/lifecycle",
            VERSION,
        )
    }

    pub fn subscribe_document(
        &self,
        entry: Entry,
        name: &str,
        key: &DocumentKey,
        filter: DocumentFilter,
        granted: &[Phase],
    ) -> Result<DocumentSubscription<'_>, Failure> {
        if !key.valid() || !filter.valid() {
            return Err(Failure::new(
                "plugin_arguments",
                "Provide a live document and non-repeating lifecycle phases.",
            ));
        }
        if !filter.phases.iter().all(|p| granted.contains(p)) {
            return Err(denied());
        }
        Ok(DocumentSubscription {
            callback: self.callback(entry, name, ExecutionKind::DocumentObserver)?,
            document: key.document.clone(),
            session: key.session,
            filter,
            attached: false,
        })
    }
}

impl DocumentSubscription<'_> {
    pub fn cancellation(&self) -> Cancellation {
        self.callback.cancellation()
    }

    /// The host supplies the displayed revision and current authorization.
    /// A filtered end still invalidates the instance, as does any error.
    pub fn notify(
        &mut self,
        key: DocumentKey,
        phase: Phase,
        granted: &[Phase],
    ) -> Result<Option<DocumentNotice>, Failure> {
        let result = self.deliver(key, phase, granted);
        if result.is_err() || phase != Phase::Attached {
            self.cancellation().cancel();
        }
        result
    }

    fn deliver(
        &mut self,
        key: DocumentKey,
        phase: Phase,
        granted: &[Phase],
    ) -> Result<Option<DocumentNotice>, Failure> {
        self.callback.check()?;
        if key.session != self.session
            || key.document != self.document
            || !self.filter.phases.iter().all(|p| granted.contains(p))
        {
            return Err(denied());
        }
        if !key.valid() || self.attached == (phase == Phase::Attached) {
            return Err(invalid());
        }
        self.attached = true;
        if !self.filter.phases.contains(&phase) {
            return Ok(None);
        }
        let event = DocumentEvent {
            version: VERSION,
            key: key.clone(),
            phase,
        };
        let output = self
            .callback
            .notify(|command| Call::Document { command, event })?;
        Ok(Some(DocumentNotice { key, phase, output }))
    }
}
