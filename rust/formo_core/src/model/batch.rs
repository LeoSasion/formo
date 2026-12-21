// SPDX-License-Identifier: GPL-3.0-or-later
mod assembly;
mod definition;
pub(super) mod dependencies;
mod edits;
mod member;
mod records;
mod spatial;
mod summary;
mod topology;

use super::geometry::{placed, point, Extent, Orientation, Point};
use super::placements::Positions;
use super::{fail, Creation, Edit, Host, Mesh, Patch, Result};
use formo_api::{
    ActiveLayerChange, BoundsFilter, BoundsRelation, Failure, Layer, Material, Measurement, Object,
    ObjectEdit, ObjectFilter, OriginFilter, Outcome, Step, Target, DEFAULT_LAYER, MAX_CREATED,
    MAX_PAGE,
};
use std::cell::RefCell;
use std::collections::HashMap;
use uuid::Uuid;

const GEOMETRY_LIMIT: &str =
    "Use at most 8192 cylinder segments, profile corners and mesh or wire items per batch.";
const DEFAULT_LAYER_REQUIRED: &str = "The default layer of the mesh must be visible and unlocked.";

enum GeometryEdit {
    Fill,
    Extrude { height: f64, reverse: bool },
    Height(f64),
    Resize(Vec<f64>, Vec<f64>, f64),
    Scale(Point, Point),
    Topology(Option<formo_api::MeshHandle>, formo_api::TopologyEdit),
}

/// Borrowed filter inputs. Fields outside the filter may be absent.
pub(super) struct Candidate<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub layer: Option<&'a str>,
    pub material: Option<&'a str>,
    pub editable: bool,
    pub hidden: bool,
    pub locked: bool,
    pub origin: Option<Point>,
    pub child_count: usize,
    pub orientation: Orientation,
    pub prototype_id: Option<&'a str>,
    pub complete: Option<&'a Object>,
}

impl<'a> From<&'a Object> for Candidate<'a> {
    fn from(o: &'a Object) -> Self {
        Self {
            id: &o.id,
            name: &o.name,
            layer: o.layer.as_deref(),
            material: o.material.as_deref(),
            editable: o.editable,
            hidden: o.hidden,
            locked: o.locked,
            origin: o.translation,
            child_count: o.child_count,
            orientation: o.into(),
            prototype_id: o.prototype_id.as_deref(),
            complete: Some(o),
        }
    }
}

/// Match the precision used by placement and FM import. Reject inverted
/// bounds before rounding, including those that would collapse to one point.
fn origin_bounds(filter: OriginFilter, scale: f64) -> Result<(Point, Point)> {
    let (min, max) = match filter {
        OriginFilter::At(p) => (p, p),
        OriginFilter::Within { min, max } => (min, max),
    };
    world_bounds(
        min,
        max,
        scale,
        "Each origin minimum must be at most its maximum.",
    )
}

fn world_bounds(min: Point, max: Point, scale: f64, message: &str) -> Result<(Point, Point)> {
    if (0..3).any(|i| min[i] > max[i]) {
        return fail("invalid_filter", message);
    }
    Ok((
        point(min.map(|x| x * scale))?,
        point(max.map(|x| x * scale))?,
    ))
}

/// Reuse the exact placement calculation used by Measure, including
/// geometry staged earlier in this recipe and the current component owner.
fn matches_bounds([low, high]: [Point; 2], filter: BoundsFilter) -> bool {
    let BoundsFilter { min, max, relation } = filter;
    (0..3).all(|i| match relation {
        BoundsRelation::Intersects => low[i] <= max[i] && high[i] >= min[i],
        BoundsRelation::Inside => low[i] >= min[i] && high[i] <= max[i],
        BoundsRelation::Contains => low[i] <= min[i] && high[i] >= max[i],
    })
}

pub(super) fn check_count(count: usize, budget: usize) -> Result<usize> {
    if count > budget {
        return fail("limit", "Search at most 65536 group records per recipe.");
    }
    Ok(count)
}

#[derive(Clone, Copy)]
enum Slot {
    Creation(usize),
    Edit(usize),
}

/// Only touched records live in the overlay. Creation order is preserved
/// through pagination, file export, rollback and history replay.
pub(super) struct Batch<'a, H> {
    host: &'a H,
    control: &'a super::RequestControl,
    scale: f64,
    unit: formo_api::Unit,
    dry_run: bool,
    aliases: HashMap<String, String>,
    member_meshes: HashMap<String, Mesh>,
    nested_created: usize,
    nested_sources: std::collections::HashSet<String>,
    patch: Patch,
    slots: Option<HashMap<String, Slot>>,
    // Mutable only to memoize reads during a borrowed document scan.
    measurements: RefCell<HashMap<String, Extent>>,
    data: super::data::Budget,
    page_budget: usize,
    dimension_bytes: usize,
    ray_budget: usize,
    surface_hits_left: usize,
    classification_work: usize,
    snap_points_left: usize,
    snap_edges_left: usize,
    topology_left: usize,
    attribute_bytes: usize,
    adjacency_left: usize,
    sections: super::topology::SectionBudget,
    intersections: super::topology::IntersectionBudget,
    scan_budget: usize,
    tree_budget: std::cell::Cell<usize>,
    dependency_budget: dependencies::Budget,
    edit_budget: usize,
    summary_budget: usize,
    next_image: Option<Box<(String, summary::Assembly)>>,
    fork_budget: usize,
    segments_left: u32,
    exported: bool,
    analysis: super::analysis::Cache,
}

pub(super) fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 256 && !id.starts_with("preview:")
}

pub(super) fn name(value: String) -> Result<String> {
    if value.trim().is_empty() || value.chars().count() > 120 || value.chars().any(char::is_control)
    {
        return fail(
            "name",
            "Use a nonempty name of at most 120 printable characters.",
        );
    }
    Ok(value)
}

pub(super) fn layer_label(name: &str) -> Option<String> {
    (name != DEFAULT_LAYER).then(|| name.to_owned())
}

fn merge_page<T>(
    offset: usize,
    limit: usize,
    (total, mut items): (usize, Vec<T>),
    added: usize,
    records: impl Iterator<Item = T>,
) -> (usize, Vec<T>) {
    items.extend(
        records
            .skip(offset.saturating_sub(total))
            .take(limit - items.len()),
    );
    (total + added, items)
}

impl Creation {
    // Single-item operations return a snapshot of the object at this step.
    // A range only needs the IDs already stored in the patch.
    fn outcome(&self) -> Outcome {
        Outcome::Object {
            object: self.object.clone(),
        }
    }
}

impl<'a, H: Host> Batch<'a, H> {
    pub fn new(
        host: &'a H,
        unit: formo_api::Unit,
        dry_run: bool,
        control: &'a super::RequestControl,
    ) -> Self {
        Self {
            host,
            control,
            unit,
            scale: unit.metres(),
            dry_run,
            aliases: HashMap::new(),
            member_meshes: HashMap::new(),
            nested_created: 0,
            nested_sources: Default::default(),
            patch: Patch {
                has_anchors: host.context().has_dimensions,
                has_dimension_rows: host.dimension_count().is_some_and(|n| n > 0),
                ..Patch::default()
            },
            slots: None,
            measurements: RefCell::default(),
            data: Default::default(),
            page_budget: 1024,
            dimension_bytes: super::dimensions::QUERY_BYTES,
            ray_budget: formo_api::MAX_RAYS,
            surface_hits_left: formo_api::MAX_SURFACE_HITS,
            classification_work: 4_194_304,
            snap_points_left: formo_api::MAX_SNAP_POINTS,
            snap_edges_left: formo_api::MAX_SNAP_EDGES,
            topology_left: 131_072,
            adjacency_left: 8192,
            sections: Default::default(),
            intersections: Default::default(),
            scan_budget: 65536,
            tree_budget: std::cell::Cell::new(65536),
            dependency_budget: Default::default(),
            attribute_bytes: super::attributes::BUDGET,
            edit_budget: formo_api::MAX_OBJECT_EDITS,
            summary_budget: formo_api::MAX_OBJECT_EDITS,
            next_image: None,
            fork_budget: 131_072,
            segments_left: 8192,
            exported: false,
            analysis: Default::default(),
        }
    }

    pub fn finish(self) -> (Patch, std::collections::HashSet<String>) {
        (self.patch, self.nested_sources)
    }

    fn id(&self, target: Target) -> Result<String> {
        match target {
            Target::Member { .. } => {
                fail("read_only", "This operation requires a top-level object.")
            }
            Target::Id { id } if valid_id(&id) => Ok(id),
            Target::Id { .. } => fail("id", "Use an object ID from the current document."),
            Target::Ref { alias } => self.aliases.get(&alias).cloned().ok_or_else(|| {
                Failure::new(
                    "unknown_ref",
                    "Reference must name an earlier creation or unique lookup in this recipe.",
                )
            }),
        }
    }

    /// Retain only touched IDs and vector positions. Both vectors are
    /// append-only while a recipe is being planned.
    fn index_batch(&mut self, count: usize) {
        if count < 32 || self.slots.is_some() {
            return;
        }
        let mut slots =
            HashMap::with_capacity(self.patch.created.len() + self.patch.edited.len() + count);
        for (idx, row) in self.patch.created.iter().enumerate() {
            slots.insert(row.object.id.clone(), Slot::Creation(idx));
        }
        for (idx, row) in self.patch.edited.iter().enumerate() {
            slots.insert(row.after.id.clone(), Slot::Edit(idx));
        }
        self.slots = Some(slots);
    }

    fn slot(&self, id: &str) -> Option<Slot> {
        if let Some(slots) = &self.slots {
            return slots.get(id).copied();
        }
        self.patch
            .created
            .iter()
            .position(|c| c.object.id == id)
            .map(Slot::Creation)
            .or_else(|| {
                self.patch
                    .edited
                    .iter()
                    .position(|e| e.after.id == id)
                    .map(Slot::Edit)
            })
    }

    fn creation(&self, id: &str) -> Option<&Creation> {
        if let Some(slots) = &self.slots {
            return match slots.get(id) {
                Some(Slot::Creation(i)) => Some(&self.patch.created[*i]),
                _ => None,
            };
        }
        self.patch.created.iter().find(|c| c.object.id == id)
    }

    fn edited(&self, id: &str) -> Option<&Object> {
        if let Some(slots) = &self.slots {
            return match slots.get(id) {
                Some(Slot::Edit(i)) => Some(&self.patch.edited[*i].after),
                _ => None,
            };
        }
        self.patch
            .edited
            .iter()
            .find(|e| e.after.id == id)
            .map(|e| &e.after)
    }

    fn read(&self, target: Target) -> Result<Object> {
        self.by_id(&self.id(target)?)
    }

    // A host record carries intrinsic object restrictions. Apply the
    // current layer separately, including changes earlier in this recipe.
    fn can_edit_layer(&self, layer: Option<&str>) -> bool {
        let key = layer.unwrap_or(DEFAULT_LAYER);
        if let Some(change) = self.patch.layer_changes.get(key) {
            return change.after.writable();
        }
        !self.host.context().blocked_layers.contains(key)
    }

    fn require_default_layer(&self) -> Result<()> {
        if self.can_edit_layer(None) {
            Ok(())
        } else {
            fail("layer", DEFAULT_LAYER_REQUIRED)
        }
    }

    fn allowed(&self, item: &Candidate<'_>) -> bool {
        item.editable && !item.hidden && !item.locked && self.can_edit_layer(item.layer)
    }

    fn effective_object(&self, mut item: Object) -> Object {
        item.editable = self.allowed(&(&item).into());
        item
    }

    fn by_id(&self, id: &str) -> Result<Object> {
        self.raw_object(id).map(|item| self.effective_object(item))
    }

    fn raw_object(&self, id: &str) -> Result<Object> {
        match self.slot(id) {
            Some(Slot::Creation(i)) => return Ok(self.patch.created[i].object.clone()),
            Some(Slot::Edit(i)) => return Ok(self.patch.edited[i].after.clone()),
            None => {}
        }
        let mut record = self
            .host
            .object(id)?
            .ok_or_else(|| Failure::new("not_found", "No such top-level group."))?;
        if let Some((_, owner)) = self.patch.forks.links.get(id) {
            record.prototype_id = Some(owner.clone());
        }
        Ok(record)
    }

    fn writable(&self, target: Target) -> Result<Object> {
        Self::ensure_writable(self.read(target)?)
    }

    fn ensure_writable(object: Object) -> Result<Object> {
        if !object.editable {
            return fail(
                "locked",
                "The group or its layer is hidden, locked or protected.",
            );
        }
        Ok(object)
    }

    /// The patch owns the new state. Only a single-item reply needs a
    /// separate copy at this step, like creation of an individual group.
    fn update(&mut self, before: Object, after: Object, repaint: bool) -> &Object {
        let target = match self.slot(&after.id) {
            Some(Slot::Creation(i)) => &mut self.patch.created[i].object,
            Some(Slot::Edit(i)) => {
                let edit = &mut self.patch.edited[i];
                edit.repaint |= repaint;
                &mut edit.after
            }
            None => {
                let index = self.patch.edited.len();
                if let Some(slots) = &mut self.slots {
                    slots.insert(after.id.clone(), Slot::Edit(index));
                }
                self.patch.edited.push(Edit {
                    before,
                    after,
                    repaint,
                });
                return &self.patch.edited[index].after;
            }
        };
        *target = after;
        target
    }

    fn bind(&mut self, alias: String, id: &str) -> Result<()> {
        if self.aliases.insert(name(alias)?, id.to_owned()).is_some() {
            return fail(
                "duplicate_ref",
                "Each alias must be unique within the recipe.",
            );
        }
        Ok(())
    }

    /// Apply the overlay once per logical scan. Filtered edits and query
    /// pages share all predicates, placements, aliases and scan accounting.
    fn matching(
        &mut self,
        filter: &ObjectFilter,
        page_size: usize,
        mut accept: impl FnMut(&Self, Candidate<'_>, usize) -> Result<()>,
    ) -> Result<usize> {
        let prototype = filter
            .instances_of
            .clone()
            .map(|target| self.component(target))
            .transpose()?;
        let bounds = filter
            .origin
            .map(|origin| origin_bounds(origin, self.scale))
            .transpose()?;
        let extents = if let Some(&filter) = filter.bounds.as_deref() {
            let (min, max) = world_bounds(
                filter.min,
                filter.max,
                self.scale,
                "Each bounds minimum must be at most its maximum.",
            )?;
            self.index_batch(self.patch.created.len());
            Some(BoundsFilter { min, max, ..filter })
        } else {
            None
        };
        if prototype.is_none()
            && bounds.is_none()
            && extents.is_none()
            && filter.name.is_none()
            && filter.layer.is_none()
            && filter.material.is_none()
            && filter.editable.is_none()
            && filter.hidden.is_none()
            && filter.locked.is_none()
        {
            return fail(
                "invalid_filter",
                "Provide a search condition. A unique alias requires offset zero.",
            );
        }
        let edited: HashMap<_, _> = self
            .patch
            .edited
            .iter()
            .map(|e| (e.after.id.as_str(), &e.after))
            .collect();
        let mut total = 0;
        let mut visit = |row: Candidate<'_>| {
            let mut item = match edited.get(row.id) {
                Some(&after) => Candidate::from(after),
                None => row,
            };
            if let Some((_, new)) = self.patch.forks.links.get(item.id) {
                item.prototype_id = Some(new);
                item.complete = None;
            }
            if prototype
                .as_ref()
                .is_some_and(|p| item.prototype_id != p.prototype_id.as_deref())
                || filter.name.as_deref().is_some_and(|x| x != item.name)
                || filter
                    .layer
                    .as_deref()
                    .is_some_and(|x| x != item.layer.unwrap_or(DEFAULT_LAYER))
                || filter
                    .material
                    .as_deref()
                    .is_some_and(|x| Some(x) != item.material)
                || filter.editable.is_some_and(|x| x != self.allowed(&item))
                || filter.hidden.is_some_and(|x| x != item.hidden)
                || filter.locked.is_some_and(|x| x != item.locked)
                || bounds.is_some_and(|(min, max)| {
                    // Preserve origin matching for leaf placements. Assembly
                    // membership is spatially tested by its full bounds.
                    item.child_count != 0
                        || item
                            .origin
                            .is_none_or(|p| !(0..3).all(|i| (min[i]..=max[i]).contains(&p[i])))
                })
            {
                return Ok(());
            }
            if let Some(region) = extents {
                if !matches_bounds(self.measure_row(&item)?.bounds, region) {
                    return Ok(());
                }
            }
            accept(self, item, total)?;
            total += 1;
            Ok(())
        };
        let added = check_count(self.patch.created.len(), self.scan_budget)?;
        let count = self
            .host
            .scan(self.scan_budget - added, filter, page_size, &mut visit)?;
        for c in &self.patch.created {
            visit((&c.object).into())?;
        }
        self.scan_budget -= count + added;
        Ok(total)
    }

    fn find(
        &mut self,
        filter: ObjectFilter,
        alias: Option<String>,
        offset: usize,
        limit: usize,
    ) -> Result<Outcome> {
        self.page(offset, limit)?;
        if alias.is_some() && offset != 0 {
            return fail(
                "invalid_filter",
                "Provide a search condition. A unique alias requires offset zero.",
            );
        }
        let mut items = Vec::new();
        let total = self.matching(&filter, limit, |batch, item, index| {
            if index >= offset && items.len() < limit {
                items.push(match item.complete {
                    Some(record) => batch.effective_object(record.clone()),
                    None => batch.by_id(item.id)?,
                });
            }
            Ok(())
        })?;
        if let Some(alias) = alias {
            match total {
                0 => return fail("not_found", "No group matches the filter."),
                1 => self.bind(alias, &items[0].id)?,
                _ => return fail(
                    "ambiguous",
                    "Multiple groups match. Query candidates without an alias and choose an ID.",
                ),
            }
        }
        Ok(Outcome::Objects { total, items })
    }

    fn charge_copies(&mut self, m: &Measurement, count: usize) -> Result<()> {
        let cost = m.vertices.saturating_add(m.edges).saturating_add(m.faces);
        self.fork_budget = self
            .fork_budget
            .checked_sub(cost.saturating_mul(count))
            .ok_or_else(|| Failure::new("limit", "Split or copy fewer definitions per batch."))?;
        Ok(())
    }

    fn duplicate(
        &mut self,
        target: Target,
        alias: Option<String>,
        label: Option<String>,
    ) -> Result<Outcome> {
        let mut object = self.writable(target)?;
        if object.child_count != 0 || object.translation.is_none() {
            return fail(
                "not_primitive",
                "Duplicate a top-level leaf with a supported placement.",
            );
        }
        let mesh = self
            .host
            .copy_leaf_mesh(&object, self.staged_mesh(&object.id))?;
        if let Some(mesh) = &mesh {
            let local = mesh.local();
            self.charge_copies(&local, 1)?;
            self.check_mesh_labels(mesh)?;
            if let Some(attrs) = mesh.attributes() {
                let cost = super::attributes::cost(attrs, local.edges, local.faces)?;
                super::attributes::charge(&mut self.attribute_bytes, cost)?;
                self.patch
                    .attribute_topics
                    .include(super::attributes::Topics::between(None, attrs));
            }
        }
        if let Some(label) = label {
            object.name = name(label)?;
        }
        // Only a new, unassigned placement inherits the active layer.
        if object.layer.as_deref().unwrap_or(DEFAULT_LAYER) == DEFAULT_LAYER {
            object.layer = layer_label(self.active_layer());
        }
        object.id = self.new_root_id(alias)?;
        Ok(self
            .add_root(Creation {
                object,
                mesh,
                container: None,
            })
            .outcome())
    }

    fn component(&self, target: Target) -> Result<Object> {
        let object = self.read(target)?;
        if object.prototype_id.is_none() {
            return fail(
                "not_component",
                "Use a reusable component with a supported placement.",
            );
        }
        Ok(object)
    }

    /// Split a shared component by placement. Only the first placement
    /// requires a family scan. Later placements are already addressable
    /// through their definition and can detach in constant document time.
    fn make_unique(&mut self, target: Target) -> Result<Outcome> {
        let before = self.component(target)?;
        Ok(Outcome::Object {
            object: self.detach(before)?,
        })
    }

    fn detach(&mut self, before: Object) -> Result<Object> {
        if !before.editable {
            return fail("locked", "The component or its layer is protected.");
        }
        let id = &before.id;
        let owner = before.prototype_id.as_ref().expect("checked component");
        let source = self.patch.forks.sources.get(owner).unwrap_or(owner).clone();
        // A promoted group had no peers when this transaction began.
        // Splitting it can only re-key new placements. Keep its own mesh.
        let existing = self.creation(id).is_none()
            && !self
                .patch
                .edited
                .iter()
                .any(|e| e.before.id == *id && e.before.prototype_id.is_none());
        let mut peers = Vec::new();
        let existing_peers;
        if id == owner {
            self.check_embedded_source(owner)?;
            if existing {
                let filter = ObjectFilter {
                    instances_of: Some(Target::Id { id: id.clone() }),
                    ..Default::default()
                };
                let count = self.host.scan(self.scan_budget, &filter, 0, |row| {
                    let root = self
                        .patch
                        .forks
                        .links
                        .get(row.id)
                        .map(|(_, new)| new.as_str())
                        .or(row.prototype_id);
                    if row.id != id && root == Some(id) {
                        peers.push(row.id.to_owned());
                    }
                    Ok(())
                })?;
                self.scan_budget -= count;
                if !self.host.consistent_definition(&source)? {
                    return fail(
                        "definition_conflict",
                        "Shared placements disagree on the geometry source.",
                    );
                }
            }
            existing_peers = peers.len();
            // A new placement always follows all existing placements.
            for c in &self.patch.created {
                if c.object.id != *id && c.object.prototype_id.as_ref() == Some(owner) {
                    peers.push(c.object.id.clone());
                }
            }
        } else {
            peers.push(id.clone());
            existing_peers = usize::from(existing);
        }
        let copies = usize::from(existing && !self.patch.forks.private.contains(id))
            + usize::from(existing_peers == 0 && !peers.is_empty());
        if copies > 0 {
            let m = self.local(&source)?;
            self.charge_copies(&m.stats, copies)?;
        }
        if existing {
            self.patch.forks.private.insert(id.clone());
        }
        if existing && id == owner {
            // A newly staged successor is already a private copy. Only an
            // existing sibling can keep the original nested mesh attached.
            self.patch
                .forks
                .handoffs
                .push(super::hierarchy::Handoff::new(
                    id.clone(),
                    peers[..existing_peers].first().cloned(),
                ));
        }
        if let Some(root) = peers.first() {
            if let Some(current) = self.patch.definitions.get(owner).cloned() {
                // A fork shares the Rust graph but needs its own mutable table
                // when published to a workbench. Charge that transfer as well.
                if let Some(attrs) = current.attributes() {
                    let local = current.local();
                    let bytes = super::attributes::cost(attrs, local.edges, local.faces)?;
                    super::attributes::charge(&mut self.attribute_bytes, bytes)?;
                }
                self.patch.definitions.insert(root.clone(), current);
            }
            if let Some(map) = self.patch.vertex_maps.get(owner).cloned() {
                self.patch.vertex_maps.insert(root.clone(), map);
            }
            self.patch.forks.sources.insert(root.clone(), source);
            let members: std::collections::HashSet<_> = peers.iter().map(String::as_str).collect();
            for c in &mut self.patch.created {
                if members.contains(c.object.id.as_str()) {
                    c.object.prototype_id = Some(root.clone());
                }
            }
            for edit in &mut self.patch.edited {
                if members.contains(edit.after.id.as_str()) {
                    edit.after.prototype_id = Some(root.clone());
                }
            }
            for member in &peers[..existing_peers] {
                self.patch
                    .forks
                    .links
                    .entry(member.clone())
                    .and_modify(|(_, new)| new.clone_from(root))
                    .or_insert_with(|| (owner.clone(), root.clone()));
            }
        }
        let mut after = before.clone();
        after.prototype_id = Some(id.clone());
        Ok(self.update(before, after, false).clone())
    }

    fn placement_source(&self, target: Target) -> Result<Object> {
        let item = self.component(target)?;
        if !item.editable {
            return fail("locked", "The source component or its layer is protected.");
        }
        Ok(item)
    }

    fn place_instances(
        &mut self,
        target: Target,
        origins: Positions,
        names: Option<Vec<String>>,
        first_as: Option<String>,
        last_as: Option<String>,
    ) -> Result<Outcome> {
        let start = self.patch.created.len();
        let count = origins.len();
        if count == 0 || count > MAX_CREATED.saturating_sub(start + self.nested_created) {
            return fail(
                "limit",
                "Supply at least one origin and create at most 8192 groups per batch.",
            );
        }
        if names.as_ref().is_some_and(|labels| labels.len() != count) {
            return fail("names", "Supply one name per origin or omit names.");
        }
        let source = self.placement_source(target)?;
        let mut labels = names.unwrap_or_default().into_iter();
        self.patch.created.reserve(count);
        for index in 0..count {
            self.control.check()?;
            self.create(
                None,
                labels.next(),
                origins.origin(index),
                None,
                &source.name,
                Some(&source),
            )
            .map(|_| ())
            .and_then(|_| origins.check_spacing(&self.patch.created[start..], [0.; 3]))
            .map_err(|mut bad| {
                bad.item = Some(index);
                bad
            })?;
        }
        let first_id = self.patch.created[start].object.id.clone();
        let last_id = self.patch.created[start + count - 1].object.id.clone();
        if let Some(alias) = first_as {
            self.bind(alias, &first_id)?;
        }
        if let Some(alias) = last_as {
            self.bind(alias, &last_id)?;
        }
        Ok(Outcome::Placements {
            start,
            count,
            first_id,
            last_id,
            prototype_id: source.prototype_id.expect("checked component"),
        })
    }

    fn create(
        &mut self,
        alias: Option<String>,
        label: Option<String>,
        origin: Point,
        mesh: Option<Mesh>,
        default: &str,
        prototype: Option<&Object>,
    ) -> Result<&Creation> {
        let id = self.new_root_id(alias)?;
        let object = self.placement_record(id, label, origin, default, prototype)?;
        self.insert_placement(object, mesh)
    }

    fn insert_placement(&mut self, object: Object, mesh: Option<Mesh>) -> Result<&Creation> {
        let local = match (&mesh, &object.prototype_id) {
            (Some(mesh), None) => {
                // Only new geometry writes element layers. Placing another
                // occurrence does not modify its existing definition.
                self.check_mesh_labels(mesh)?;
                mesh.extent()
            }
            (None, Some(owner)) => self.local(owner)?,
            _ => return fail("document", "A placement must have one definition."),
        };
        placed(
            local,
            object.translation.expect("new placement"),
            (&object).into(),
        )?;
        Ok(self.add_root(Creation {
            object,
            mesh,
            container: None,
        }))
    }

    fn new_root_id(&mut self, alias: Option<String>) -> Result<String> {
        if self.patch.created.len() + self.nested_created >= MAX_CREATED {
            return fail("limit", "Create at most 8192 groups per batch.");
        }
        if !self.can_edit_layer(Some(self.active_layer())) {
            return fail("layer", "The active layer must be visible and unlocked.");
        }
        let id = if self.dry_run {
            format!("preview:{}", self.patch.created.len())
        } else {
            Uuid::new_v4().simple().to_string()
        };
        if let Some(alias) = alias {
            self.bind(alias, &id)?;
        }
        Ok(id)
    }

    fn placement_record(
        &self,
        id: String,
        label: Option<String>,
        origin: Point,
        default: &str,
        prototype: Option<&Object>,
    ) -> Result<Object> {
        let translation = super::geometry::precise_point(
            origin.map(|x| x * self.scale),
            "Choose a local origin that preserves the requested position.",
        )?;
        let prototype_id = prototype.and_then(|placement| placement.prototype_id.clone());
        let orientation = prototype.map(Orientation::from).unwrap_or_default();
        Ok(Object {
            id,
            prototype_id,
            name: name(label.unwrap_or_else(|| default.into()))?,
            layer: layer_label(self.active_layer()),
            material: None,
            translation: Some(translation),
            child_count: 0,
            rotation_z: orientation.degrees,
            frame: orientation.frame,
            mirrored: orientation.mirrored,
            hidden: false,
            locked: false,
            editable: true,
        })
    }

    fn add_root(&mut self, creation: Creation) -> &Creation {
        let index = self.patch.created.len();
        if let Some(slots) = &mut self.slots {
            slots.insert(creation.object.id.clone(), Slot::Creation(index));
        }
        self.patch.created.push(creation);
        &self.patch.created[index]
    }

    fn active_layer(&self) -> &str {
        self.patch
            .active_layer
            .as_ref()
            .map(|change| change.after.as_str())
            .or(self.host.context().active_layer.as_deref())
            .unwrap_or(DEFAULT_LAYER)
    }

    fn layer(&self, name: &str) -> Result<Option<Layer>> {
        if let Some(state) = self.patch.layer_changes.get(name) {
            return Ok(Some(state.after.clone()));
        }
        if let Some(item) = self.patch.layers.iter().find(|layer| layer.name == name) {
            return Ok(Some(item.clone()));
        }
        self.host.layer(name)
    }

    fn writable_layer(&self, key: &str) -> Result<Layer> {
        let Some(layer) = self.layer(key)? else {
            return fail("missing_layer", "Use an existing document layer.");
        };
        if !layer.writable() {
            return fail(
                "layer",
                "The destination layer must be visible and unlocked.",
            );
        }
        Ok(layer)
    }

    fn switch_layer(&mut self, name: String) {
        let before = self
            .host
            .context()
            .active_layer
            .as_deref()
            .unwrap_or(DEFAULT_LAYER);
        self.patch.active_layer = (name != before).then(|| ActiveLayerChange {
            before: before.to_owned(),
            after: name,
        });
    }

    fn set_layer_state(
        &mut self,
        name: String,
        visible: Option<bool>,
        locked: Option<bool>,
    ) -> Result<Outcome> {
        if visible.is_none() && locked.is_none() {
            return fail("layer_state", "Specify visible, locked or both.");
        }
        let Some(mut layer) = self.layer(&name)? else {
            return fail("missing_layer", "Use an existing document layer.");
        };
        let before = self
            .patch
            .layer_changes
            .get(&name)
            .map_or_else(|| layer.clone(), |c| c.before.clone());
        if let Some(on) = visible {
            layer.visible = on;
        }
        if let Some(on) = locked {
            layer.locked = on;
        }
        if !layer.writable() && self.active_layer() == name {
            self.switch_layer(DEFAULT_LAYER.into());
        }
        if layer == before {
            self.patch.layer_changes.remove(&name);
        } else {
            self.patch.layer_changes.insert(
                name.clone(),
                super::LayerChange {
                    before,
                    after: layer.clone(),
                },
            );
        }
        Ok(Outcome::Layer {
            layer,
            active: self.active_layer() == name,
        })
    }

    fn material(&self, name: &str) -> Result<Option<Material>> {
        if let Some(change) = self.patch.colors.get(name) {
            return Ok(Some(Material {
                name: name.to_owned(),
                rgb: Some(change.after),
            }));
        }
        if let Some(m) = self.patch.materials.iter().find(|m| m.name == name) {
            return Ok(Some(m.clone()));
        }
        self.host.material(name)
    }

    // A new palette entry owns its final color. Edits to an existing
    // material keep the initial and final values once, even after many steps.
    fn set_material_color(&mut self, name: String, rgb: [u8; 3]) -> Result<Outcome> {
        if let Some(item) = self.patch.materials.iter_mut().find(|m| m.name == name) {
            item.rgb = Some(rgb);
            return Ok(Outcome::Material {
                material: item.clone(),
            });
        }
        let before = if let Some(change) = self.patch.colors.get(&name) {
            change.before
        } else {
            let item = self.host.material(&name)?.ok_or_else(|| {
                Failure::new("missing_material", "Use an existing document material.")
            })?;
            let Some(color) = item.rgb else {
                return fail("material_color", "Choose an existing solid RGB material.");
            };
            if !self.host.supports_color_edit(&name)? {
                return fail(
                    "material_color",
                    "Edit textured paints in the workbench material editor.",
                );
            }
            color
        };
        if rgb == before {
            self.patch.colors.remove(&name);
        } else {
            self.patch.colors.insert(
                name.clone(),
                super::ColorChange {
                    before,
                    after: rgb,
                    exchange: None,
                },
            );
        }
        Ok(Outcome::Material {
            material: Material {
                name,
                rgb: Some(rgb),
            },
        })
    }

    // Only pending geometry must bypass the document's caches. The batch
    // also holds resolved, committed members with no top-level owner.
    fn pending_mesh(&self, id: &str) -> Option<&Mesh> {
        self.creation(id)
            .and_then(|c| c.mesh.as_ref())
            .or_else(|| self.staged_geometry(id))
    }

    fn staged_mesh(&self, id: &str) -> Option<&Mesh> {
        self.pending_mesh(id).or_else(|| self.member_meshes.get(id))
    }

    fn local(&self, owner: &str) -> Result<Extent> {
        if let Some(mesh) = self.patch.definitions.get(owner) {
            return Ok(mesh.extent());
        }
        let owner = self
            .patch
            .forks
            .sources
            .get(owner)
            .map_or(owner, String::as_str);
        if let Some(value) = self.measurements.borrow().get(owner) {
            return Ok(value.clone());
        }
        if let Some(mesh) = self.staged_mesh(owner) {
            return Ok(mesh.extent());
        }
        let value = self.host.local_measurement(owner)?;
        self.measurements
            .borrow_mut()
            .insert(owner.to_owned(), value.clone());
        Ok(value)
    }

    fn measure(&self, object: &Object) -> Result<Measurement> {
        self.measure_row(&object.into())
    }

    fn measure_row(&self, row: &Candidate<'_>) -> Result<Measurement> {
        self.measure_at(row, None)
    }

    fn measure_at(&self, row: &Candidate<'_>, exact_origin: Option<Point>) -> Result<Measurement> {
        let pose = super::hierarchy::Pose {
            origin: row.origin.unwrap_or_default(),
            orientation: row.orientation,
            exact_origin,
        };
        if row.child_count != 0 {
            if row.origin.is_none() {
                return fail("geometry", "Use a supported assembly placement.");
            }
            if let Some(c) = self.creation(row.id) {
                return super::hierarchy::measure(c, pose, 0, &self.tree_budget, |node, _| {
                    node.source_id().map(|id| self.local(id)).transpose()
                });
            }
            return self.host.assembly_measurement(
                self.host.root_group(row.id)?,
                pose,
                0,
                &self.tree_budget,
                |node, _| self.member_measurement(node),
            );
        }
        let local = self.local(row.prototype_id.unwrap_or(row.id))?;
        pose.placed(local)
    }

    fn page(&mut self, offset: usize, limit: usize) -> Result<()> {
        if !(1..=MAX_PAGE).contains(&limit)
            || offset > i32::MAX as usize
            || limit > self.page_budget
        {
            return fail(
                "limit",
                "Use 1 to 100 rows per page and at most 1024 requested rows per recipe.",
            );
        }
        self.page_budget -= limit;
        Ok(())
    }

    fn edge_page(
        &self,
        object: &Object,
        offset: usize,
        limit: usize,
    ) -> Result<(usize, Vec<formo_api::EdgeInfo>)> {
        if object.child_count > 0 {
            return fail("placement", "Choose a leaf placement without children.");
        }
        let owner = object.prototype_id.as_deref().unwrap_or(&object.id);
        let source = self
            .patch
            .forks
            .sources
            .get(owner)
            .map_or(owner, String::as_str);
        let rows = if let Some(mesh) = self
            .patch
            .definitions
            .get(owner)
            .or_else(|| self.staged_mesh(source))
        {
            super::edges::local(mesh, offset, limit)?
        } else {
            self.host.edges(source, offset, limit)?
        };
        super::edges::world(object, offset, limit, rows)
    }

    fn locate(&mut self, target: Target) -> Result<super::analysis::Located> {
        let object = self.query_leaf(target)?;
        self.locate_object(object)
    }

    fn locate_object(&mut self, object: Object) -> Result<super::analysis::Located> {
        if object.child_count > 0 {
            return fail("placement", "Choose a leaf placement without children.");
        }
        let pose = super::hierarchy::Pose {
            origin: object.translation.unwrap_or_default(),
            orientation: (&object).into(),
            exact_origin: None,
        };
        self.locate_projection(super::analysis::Projection {
            id: object.id,
            prototype_id: object.prototype_id,
            pose,
        })
    }

    fn locate_projection(
        &mut self,
        mut object: super::analysis::Projection,
    ) -> Result<super::analysis::Located> {
        if let Some(mesh) = object
            .prototype_id
            .as_ref()
            .and_then(|id| self.patch.definitions.get(id))
        {
            return self
                .analysis
                .locate(self.host, object, Some(mesh.clone()), None, true);
        }
        // Splitting changes ownership, not geometry. Keep a single source
        // for this batch's projection cache and preserve the placement ID.
        if let Some(source) = object
            .prototype_id
            .as_ref()
            .and_then(|id| self.patch.forks.sources.get(id))
        {
            object.prototype_id = Some(source.clone());
        }
        let owner = object.prototype_id.as_ref().unwrap_or(&object.id);
        let pending = self.pending_mesh(owner).cloned();
        let member = self.member_meshes.get(owner);
        self.analysis
            .locate(self.host, object, pending, member, false)
    }

    fn edit_geometry(&mut self, target: Target, edit: GeometryEdit) -> Result<Outcome> {
        let object = self.writable(target)?;
        if object.prototype_id.is_some() {
            return fail(
                "shared_geometry",
                "Use an explicit component edit scope or edit before make_component.",
            );
        }
        if object.child_count > 0 {
            return match edit {
                GeometryEdit::Fill => fail("not_wire", "Use an independent wire group."),
                GeometryEdit::Extrude { .. } => {
                    fail("not_rectangle", "Use an independent XY profile.")
                }
                GeometryEdit::Height(_) | GeometryEdit::Resize(..) => {
                    fail("not_prism", "Use an independent solid.")
                }
                GeometryEdit::Scale(..) | GeometryEdit::Topology(..) => {
                    fail("placement", "Choose an independent leaf group.")
                }
            };
        }
        // New edges and walls use the default layer. Also check every
        // existing assignment, even after a duplicate or an earlier fill.
        if matches!(edit, GeometryEdit::Fill | GeometryEdit::Extrude { .. }) {
            self.require_default_layer()?;
        }
        let id = &object.id;
        if let Some(mesh) = self.staged_mesh(id) {
            self.check_mesh_labels(mesh)?;
        }
        // Query the native leaf capability even for just-created groups.
        // A staged primitive must not bypass the host's support boundary.
        let scaling = if matches!(edit, GeometryEdit::Scale(..)) {
            self.host.copy_leaf_mesh(&object, self.staged_mesh(id))?
        } else {
            None
        };
        let mut compact = false;
        let mut corners = 0;
        let mesh = if let Some(record) = self.patch.created.iter_mut().find(|c| c.object.id == *id)
        {
            record
                .mesh
                .as_mut()
                .ok_or_else(|| Failure::new("document", "Missing primitive."))?
        } else {
            if matches!(edit, GeometryEdit::Topology(None, _)) {
                return fail(
                    "conflict",
                    "Pass the observed mesh handle for an existing object.",
                );
            }
            if !self.patch.geometry.contains_key(id) {
                let before = match edit {
                    GeometryEdit::Scale(..) => {
                        let mesh = scaling.ok_or_else(|| {
                            Failure::new("placement", "Select an independent leaf to scale.")
                        })?;
                        // A later extrusion of this staged profile no longer
                        // reads the host. Carry its original first-use anchors
                        // through fill and the change in directed edge order.
                        if self.host.context().has_dimensions
                            && !mesh.is_explicit()
                            && !mesh.is_solid()
                        {
                            if let Some(map) = self
                                .host
                                .profile(id, mesh.loose_edges() != 0)?
                                .and_then(|p| p.vertices)
                            {
                                self.patch.vertex_maps.insert(id.clone(), map.into());
                            }
                        }
                        mesh
                    }
                    GeometryEdit::Topology(_, ref operation) => self
                        .host
                        .editable_mesh(id, None, None, operation)?
                        .ok_or_else(|| {
                            Failure::new(
                                "protected_mesh",
                                "Select a group without unsupported data or anchors.",
                            )
                        })?,
                    GeometryEdit::Fill | GeometryEdit::Extrude { .. } => {
                        let wire = matches!(edit, GeometryEdit::Fill);
                        let input = self.host.profile(id, wire)?.ok_or_else(|| {
                            if wire {
                                Failure::new(
                                    "not_wire",
                                    "Use a plain independent wire group with at most 512 edges.",
                                )
                            } else {
                                Failure::new(
                                    "not_rectangle",
                                    "Use one plain, unshared XY profile in an independent group.",
                                )
                            }
                        })?;
                        // Fill preserves the original directed edges. A later
                        // extrusion or explicit edit composes this same map.
                        if let Some(map) = input.vertices {
                            self.patch.vertex_maps.insert(id.clone(), map.into());
                        }
                        compact = !wire;
                        input.mesh
                    }
                    GeometryEdit::Height(_) | GeometryEdit::Resize(..) => {
                        self.host.prism(id, false)?.ok_or_else(|| {
                            Failure::new(
                                "not_prism",
                                "Choose a plain independent box, extruded profile or cylinder.",
                            )
                        })?
                    }
                };
                self.check_mesh_labels(&before)?;
                corners = match edit {
                    GeometryEdit::Resize(..) | GeometryEdit::Scale(..) => 0, // Charged below.
                    GeometryEdit::Height(_) => before.local().vertices / 2,
                    _ => before.local().vertices,
                };
                let after = before.clone();
                // Keep one original mesh for all edits to this existing group.
                self.update(object.clone(), object.clone(), false);
                self.patch
                    .geometry
                    .insert(id.clone(), super::GeometryChange { before, after });
            }
            &mut self
                .patch
                .geometry
                .get_mut(id)
                .expect("staged geometry")
                .after
        };
        // Each resize can retriangulate the profile, including repeated
        // edits of one staged prism. Charge its base exactly once per step.
        match edit {
            GeometryEdit::Resize(..) => corners = mesh.local().vertices / 2,
            GeometryEdit::Scale(..) => corners = mesh.local().vertices,
            _ => {}
        }
        if corners > self.segments_left as usize {
            return fail("limit", GEOMETRY_LIMIT);
        }
        self.segments_left -= corners as u32;
        let mut topology = None;
        let mut placement = Orientation::from(&object);
        let mut translation = object.translation;
        match edit {
            GeometryEdit::Fill => mesh.fill_profile()?,
            GeometryEdit::Extrude { height, reverse } => {
                if reverse {
                    if object.translation.is_none() {
                        return fail(
                            "placement",
                            "Use an axis-aligned placement for a reverse pull.",
                        );
                    }
                    // Store the positive prism in the reversed local frame.
                    // Only the final world bounds should be tested.
                    placement =
                        placement.after(Orientation::default().reflected(formo_api::Axis::Z));
                }
                let topics = super::profile::extrude(
                    mesh,
                    height,
                    reverse,
                    compact,
                    self.patch.vertex_maps.get_mut(id),
                    &mut self.attribute_bytes,
                )?;
                self.patch.attribute_topics.include(topics);
            }
            GeometryEdit::Height(height) => mesh.set_height(height)?,
            GeometryEdit::Resize(x, y, height) => mesh.resize_prism(x, y, height, self.scale)?,
            GeometryEdit::Scale(factors, anchor) => {
                translation = Some(mesh.scale_local(
                    (&self.host.context().namespace, &object),
                    factors,
                    anchor,
                    (&mut self.topology_left, &mut self.attribute_bytes),
                )?);
            }
            GeometryEdit::Topology(expected, edit) => {
                topology = Some(super::topology::apply(
                    mesh,
                    (&self.host.context().namespace, &object, None),
                    None,
                    expected,
                    edit,
                    self.scale,
                    (&mut self.topology_left, &mut self.attribute_bytes),
                )?);
            }
        }
        placed(mesh.extent(), translation.unwrap_or_default(), placement)?;
        self.analysis.invalidate(id);
        self.measurements.get_mut().remove(id);
        if placement != Orientation::from(&object) || translation != object.translation {
            let mut after = object.clone();
            after.translation = translation;
            placement.write(&mut after);
            self.update(object, after.clone(), false);
            return Ok(Outcome::Object { object: after });
        }
        if let Some((handle, change, topics)) = topology {
            self.patch.attribute_topics.include(topics);
            return Ok(Outcome::TopologyChanged {
                object,
                handle,
                change: Box::new(change),
            });
        }
        Ok(Outcome::Object { object })
    }

    fn library(&mut self, plugin: String) -> Result<super::resources::Library> {
        super::resources::Library::load(self.host, &self.patch.plugin_data, &mut self.data, plugin)
    }

    fn check_mesh_layers(
        &self,
        table: &formo_api::MeshAttributes,
        rows: impl FnOnce() -> usize,
    ) -> Result<()> {
        if !self.can_edit_layer(None) && super::attributes::uses_default_layer(table, rows()) {
            return fail("layer", DEFAULT_LAYER_REQUIRED);
        }
        let mut keys = std::collections::HashSet::new();
        for key in super::attributes::assigned_layers(table) {
            if keys.insert(key) {
                self.writable_layer(key)?;
            }
        }
        Ok(())
    }

    /// Resolve resource references against this recipe's effective palette.
    /// Check the old layers too: a replacement may not evade a lock by clearing it.
    fn check_mesh_labels(&self, mesh: &Mesh) -> Result<()> {
        let Some(table) = mesh.attributes() else {
            return self.require_default_layer();
        };
        self.check_mesh_layers(table, || {
            let local = mesh.local();
            local.edges + local.faces
        })?;
        let mut keys = std::collections::HashSet::new();
        for key in table
            .edges
            .iter()
            .filter_map(|e| e.material.as_deref())
            .chain(table.faces.iter().flat_map(|f| {
                [f.material.as_deref(), f.back_material.as_deref()]
                    .into_iter()
                    .flatten()
            }))
        {
            if keys.insert(key) {
                let material = self.material(key)?.ok_or_else(|| {
                    Failure::new("missing_material", "Use a named document material.")
                })?;
                if material.rgb.is_none()
                    || (!self.patch.materials.iter().any(|m| m.name == key)
                        && !self.host.solid_stamp(key)?)
                {
                    return fail(
                        "protected_mesh",
                        "Element stamps require a solid RGB material.",
                    );
                }
            }
        }
        Ok(())
    }

    pub fn step(&mut self, step: Step, next: Option<&Step>) -> Result<Outcome> {
        // A newly bound ordinal is already in this batch's current topology.
        // It must never pass through an old-to-new map a second time.
        if !self.patch.dimensions.is_empty()
            && matches!(
                step,
                Step::EditTopology { .. } | Step::Extrude { .. } | Step::FillProfile { .. }
            )
        {
            return fail(
                "dimension_order",
                "Finish topology edits before attaching dimensions.",
            );
        }
        let assigns = matches!(
            &step,
            Step::EditTopology {
                edit: formo_api::TopologyEdit::SetAttributes { .. },
                ..
            }
        );
        let result = self.execute_step(step, next)?;
        if let Outcome::TopologyChanged { object, change, .. } = &result {
            let owner = object.prototype_id.as_ref().unwrap_or(&object.id);
            if assigns || !self.can_edit_layer(None) {
                if let Some(mesh) = self
                    .patch
                    .definitions
                    .get(owner)
                    .or_else(|| self.patch.geometry.get(owner).map(|change| &change.after))
                    .or_else(|| self.staged_mesh(owner))
                {
                    self.check_mesh_labels(mesh)?;
                }
            }
            if self.host.context().has_dimensions && self.creation(owner).is_none() {
                let map = self.patch.vertex_maps.entry(owner.clone()).or_default();
                super::topology::transfer_vertices(map, change)?;
            }
        }
        Ok(result)
    }

    fn execute_step(&mut self, step: Step, next: Option<&Step>) -> Result<Outcome> {
        let scale = self.scale;
        match step {
            Step::Rectangle {
                alias,
                name,
                origin,
                size: [x, y],
                plane,
            } => {
                let mesh = Mesh::rectangle(x * scale, y * scale)?;
                let id = self.new_root_id(alias)?;
                let mut object = self.placement_record(id, name, origin, "Rectangle", None)?;
                if let Some(plane) = plane {
                    let orientation = Orientation::on_plane(plane)?;
                    if !H::RIGID_PLACEMENTS && !orientation.aligned() {
                        return fail(
                            "plane",
                            "Use a native document to draw on an inclined plane.",
                        );
                    }
                    orientation.write(&mut object);
                }
                mesh.verify_profile(
                    origin.map(|v| v * scale),
                    [x * scale, y * scale],
                    Orientation::from(&object),
                )?;
                self.insert_placement(object, Some(mesh))
                    .map(Creation::outcome)
            }
            Step::Box {
                alias,
                name,
                origin,
                size: [x, y, z],
            } => {
                let mesh = Mesh::cuboid(x * scale, y * scale, z * scale)?;
                for (base, extent) in origin.into_iter().zip([x, y, z]) {
                    if !super::geometry::placement_fits(base * scale, extent * scale) {
                        return fail(
                            "precision",
                            "A box corner loses precision at this location.",
                        );
                    }
                }
                self.create(alias, name, origin, Some(mesh), "Box", None)
                    .map(Creation::outcome)
            }
            Step::Linework {
                alias,
                name,
                origin,
                points,
                edges,
            } => {
                let count = points.len().max(edges.as_ref().map_or(0, Vec::len));
                if count > self.segments_left as usize {
                    return fail("limit", GEOMETRY_LIMIT);
                }
                let mesh = Mesh::linework(points, edges, scale)?;
                self.segments_left -= count as u32;
                self.create(alias, name, origin, Some(mesh), "Linework", None)
                    .map(Creation::outcome)
            }
            Step::BuildMesh {
                alias,
                name,
                origin,
                mesh,
                attributes,
            } => {
                let mut mesh = Mesh::explicit(mesh, scale, &mut Vec::new())?;
                let local = mesh.local();
                if !attributes.is_empty() {
                    let amount = super::attributes::check(&attributes, local.edges, local.faces)?;
                    super::attributes::charge(&mut self.attribute_bytes, amount)?;
                    self.patch
                        .attribute_topics
                        .include(super::attributes::Topics::between(None, &attributes));
                    mesh.set_attributes(attributes);
                }
                let count = local.vertices.max(local.edges).max(local.faces);
                if count > self.segments_left as usize {
                    return fail("limit", GEOMETRY_LIMIT);
                }
                self.segments_left -= count as u32;
                self.create(alias, name, origin, Some(mesh), "Mesh", None)
                    .map(Creation::outcome)
            }
            Step::Polygon {
                alias,
                name,
                origin,
                vertices,
                holes,
            } => {
                let count = vertices.len() + holes.iter().map(Vec::len).sum::<usize>();
                if count > self.segments_left as usize {
                    return fail("limit", GEOMETRY_LIMIT);
                }
                let mesh = Mesh::polygon(vertices, holes, scale)?;
                self.segments_left -= count as u32;
                self.create(alias, name, origin, Some(mesh), "Polygon", None)
                    .map(Creation::outcome)
            }
            Step::Cylinder {
                alias,
                name,
                origin,
                radius,
                height,
                segments,
            } => {
                if segments > self.segments_left {
                    return fail("limit", GEOMETRY_LIMIT);
                }
                let mesh = Mesh::cylinder(radius * scale, height * scale, segments)?;
                self.segments_left -= segments;
                self.create(alias, name, origin, Some(mesh), "Cylinder", None)
                    .map(Creation::outcome)
            }
            Step::FillProfile { target } => self.edit_geometry(target, GeometryEdit::Fill),
            Step::Extrude {
                target,
                height,
                reverse,
            } => self.edit_geometry(
                target,
                GeometryEdit::Extrude {
                    height: height * scale,
                    reverse,
                },
            ),
            Step::ResizePrism {
                target,
                x,
                y,
                height,
            } => self.edit_geometry(target, GeometryEdit::Resize(x, y, height)),
            Step::Scale {
                target,
                factors,
                anchor,
            } => self.edit_geometry(target, GeometryEdit::Scale(factors, anchor)),
            Step::SetHeight { target, height } => {
                self.edit_geometry(target, GeometryEdit::Height(height * scale))
            }
            Step::SetComponentHeight {
                target,
                expected,
                height,
            } => self.set_component_height(target, expected, height * scale),
            Step::MakeUnique { target } => self.make_unique(target),
            Step::Duplicate {
                target,
                alias,
                name,
            } => self.duplicate(target, alias, name),
            Step::MakeComponent { target } => {
                let before = self.writable(target)?;
                if before.prototype_id.is_some() {
                    return fail(
                        "already_component",
                        "This placement is already a component.",
                    );
                }
                if before.child_count > 0
                    || (self.creation(&before.id).is_none()
                        && !self.host.can_promote(&before.id)?)
                {
                    return fail(
                        "not_primitive",
                        "Use an independent, unmanaged group with a supported placement.",
                    );
                }
                let mut after = before.clone();
                // A classic group stores its vertices in the world frame.
                after.translation.get_or_insert([0.; 3]);
                after.prototype_id = Some(after.id.clone());
                Ok(Outcome::Object {
                    object: self.update(before, after, false).clone(),
                })
            }
            Step::Instance {
                target,
                alias,
                name,
                origin,
            } => {
                let item = self.placement_source(target)?;
                self.create(alias, name, origin, None, &item.name, Some(&item))
                    .map(Creation::outcome)
            }
            Step::PlaceAssembly {
                alias,
                name,
                origin,
                children,
            } => self.place_assembly(alias, name, origin, children),
            Step::PlaceInstances {
                target,
                origins,
                grid,
                names,
                first_as,
                last_as,
            } => self.place_instances(
                target,
                Positions::new(origins, grid)?,
                names,
                first_as,
                last_as,
            ),
            Step::EditObjects { targets, edit } => self.edit_objects(targets, edit),
            Step::GroupObjects { ids, name } => self.group_objects(ids, name),
            Step::Ungroup { id } => self.ungroup(id),
            Step::RemoveObjects { ids } => self.remove_objects(ids),
            Step::Translate { target, delta } => {
                self.edit_one(self.writable(target)?, &ObjectEdit::Translate { delta }, 0)
            }
            Step::Mirror { target, axis, at } => {
                self.edit_one(self.writable(target)?, &ObjectEdit::Mirror { axis, at }, 0)
            }
            Step::Rotate {
                target,
                axis,
                degrees,
                pivot,
            } => self.edit_one(
                self.writable(target)?,
                &ObjectEdit::Rotate {
                    axis,
                    degrees,
                    pivot,
                },
                0,
            ),
            Step::RotateZ {
                target,
                degrees,
                pivot,
            } => self.edit_one(
                self.writable(target)?,
                &ObjectEdit::RotateZ { degrees, pivot },
                0,
            ),
            Step::Rename { target, name } => self.edit_one(
                self.writable(target)?,
                &ObjectEdit::Rename { names: vec![name] },
                0,
            ),
            Step::DefineLayer { name: label } => {
                let key = name(label)?;
                if key == DEFAULT_LAYER || self.layer(&key)?.is_some() {
                    return fail(
                        "layer_exists",
                        "This document already has a layer with that name.",
                    );
                }
                let layer = Layer::new(key);
                self.patch.layers.push(layer.clone());
                Ok(Outcome::Layer {
                    layer,
                    active: false,
                })
            }
            Step::SetLayerState {
                name,
                visible,
                locked,
            } => self.set_layer_state(name, visible, locked),
            Step::ActivateLayer { name } => {
                let layer = self.writable_layer(&name)?;
                self.switch_layer(name);
                Ok(Outcome::Layer {
                    layer,
                    active: true,
                })
            }
            Step::AssignLayer { target, layer } => self.edit_one(
                self.writable(target)?,
                &ObjectEdit::AssignLayer { layer },
                0,
            ),
            Step::DefineMaterial { name: label, rgb } => {
                let name = name(label)?;
                if self.material(&name)?.is_some() {
                    return fail(
                        "material_exists",
                        "This document already has a material with that name.",
                    );
                }
                let material = Material {
                    name,
                    rgb: Some(rgb),
                };
                self.patch.materials.push(material.clone());
                Ok(Outcome::Material { material })
            }
            Step::SetMaterialColor { name, rgb } => self.set_material_color(name, rgb),
            Step::Paint { target, material } => {
                self.edit_one(self.writable(target)?, &ObjectEdit::Paint { material }, 0)
            }
            Step::ReadDependencies { targets } => self.read_dependencies(targets),
            Step::ChangesSince {
                since,
                limit,
                filter,
            } => self.host.journal().since(
                since,
                self.host.context().revision(),
                limit,
                filter.as_deref(),
            ),
            Step::Get {
                target: Target::Member { root_id, path },
            } => self.member_info(root_id, path),
            Step::Get { target } => Ok(Outcome::Object {
                object: self.read(target)?,
            }),
            Step::Measure {
                target: Target::Member { root_id, path },
            } => self.measure_member(root_id, path),
            Step::Measure { target } => {
                let object = self.read(target)?;
                let geometry = self.measure(&object)?;
                Ok(Outcome::Measurement {
                    id: object.id,
                    geometry,
                })
            }
            Step::AddDimension {
                target,
                binding,
                offset,
            } => {
                let count = self.host.dimension_count().ok_or_else(|| {
                    Failure::new(
                        "unsupported_host",
                        "Dimension commands require a native document.",
                    )
                })?;
                if count + self.patch.dimensions.len() >= super::dimensions::MAX_ROWS {
                    return fail(
                        "limit",
                        "A native document can create up to 8192 dimensions.",
                    );
                }
                let layer = self.writable_layer(self.active_layer())?;
                let offset = offset.map(|x| x * scale);
                let (instances, graphs) =
                    self.read_graphs(formo_api::PreviewTargets::Items(vec![target]), None)?;
                let instance = instances
                    .into_iter()
                    .next()
                    .ok_or_else(|| Failure::new("missing", "Select a leaf placement."))?;
                let graph = &graphs[instance.definition];
                let (line, vertices) =
                    super::dimensions::bind(&instance, graph, binding, offset, layer.name)?;
                let dimension = Box::new(line.info());
                self.patch.dimensions.push(line);
                Ok(Outcome::DimensionAdded {
                    handle: instance.handle,
                    vertices,
                    dimension,
                })
            }
            Step::ListDimensions { offset, limit } => {
                self.page(offset, limit)?;
                self.host
                    .list_dimensions(offset, limit, &mut self.dimension_bytes)
            }
            Step::ReadMeshes {
                targets,
                with_attributes,
            } => self.read_meshes(targets, with_attributes),
            Step::ReadMeshAttributes { targets } => self.read_mesh_attributes(targets),
            Step::InspectSkin { targets } => self.inspect_skin(targets),
            Step::PullTarget {
                target,
                face,
                axis_only,
                expected,
            } => self.pull_target(target, face, expected, axis_only),
            Step::Adjacency {
                target,
                expected,
                elements,
                with_attributes,
                with_placement,
            } => self.adjacency(target, expected, elements, with_attributes, with_placement),
            Step::IntersectElements {
                targets,
                expected,
                pairs,
            } => self.intersect_elements(targets, expected, pairs),
            Step::IntersectPlanes {
                targets,
                planes,
                tolerance,
                output,
            } => self.intersect_planes(targets, planes, tolerance, output),
            Step::ResolveElements {
                target,
                from,
                elements,
            } => self.resolve_elements(target, from, elements),
            Step::EditTopology {
                target,
                scope,
                expected,
                edit,
            } => match (target, scope) {
                (Target::Member { root_id, path }, scope) => {
                    self.edit_member_topology(root_id, path, scope, expected, edit)
                }
                (target, Some(scope)) => {
                    self.edit_component_topology(target, scope, expected, edit)
                }
                (target, None) => {
                    self.edit_geometry(target, GeometryEdit::Topology(expected, edit))
                }
            },
            Step::ListChildren {
                target,
                path,
                offset,
                limit,
            } => {
                self.page(offset, limit)?;
                let root = self.read(target)?;
                if path.len() > super::hierarchy::MAX_DEPTH {
                    return fail("limit", "A group path may contain up to 32 child IDs.");
                }
                if path.iter().any(|id| !valid_id(id)) {
                    return fail("id", "Use child IDs from this document.");
                }
                let (total, items) = if let Some(c) = self.creation(&root.id) {
                    let mut budget = self.scan_budget;
                    let result =
                        super::hierarchy::page(c, &root, &path, offset, limit, &mut budget)?;
                    self.scan_budget = budget;
                    result
                } else {
                    super::hierarchy::page(
                        self.host.root_group(&root.id)?,
                        &root,
                        &path,
                        offset,
                        limit,
                        &mut self.scan_budget,
                    )?
                };
                Ok(Outcome::Children {
                    parent_id: path.last().unwrap_or(&root.id).clone(),
                    root_id: root.id,
                    total,
                    offset,
                    items,
                })
            }
            Step::ListEdges {
                target,
                offset,
                limit,
            } => {
                self.page(offset, limit)?;
                let object = self.query_leaf(target)?;
                let (total, items) = self.edge_page(&object, offset, limit)?;
                Ok(Outcome::Edges {
                    id: object.id,
                    total,
                    offset,
                    items,
                })
            }
            Step::SummarizeObjects { targets } => self.summarize(targets),
            Step::SummarizeAssembly { target } => {
                let image = matches!(next, Some(Step::RenderAssembly { target: other, .. }) if other == &target);
                self.summarize_assembly(target, image)
            }
            Step::Inspect { target } => Ok(self.locate(target)?.inspect()),
            Step::Features { target } => self.locate(target)?.features(),
            Step::FeatureReports {
                targets,
                with_handles,
            } => self.feature_reports(targets, with_handles),
            Step::Section { target, z } => self.locate(target)?.section(z * scale),
            Step::Clearance { a, b } => self.locate(a)?.clearance(self.locate(b)?),
            Step::CheckClearances {
                targets,
                max_gap,
                offset,
                limit,
            } => {
                self.page(offset, limit)?;
                self.check_clearances(targets, max_gap, offset, limit)
            }
            Step::CastRays {
                targets,
                rays,
                with_handles,
            } => self.cast_rays(targets, rays, with_handles),
            Step::TraceRays {
                targets,
                rays,
                limit,
                with_handles,
            } => self.trace_rays(targets, rays, limit, with_handles),
            Step::ClassifyPoints {
                targets,
                points,
                tolerance,
                with_handles,
            } => self.classify_points(targets, points, tolerance, with_handles),
            Step::NearestSurfaces {
                targets,
                points,
                max_distance,
                with_handles,
            } => self.nearest_surfaces(targets, points, max_distance, with_handles),
            Step::SnapPoints {
                targets,
                points,
                tolerance,
                feature,
                include_hidden,
                with_handles,
            } => self.snap_points(
                targets,
                points,
                tolerance,
                feature,
                include_hidden,
                with_handles,
            ),
            Step::SelectFaces {
                target,
                by,
                offset,
                limit,
            } => {
                self.page(offset, limit)?;
                self.locate(target)?.faces(by, offset, limit)
            }
            Step::ExportStep {
                target,
                representation,
            } => {
                if self.exported {
                    return fail("limit", "Export one STEP solid per batch.");
                }
                self.exported = true;
                self.locate(target)?.export_step(representation)
            }
            Step::RenderSelection {
                targets,
                view,
                size,
            } => self.render_selection(targets, view, size),
            Step::RenderAssembly { target, view, size } => self.render_assembly(target, view, size),
            Step::Render { target, size } => {
                self.analysis.reserve_render(size)?;
                self.locate(target)?.render(size)
            }
            Step::FindObjects {
                filter,
                alias,
                offset,
                limit,
            } => self.find(filter, alias, offset, limit),
            Step::List { offset, limit } => {
                self.page(offset, limit)?;
                let (count, mut rows) = self.host.objects(offset, limit)?;
                for item in &mut rows {
                    if let Some(edited) = self.edited(&item.id) {
                        *item = edited.clone();
                    } else if let Some((_, owner)) = self.patch.forks.links.get(&item.id) {
                        item.prototype_id = Some(owner.clone());
                    }
                }
                let added = &self.patch.created;
                let (total, mut items) = merge_page(
                    offset,
                    limit,
                    (count, rows),
                    added.len(),
                    added.iter().map(|c| c.object.clone()),
                );
                for item in &mut items {
                    item.editable = self.allowed(&(&*item).into());
                }
                Ok(Outcome::Objects { total, items })
            }
            Step::InspectResourceBundle { data_base64 } => {
                super::resources::inspect(&data_base64, &mut self.data)
            }
            Step::PutResources {
                plugin,
                items,
                conflict,
            } => self.library(plugin)?.install(
                self.host,
                &mut self.patch.plugin_data,
                &mut self.data,
                None,
                items,
                conflict,
            ),
            Step::ImportResourceBundle {
                plugin,
                data_base64,
                conflict,
            } => {
                let (root, items) = super::resource_zip::unpack(&data_base64, &mut self.data)?;
                self.library(plugin)?.install(
                    self.host,
                    &mut self.patch.plugin_data,
                    &mut self.data,
                    Some(root),
                    items,
                    conflict,
                )
            }
            Step::ListResources {
                plugin,
                type_key,
                offset,
                limit,
            } => {
                self.page(offset, limit)?;
                self.library(plugin)?.list(type_key, offset, limit)
            }
            Step::GetResource { plugin, reference } => self.library(plugin)?.get(reference),
            Step::ExportResourceBundle { plugin, root } => {
                self.library(plugin)?.export(root, &mut self.data)
            }
            Step::GetDocumentData { plugin } => {
                self.data.get(self.host, &self.patch.plugin_data, plugin)
            }
            Step::SetDocumentData {
                plugin,
                value,
                schema,
            } => self.store_record(plugin, value, schema),
            Step::Layers { offset, limit } => {
                self.page(offset, limit)?;
                let added = &self.patch.layers;
                let (total, mut items) = merge_page(
                    offset,
                    limit,
                    self.host.layers(offset, limit)?,
                    added.len(),
                    added.iter().cloned(),
                );
                for item in &mut items {
                    if let Some(change) = self.patch.layer_changes.get(&item.name) {
                        *item = change.after.clone();
                    }
                }
                Ok(Outcome::Layers {
                    total,
                    active: self.active_layer().to_owned(),
                    items,
                })
            }
            Step::Materials { offset, limit } => {
                self.page(offset, limit)?;
                let added = &self.patch.materials;
                let (total, mut items) = merge_page(
                    offset,
                    limit,
                    self.host.materials(offset, limit)?,
                    added.len(),
                    added.iter().cloned(),
                );
                for item in &mut items {
                    if let Some(change) = self.patch.colors.get(&item.name) {
                        item.rgb = Some(change.after);
                    }
                }
                Ok(Outcome::Materials { total, items })
            }
        }
    }
}
