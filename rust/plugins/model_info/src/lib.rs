// SPDX-License-Identifier: GPL-3.0-or-later
//! Summarize one subscribed page without reading the model or retaining IDs.
use formo_plugin_api::{
    observer::{EventPage, Observer},
    Action, Entry, EventTopic, Failure,
};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::HashSet;

pub struct Activity;

#[derive(Serialize, JsonSchema)]
pub struct Summary {
    pub transactions: usize,
    pub undos: usize,
    pub redos: usize,
    /// Number of distinct top-level IDs touched in matching transactions.
    pub objects: usize,
    /// Signed change across matching transactions, not the document total.
    pub net_objects: i64,
    pub topics: Vec<EventTopic>,
}

impl Observer for Activity {
    type Output = Summary;
    const NAME: &'static str = "activity";
    const DESCRIPTION: &'static str =
        "Summarize committed edits, distinct affected objects and undo/redo on one event page.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];

    fn observe(_: Entry, page: EventPage) -> Result<Summary, Failure> {
        // Reserve for the largest transaction. Repeated edits to the same
        // objects across a page should not multiply the size of this set.
        let capacity = page
            .items
            .iter()
            .map(|item| {
                let c = &item.changes;
                c.created.len() + c.updated.len() + c.removed.len()
            })
            .max()
            .unwrap_or_default();
        let mut ids = HashSet::with_capacity(capacity);
        let mut net = 0;
        let (mut undos, mut redos) = (0, 0);
        let mut topics = Vec::new();
        for item in &page.items {
            let changes = &item.changes;
            match item.action {
                Action::Undo => undos += 1,
                Action::Redo => redos += 1,
                Action::Apply => {}
                _ => return Err(Failure::new("event", "Expected committed model events.")),
            }
            for &topic in &changes.topics {
                if !topics.contains(&topic) {
                    topics.push(topic);
                }
            }
            ids.extend(
                changes
                    .created
                    .iter()
                    .chain(&changes.updated)
                    .chain(&changes.removed),
            );
            net += changes.created.len() as i64 - changes.removed.len() as i64;
        }
        Ok(Summary {
            transactions: page.items.len(),
            undos,
            redos,
            objects: ids.len(),
            net_objects: net,
            topics,
        })
    }
}

formo_plugin_api::export_plugin!("formo.info", observers = [Activity]);
