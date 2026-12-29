// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-open-document event history. A client must refresh from a known
//! revision if another host advanced the document outside this dispatcher.
use super::{fail, Result};
use formo_api::{Action, Changes, Event, EventAction, EventFilter, EventTopic, Failure, Outcome};
use std::collections::VecDeque;

use formo_api::{MAX_EVENT_DEFINITIONS, MAX_EVENT_REFERENCES};
const MAX_EVENTS: usize = 64;

#[cfg(test)]
mod parent_changes;

#[derive(Default)]
pub(super) struct Journal {
    records: VecDeque<Record>,
    // Independent of event-page eviction. A large transaction may exceed
    // the replay budget immediately, yet its publisher can still retry.
    operations: VecDeque<(String, String)>,
    references: usize,
    definitions: usize,
}

struct Record {
    base: String,
    event: Event,
    references: usize,
}

impl super::Patch {
    /// Only read the verified write set. The assembly planner has already
    /// deduplicated all its leaf sources, before native host re-keying.
    pub(super) fn definition_changes<'a>(
        &'a self,
        nested: &'a std::collections::HashSet<String>,
    ) -> Vec<formo_api::DefinitionChange> {
        use formo_api::DefinitionChange;
        let mut keys = std::collections::BTreeMap::new();
        let mut mark = |id: &'a str, geometry: bool, membership: bool, placement: bool| {
            let flags = keys.entry(id).or_insert_with(|| DefinitionChange {
                prototype_id: id.to_owned(),
                geometry: false,
                membership: false,
                placement: false,
            });
            flags.geometry |= geometry;
            flags.membership |= membership;
            flags.placement |= placement;
        };
        if let Some(rename) = &self.resource_rename {
            for id in &rename.definitions {
                mark(id, true, false, false);
            }
            for id in &rename.placements {
                mark(id, false, false, true);
            }
        }
        if let Some(property) = &self.member_property {
            for id in &property.definitions {
                mark(id, false, false, true);
            }
        }
        for id in &self.scene_visibility.definitions {
            mark(id, false, false, true);
        }
        for c in &self.created {
            if let Some(id) = &c.object.prototype_id {
                mark(id, c.mesh.is_some(), true, false);
            }
        }
        if let Some(removal) = &self.removal {
            for (owner, geometry) in &removal.definitions {
                mark(owner, *geometry, true, false);
            }
        }
        if let Some(members) = &self.member_edit {
            for owner in &members.affected_definitions {
                mark(
                    owner,
                    false,
                    members.reviewed_children > 0,
                    !members.poses.is_empty(),
                );
            }
        }
        if let Some(plan) = &self.replacement {
            for owner in plan.affected_definitions() {
                mark(owner, false, true, false);
            }
        }
        if let Some(plan) = &self.relocation {
            for owner in plan.affected_definitions() {
                mark(owner, false, true, false);
            }
        }
        for plan in self.regroups() {
            for owner in plan.affected_definitions() {
                mark(owner, false, true, false);
            }
        }
        for owner in nested {
            mark(owner, false, true, false);
        }
        for fork in self.member_forks.values() {
            if let Some(owner) = &fork.visible {
                mark(owner, false, true, false);
            }
        }
        if self
            .family
            .as_ref()
            .is_none_or(|link| link.visible.is_some())
        {
            for owner in self.definitions.keys() {
                mark(owner, true, false, false);
            }
        }
        for (before, after) in self.forks.links.values() {
            mark(before, false, true, false);
            mark(after, false, true, false);
        }
        for owner in &self.forks.private {
            mark(owner, false, true, false);
        }
        for edit in &self.edited {
            let (a, b) = (&edit.before, &edit.after);
            if a.prototype_id != b.prototype_id {
                if let Some(old) = &a.prototype_id {
                    mark(old, false, true, false);
                }
                if let Some(new) = &b.prototype_id {
                    // A group can be edited, then promoted in the same batch.
                    mark(new, self.geometry.contains_key(new), true, false);
                }
            } else if let Some(id) = &b.prototype_id {
                // Definition edits also include unchanged peers in updated.
                if edit.repaint || a != b {
                    mark(id, false, false, true);
                }
            }
        }
        keys.into_values().collect()
    }

    /// Evaluate the final write set once. A definition with thousands of
    /// occurrences still contributes just one hint per topic.
    pub(super) fn topics(&self, changes: &Changes, topology: bool) -> Vec<EventTopic> {
        use EventTopic::*;
        let unique_member = self.container_fork.is_some()
            || self.member_property.as_ref().is_some_and(|p| p.unique_id().is_some());
        let new_geometry = self.member_edit.is_some()
            || self.piece_swap.is_some()
            || super::hierarchy::walk(&self.created).any(|row| row.mesh.is_some())
            || self.removal.as_ref().is_some_and(|r| r.geometry);
        let geometry = new_geometry
            || self.replacement.is_some()
            || self.replaced_group.is_some()
            || !self.geometry.is_empty() && !unique_member
            || !self.definitions.is_empty()
            || changes.parent_changes().any(|p| !p.joined.is_empty());
        let definitions = changes
            .definitions
            .iter()
            .any(|d| d.geometry || d.membership)
            || unique_member
            || self
                .member_edit
                .as_ref()
                .is_some_and(|edit| edit.component_id().is_some());
        use super::document::MemberValue;
        let property = self.member_property.as_ref().and_then(|p| p.values.values().next());
        let mut placements = unique_member
            || matches!(property, Some(MemberValue::Locked(_)))
            || !self.scene_visibility.roots.is_empty()
            || self.member_frame.is_some()
            || !self.created.is_empty()
            || self.joined.is_some()
            || self.removal.is_some()
            || self.member_edit.is_some()
            || self.piece_swap.is_some()
            || self.regroup.is_some()
            || !changes.reparentings.is_empty()
            || self.relocation.is_some()
            || self.replacement.is_some()
            || !self.forks.links.is_empty();
        let mut materials = matches!(property, Some(MemberValue::Paint(_)))
            || self.replacement.is_some()
            || self.attribute_topics.materials
            || !self.materials.is_empty()
            || !changes.materials_removed.is_empty()
            || !self.texture_changes.is_empty()
            || !self.colors.is_empty()
            || self.created.iter().any(|c| c.object.material.is_some());
        let mut layers = matches!(property, Some(MemberValue::Layer(_)))
            || self.replacement.is_some()
            || self.attribute_topics.layers
            || !self.layers.is_empty()
            || !self.layer_changes.is_empty()
            || !changes.layers_removed.is_empty()
            || self.active_layer.is_some()
            || self.created.iter().any(|c| c.object.layer.is_some());
        for e in &self.edited {
            let (a, b) = (&e.before, &e.after);
            let role = a.prototype_id != b.prototype_id;
            placements |= role
                || a.translation != b.translation
                || a.instance_scale != b.instance_scale
                || a.scale_factors != b.scale_factors
                || a.drawing_axes != b.drawing_axes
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
                !changes.created.is_empty()
                    || !changes.updated.is_empty()
                    || !changes.removed.is_empty(),
            ),
            (Geometry, geometry),
            (Topology, new_geometry || topology),
            (Definitions, definitions),
            (Placements, placements),
            (Materials, materials),
            (
                Layers,
                layers
                    || changes.layer_folders_changed
                    || changes.layer_print_changed
                    || changes.layer_template_changed
                    || changes.patterns_changed
                    || changes.line_types_changed,
            ),
            (
                DocumentData,
                changes.guides_changed
                    || changes.layer_folders_changed
                    || changes.layer_print_changed
                    || changes.layer_template_changed
                    || changes.sections_changed
                    || changes.patterns_changed
                    || changes.line_types_changed
                    || changes.scenes_changed
                    || changes.site_changed
                    || changes.reference_images_changed
                    || changes.labels_changed
                    || changes.north_deg.is_some()
                    || !changes.document_data.is_empty(),
            ),
            (Resources, !changes.resource_libraries.is_empty()),
            (
                Dimensions,
                !self.dimensions.is_empty()
                    || self.dimension_edit.is_some()
                    || self.has_dimension_rows && layers
                    || self.has_anchors && (geometry || placements || layers),
            ),
        ]
        .into_iter()
        .filter_map(|(topic, changed)| changed.then_some(topic))
        .collect()
    }
}

use std::collections::HashSet;

struct Dependencies<'a> {
    roots: HashSet<&'a str>,
    definitions: HashSet<&'a str>,
    materials: HashSet<&'a str>,
    layers: HashSet<&'a str>,
    document_data: HashSet<&'a str>,
    resource_libraries: HashSet<&'a str>,
    active_layer: bool,
}

fn touches(ids: &HashSet<&str>, rows: &[&[String]]) -> bool {
    !ids.is_empty()
        && rows
            .iter()
            .any(|row| row.iter().any(|id| ids.contains(id.as_str())))
}

impl Dependencies<'_> {
    fn matches(&self, c: &Changes) -> bool {
        touches(&self.roots, &[&c.created, &c.updated, &c.removed])
            || (!self.definitions.is_empty()
                && c.definitions.iter().any(|d| {
                    (d.geometry || d.membership)
                        && self.definitions.contains(d.prototype_id.as_str())
                }))
            || touches(
                &self.materials,
                &[
                    &c.materials_added,
                    &c.materials_updated,
                    &c.materials_removed,
                ],
            )
            || touches(
                &self.layers,
                &[&c.layers_added, &c.layers_updated, &c.layers_removed],
            )
            || (self.active_layer && c.active_layer.is_some())
            || touches(&self.document_data, &[&c.document_data])
            || touches(&self.resource_libraries, &[&c.resource_libraries])
    }
}

struct Selection<'a> {
    filter: &'a EventFilter,
    ids: HashSet<&'a str>,
    definitions: HashSet<&'a str>,
    affected: Option<Dependencies<'a>>,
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
        fn keys(values: &[String], max_bytes: usize) -> Result<HashSet<&str>> {
            if values.len() > 256 {
                return fail("limit", "Select at most 256 IDs per event filter field.");
            }
            let seen: HashSet<_> = values.iter().map(String::as_str).collect();
            if seen.len() != values.len()
                || seen.iter().any(|id| {
                    id.trim().is_empty() || id.len() > max_bytes || id.chars().any(char::is_control)
                })
            {
                return fail(
                    "invalid_filter",
                    "Use distinct valid resource names or IDs.",
                );
            }
            Ok(seen)
        }
        fn owners(values: &[String]) -> Result<HashSet<&str>> {
            let ids = keys(values, 256)?;
            if ids.iter().any(|name| !formo_api::valid_plugin_name(name)) {
                return fail("invalid_filter", "Supply exact plugin namespaces.");
            }
            Ok(ids)
        }
        let ids = keys(&filter.ids, 256)?;
        let definitions = keys(&filter.definitions, 256)?;
        let affected = if let Some(d) = &filter.affected {
            if d == &formo_api::EventDependencies::default() {
                return fail("invalid_filter", "Supply at least one dependency key.");
            }
            Some(Dependencies {
                roots: keys(&d.roots, 256)?,
                definitions: keys(&d.definitions, 256)?,
                materials: keys(&d.materials, 1024)?,
                layers: keys(&d.layers, 1024)?,
                document_data: owners(&d.document_data)?,
                resource_libraries: owners(&d.resource_libraries)?,
                active_layer: d.active_layer,
            })
        } else {
            None
        };
        if !distinct(&filter.actions, 3)
            || !distinct(&filter.topics, 10)
            || !distinct(&filter.origins, 2)
            || !distinct(&filter.entries, 5)
            || !distinct(&filter.plugin_commands, 64)
            || !filter
                .plugin_commands
                .iter()
                .all(|name| formo_api::valid_plugin_command(name))
        {
            return fail(
                "invalid_filter",
                "Use distinct event topics, actions, origins, entries and qualified plugin commands.",
            );
        }
        Ok(Self {
            filter,
            ids,
            definitions,
            affected,
        })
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
            && (f.entries.is_empty() || f.entries.contains(&event.source.entry))
            && (f.plugin_commands.is_empty()
                || event
                    .source
                    .plugin_command
                    .as_ref()
                    .is_some_and(|name| f.plugin_commands.contains(name)))
            && (f.topics.is_empty() || f.topics.iter().any(|t| c.topics.contains(t)))
            && (self.definitions.is_empty()
                || c.definitions
                    .iter()
                    .any(|d| self.definitions.contains(d.prototype_id.as_str())))
            && (self.ids.is_empty() || touches(&self.ids, &[&c.created, &c.updated, &c.removed]))
            && self.affected.as_ref().is_none_or(|watch| watch.matches(c))
    }
}

impl Journal {
    pub fn operation_revision(&self, id: &str) -> Option<&str> {
        self.operations
            .iter()
            .rev()
            .find(|(key, _)| key == id)
            .map(|(_, revision)| revision.as_str())
    }

    pub fn record(&mut self, base: String, event: Event, operation_id: Option<String>) {
        if let Some(id) = operation_id {
            if self.operations.len() == MAX_EVENTS {
                self.operations.pop_front();
            }
            self.operations.push_back((id, event.revision.clone()));
        }
        if self
            .records
            .back()
            .is_some_and(|last| last.event.revision != base)
        {
            self.records.clear();
            self.references = 0;
            self.definitions = 0;
        }
        let references = event.changes.reference_count();
        self.references += references;
        self.definitions += event.changes.definitions.len();
        self.records.push_back(Record {
            base,
            event,
            references,
        });
        // Drop only complete transactions, including the newest one if a
        // single very large edit exceeds the retention budget.
        while self.records.len() > MAX_EVENTS
            || self.references > MAX_EVENT_REFERENCES
            || self.definitions > MAX_EVENT_DEFINITIONS
        {
            let removed = self.records.pop_front().expect("journal over budget");
            self.references -= removed.references;
            self.definitions -= removed.event.changes.definitions.len();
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
