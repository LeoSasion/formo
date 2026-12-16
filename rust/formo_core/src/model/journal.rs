// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-open-document event history. A client must refresh from a known
//! revision if another host advanced the document outside this dispatcher.
use super::{fail, Result};
use formo_api::{Event, Failure, Outcome};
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

    pub fn since(&self, since: String, current: String, limit: usize) -> Result<Outcome> {
        if !(1..=MAX_EVENTS).contains(&limit) {
            return fail("limit", "Request between 1 and 64 model events.");
        }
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
        let items: Vec<_> = self
            .records
            .iter()
            .skip(start)
            .take(limit)
            .map(|r| r.event.clone())
            .collect();
        let next = items.last().expect("nonempty page").revision.clone();
        Ok(Outcome::Changes {
            items,
            more: next != current,
            next,
        })
    }
}
