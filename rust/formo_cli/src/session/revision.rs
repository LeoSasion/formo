// SPDX-License-Identifier: GPL-3.0-or-later
//! MCP resource updates are hints. Clients continue from their own journal
//! cursor, even after notifications coalesce. No model events are copied.
use super::{rpc_error, rpc_response, workbench, Session};
use crate::print_json;
use formo_core::model::Document;
use serde_json::{json, Value};
use std::{
    hash::{BuildHasher, RandomState},
    sync::mpsc::{sync_channel, SyncSender, TryRecvError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const URI: &str = "formo://model/revision";
const MIME: &str = "application/json";

#[derive(serde::Deserialize, serde::Serialize)]
pub(crate) struct Head {
    document_id: String,
    revision: String,
    // Private to the bridge, never part of the public revision resource.
    scope: u64,
}

fn head(doc: Option<&Document>) -> Option<Head> {
    let value = if let Some(doc) = doc {
        let reply = doc.status();
        Head {
            document_id: reply.document_id,
            revision: reply.revision,
            scope: 0,
        }
    } else {
        workbench::revision().ok()?
    };
    (!value.document_id.is_empty() && !value.revision.is_empty()).then_some(value)
}

fn notify() -> Result<(), &'static str> {
    print_json(
        &json!({"jsonrpc":"2.0", "method":"notifications/resources/updated",
                       "params":{"uri":URI}}),
    )
}

/// One outstanding wait covers both local and external commits. A burst
/// coalesces at the next authorized metadata read, without copying events.
struct Remote {
    observer: u64,
    scope: u64,
    signal: SyncSender<()>,
    worker: JoinHandle<()>,
    start_after_reply: bool,
}

impl Remote {
    fn start(mut seen: Head) -> Result<Self, ()> {
        // Correlate cancellation only. The bridge independently checks the
        // calling grant, even when two processes use the same observer ID.
        let observer = RandomState::new().hash_one(());
        let scope = seen.scope;
        let mut first = Some(workbench::begin_wait(observer, &seen).map_err(|_| ())?);
        let (tx, rx) = sync_channel(1);
        let worker = thread::Builder::new()
            .name("formo-revision".into())
            .spawn(move || {
                // Do not send before the subscription response has been flushed.
                if rx.recv().is_err() {
                    return;
                }
                let stopped = || matches!(rx.try_recv(), Err(TryRecvError::Disconnected));
                while !stopped() {
                    let start = Instant::now();
                    let pending = first
                        .take()
                        .map_or_else(|| workbench::begin_wait(observer, &seen), Ok);
                    let Ok(changed) = pending.and_then(workbench::wait_revision) else {
                        return;
                    };
                    if !changed {
                        // The workbench holds idle waits for a second. Do not
                        // spin against a broken endpoint returning immediately.
                        if start.elapsed() < Duration::from_millis(250) {
                            return;
                        }
                        continue;
                    }
                    if stopped() {
                        return;
                    }
                    let Some(fresh) = head(None) else {
                        return;
                    };
                    if fresh.document_id != seen.document_id
                        || fresh.scope != scope
                        || fresh.revision == seen.revision
                    {
                        return;
                    }
                    if stopped() || notify().is_err() {
                        return;
                    }
                    seen = fresh;
                }
            })
            .map_err(|_| ())?;
        Ok(Self {
            observer,
            scope,
            signal: tx,
            worker,
            start_after_reply: true,
        })
    }
}

#[derive(Default)]
pub struct Feed {
    local: Option<String>,
    remote: Option<Remote>,
}

impl Feed {
    pub(super) fn stop(&mut self) {
        self.local = None;
        if let Some(remote) = self.remote.take() {
            drop(remote.signal);
            if !remote.start_after_reply && !remote.worker.is_finished() {
                workbench::cancel_revision(remote.observer);
            }
            let _ = remote.worker.join();
        }
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Session {
    pub fn after_reply(&mut self) -> Result<(), &'static str> {
        if let Some(remote) = &mut self.feed.remote {
            if std::mem::take(&mut remote.start_after_reply) {
                let _ = remote.signal.try_send(());
            }
        } else if let (Some(seen), Some(doc)) = (&mut self.feed.local, &self.local) {
            let current = doc.status().revision;
            if *seen != current {
                notify()?;
                *seen = current;
            }
        }
        Ok(())
    }

    pub(super) fn resource(&mut self, id: Value, method: &str, params: &Value) -> Value {
        if matches!(method, "resources/list" | "resources/templates/list")
            && !params["cursor"].is_null()
        {
            return rpc_error(id, -32602, "No further resource pages.");
        }
        if method == "resources/list" {
            return rpc_response(
                id,
                json!({"resources":[{
                    "uri":URI,"name":"model_revision","mimeType":MIME,
                    "description":"Current document ID and revision. Subscribe for coalesced hints and use changes_since with your own cursor."
                }]}),
            );
        }
        if method == "resources/templates/list" {
            return rpc_response(id, json!({"resourceTemplates":[]}));
        }
        let Some(uri) = params["uri"].as_str() else {
            return rpc_error(id, -32602, "Expected a resource URI.");
        };
        if uri != URI {
            return rpc_error(id, -32002, "Unknown resource.");
        }
        if method == "resources/unsubscribe" {
            self.feed.stop();
            return rpc_response(id, json!({}));
        }
        let Some(current) = head(self.local.as_ref()) else {
            self.feed.stop();
            return rpc_error(id, -32002, "The document is unavailable.");
        };
        if method == "resources/read" {
            return rpc_response(
                id,
                json!({"contents":[{"uri":URI,"mimeType":MIME,
                "text":json!({"document_id":current.document_id, "revision":current.revision}).to_string()}]}),
            );
        }
        if self.local.is_some() {
            self.feed.local.get_or_insert(current.revision);
        } else if self
            .feed
            .remote
            .as_ref()
            .is_none_or(|r| r.scope != current.scope || r.worker.is_finished())
        {
            self.feed.stop();
            let Ok(worker) = Remote::start(current) else {
                return rpc_error(id, -32603, "Cannot start this subscription.");
            };
            self.feed.remote = Some(worker);
        }
        rpc_response(id, json!({}))
    }
}
