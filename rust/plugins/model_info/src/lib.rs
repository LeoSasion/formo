// SPDX-License-Identifier: GPL-3.0-or-later
//! Summarize one subscribed page without reading the model or retaining IDs.
use formo_plugin_api::{
    lifecycle::{DocumentEvent, DocumentObserver, Phase},
    observer::{EventPage, Observer},
    view::{Topic, ViewEvent, ViewObserver},
    viewport::Projection,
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
    const MULTIPLE_PARENT_CHANGES: bool = true;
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
            net += changes.top_level_delta();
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

/// Deliberately summarize only the explicitly subscribed fields.
pub struct Monitor;

#[derive(Serialize, JsonSchema)]
pub struct ViewSummary {
    pub topics: Vec<Topic>,
    pub selected: Option<usize>,
    pub tool: Option<String>,
    pub projection: Option<Projection>,
    pub inside: Option<bool>,
    pub scene_selected: Option<bool>,
    pub grid: Option<bool>,
}

impl ViewObserver for Monitor {
    type Output = ViewSummary;
    const NAME: &'static str = "view";
    const DESCRIPTION: &'static str = "Summarize changes to selected live workbench topics.";

    fn observe(event: ViewEvent) -> Result<Self::Output, Failure> {
        let now = event.current;
        Ok(ViewSummary {
            topics: event.changed,
            selected: now.selection.map(|s| s.count),
            tool: now.tool.map(|t| t.plugin.unwrap_or(t.label)),
            projection: now.camera.map(|c| c.kind),
            inside: now.pointer.map(|p| p.point.is_some()),
            scene_selected: now.scene.map(|s| s.active.is_some()),
            grid: now.environment.map(|e| e.grid),
        })
    }
}

/// A detached binding cannot inspect its successor or write to any model.
pub struct Lifetime;

#[derive(Serialize, JsonSchema)]
pub struct BindingState {
    pub phase: Phase,
    pub active: bool,
}

impl DocumentObserver for Lifetime {
    type Output = BindingState;
    const NAME: &'static str = "document";
    const DESCRIPTION: &'static str =
        "Track attachment and termination of the authorized document binding.";
    fn observe(event: DocumentEvent) -> Result<Self::Output, Failure> {
        Ok(BindingState {
            phase: event.phase,
            active: event.phase == Phase::Attached,
        })
    }
}

formo_plugin_api::export_plugin!(
    "formo.info",
    observers = [Activity],
    views = [Monitor],
    documents = [Lifetime]
);

#[test]
fn activity_declares_multiple_parent_support() {
    use formo_plugin_api::observer::EventQuery;
    assert_eq!(
        Activity::spec().input_schema,
        EventQuery::schema_with_reparentings()
    );
}
