// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-open-document event history. A client must refresh from a known
//! revision if another host advanced the document outside this dispatcher.
use super::{fail, Result};
use formo_api::{Action, Changes, Event, EventAction, EventFilter, EventTopic, Failure, Outcome};
use std::collections::VecDeque;

const MAX_EVENTS: usize = 64;
const MAX_REFERENCES: usize = 16_384;

#[derive(Default)]
pub(super) struct Journal {
    records: VecDeque<Record>,
    references: usize,
}

struct Record {
    base: String,
    event: Event,
    references: usize,
}

impl super::Patch {
    /// Evaluate the final write set once. A definition with thousands of
    /// occurrences still contributes just one hint per topic.
    pub(super) fn topics(&self, changes: &Changes, topology: bool) -> Vec<EventTopic> {
        use EventTopic::*;
        let new_geometry = self.created.iter().any(|c| c.mesh.is_some());
        let geometry = new_geometry || !self.geometry.is_empty() || !self.definitions.is_empty();
        let mut definitions = !self.definitions.is_empty()
            || !self.forks.is_empty()
            || self
                .created
                .iter()
                .any(|c| c.object.prototype_id.as_ref() == Some(&c.object.id));
        let mut placements = !self.created.is_empty() || !self.forks.links.is_empty();
        let mut materials = !self.materials.is_empty()
            || !self.colors.is_empty()
            || self.created.iter().any(|c| c.object.material.is_some());
        let mut layers = !self.layers.is_empty()
            || !self.layer_changes.is_empty()
            || self.active_layer.is_some()
            || self.created.iter().any(|c| c.object.layer.is_some());
        for e in &self.edited {
            let (a, b) = (&e.before, &e.after);
            let role = a.prototype_id != b.prototype_id;
            definitions |= role;
            placements |= role
                || a.translation != b.translation
                || a.frame != b.frame
                || a.rotation_z != b.rotation_z
                || a.mirrored != b.mirrored
                || a.hidden != b.hidden
                || a.locked != b.locked;
            materials |= e.repaint || a.material != b.material;
            layers |= a.layer != b.layer;
        }
        [
            (
                Objects,
                !changes.created.is_empty() || !changes.updated.is_empty(),
            ),
            (Geometry, geometry),
            (Topology, new_geometry || topology),
            (Definitions, definitions),
            (Placements, placements),
            (Materials, materials),
            (Layers, layers),
            (DocumentData, !changes.document_data.is_empty()),
            (Resources, !changes.resource_libraries.is_empty()),
        ]
        .into_iter()
        .filter_map(|(topic, changed)| changed.then_some(topic))
        .collect()
    }
}

struct Selection<'a> {
    filter: &'a EventFilter,
    ids: std::collections::HashSet<&'a str>,
}

impl<'a> Selection<'a> {
    fn new(filter: &'a EventFilter) -> Result<Self> {
        fn distinct<T: PartialEq>(values: &[T], max: usize) -> bool {
            values.len() <= max
                && values
                    .iter()
                    .enumerate()
                    .all(|(i, v)| !values[..i].contains(v))
        }
        if filter.ids.len() > 256 {
            return fail("limit", "Select at most 256 object IDs for model events.");
        }
        let ids: std::collections::HashSet<_> = filter.ids.iter().map(String::as_str).collect();
        if ids.len() != filter.ids.len()
            || ids.iter().any(|id| {
                id.trim().is_empty() || id.len() > 256 || id.chars().any(char::is_control)
            })
            || !distinct(&filter.actions, 3)
            || !distinct(&filter.topics, 9)
            || !distinct(&filter.origins, 2)
        {
            return fail(
                "invalid_filter",
                "Use distinct event topics, actions, origins and valid top-level IDs.",
            );
        }
        Ok(Self { filter, ids })
    }

    fn matches(&self, event: &Event) -> bool {
        let action = match event.action {
            Action::Apply => EventAction::Apply,
            Action::Undo => EventAction::Undo,
            Action::Redo => EventAction::Redo,
            _ => return false,
        };
        let f = self.filter;
        let c = &event.changes;
        (f.actions.is_empty() || f.actions.contains(&action))
            && (f.origins.is_empty() || f.origins.contains(&event.origin))
            && (f.topics.is_empty() || f.topics.iter().any(|t| c.topics.contains(t)))
            && (self.ids.is_empty()
                || c.created
                    .iter()
                    .chain(&c.updated)
                    .chain(&c.removed)
                    .any(|id| self.ids.contains(id.as_str())))
    }
}

impl Journal {
    pub fn record(&mut self, base: String, event: Event) {
        if self
            .records
            .back()
            .is_some_and(|last| last.event.revision != base)
        {
            self.records.clear();
            self.references = 0;
        }
        let c = &event.changes;
        let references = c.created.len()
            + c.updated.len()
            + c.removed.len()
            + c.materials_added.len()
            + c.materials_removed.len()
            + c.materials_updated.len()
            + c.layers_added.len()
            + c.layers_removed.len()
            + c.layers_updated.len()
            + c.document_data.len()
            + c.resource_libraries.len()
            + usize::from(c.active_layer.is_some()) * 2;
        self.references += references;
        self.records.push_back(Record {
            base,
            event,
            references,
        });
        // Drop only complete transactions, including the newest one if a
        // single very large edit exceeds the retention budget.
        while self.records.len() > MAX_EVENTS || self.references > MAX_REFERENCES {
            let removed = self.records.pop_front().expect("journal over budget");
            self.references -= removed.references;
        }
    }

    pub fn since(
        &self,
        since: String,
        current: String,
        limit: usize,
        filter: Option<&EventFilter>,
    ) -> Result<Outcome> {
        if !(1..=MAX_EVENTS).contains(&limit) {
            return fail("limit", "Request between 1 and 64 model events.");
        }
        let selection = filter.map(Selection::new).transpose()?;
        if since == current {
            return Ok(Outcome::Changes {
                items: Vec::new(),
                next: current,
                more: false,
            });
        }
        let refresh = || {
            Failure::new(
                "resync_required",
                "No continuous event history for that revision. Refresh the current document.",
            )
        };
        if self
            .records
            .back()
            .is_none_or(|last| last.event.revision != current)
        {
            return Err(refresh());
        }
        let start = self
            .records
            .iter()
            .position(|r| r.base == since)
            .ok_or_else(refresh)?;
        // The limit applies to inspected transactions, never just matches.
        // A quiet subscription consumes bounded work without losing its place.
        let end = (start + limit).min(self.records.len());
        let next = self.records[end - 1].event.revision.clone();
        let items = self
            .records
            .range(start..end)
            .filter(|r| selection.as_ref().is_none_or(|s| s.matches(&r.event)))
            .map(|r| r.event.clone())
            .collect();
        Ok(Outcome::Changes {
            items,
            more: next != current,
            next,
        })
    }
}
