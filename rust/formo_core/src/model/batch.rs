// SPDX-License-Identifier: GPL-3.0-or-later
mod assembly;
mod definition;
pub(super) mod dependencies;
mod edits;
pub(super) mod layer_folders;
mod layer_template;
mod member;
mod records;
pub(super) mod scaling;
mod spatial;
mod lettering;
mod solids;
mod terrain;
mod summary;
mod topology;

use super::geometry::{placed, point, Extent, Orientation, Point, ScalePivot};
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

pub(super) const FORK_BUDGET: usize = 131_072;

fn charge_definition(left: &mut usize, m: &Measurement, count: usize) -> Result<()> {
    let cost = m.vertices.saturating_add(m.edges).saturating_add(m.faces);
    *left = left.checked_sub(cost.saturating_mul(count))
        .ok_or_else(|| Failure::new("limit", "Split or copy fewer definitions per batch."))?;
    Ok(())
}

// Making an existing placement private preserves its attributes. Charge the
// copied definition without reporting paint or layer edits.
pub(super) fn charge_private_leaf(mesh: &Mesh, forks: &mut usize, bytes: &mut usize) -> Result<()> {
    let local = mesh.local();
    charge_definition(forks, &local, 1)?;
    if let Some(attrs) = mesh.attributes() {
        let cost = super::attributes::check_mapped(attrs, local.edges, local.faces)?;
        super::attributes::charge(bytes, cost)?;
    }
    Ok(())
}

const GEOMETRY_LIMIT: &str =
    "Use at most 8192 cylinder segments, profile corners and mesh or wire items per batch.";
const DEFAULT_LAYER_REQUIRED: &str = "The default layer of the mesh must be visible and unlocked.";

enum GeometryEdit {
    Fill,
    Extrude { height: f64, reverse: bool },
    Height(f64),
    Resize(Vec<f64>, Vec<f64>, f64),
    Scale(Point, ScalePivot, Option<Point>),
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
    sampled_reference: Option<(String, u8, String)>,
    nested_created: usize,
    pub(super) redraw_id: Option<String>,
    pub(super) copy_groups: bool,
    checked_terrain: std::collections::HashSet<String>,
    pub(super) regroup_containers: bool,
    pub(super) unique_container: bool,
    pub(super) multi_ungroup_budget: Option<std::cell::Cell<usize>>,
    pub(super) remember_component_parts: bool,
    pub(super) remove_groups: Option<Vec<String>>,
    pub(super) edit_family: bool,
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
            sampled_reference: None,
            nested_created: 0,
            redraw_id: None,
            copy_groups: false,
            checked_terrain: Default::default(),
            regroup_containers: false,
            unique_container: false,
            multi_ungroup_budget: None,
            remember_component_parts: false,
            remove_groups: None,
            edit_family: false,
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
            fork_budget: FORK_BUDGET,
            segments_left: 8192,
            exported: false,
            analysis: Default::default(),
        }
    }

    pub fn finish(self) -> (Patch, std::collections::HashSet<String>) {
        let mut nested = self.nested_sources;
        for link in self
            .patch
            .copy_links
            .values()
            .filter(|l| l.visible.is_none())
        {
            nested.remove(&link.anchor.id);
        }
        (self.patch, nested)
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
        charge_definition(&mut self.fork_budget, m, count)
    }

    fn charge_mesh_copy(&mut self, mesh: &Mesh) -> Result<()> {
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
        Ok(())
    }

    fn duplicate(
        &mut self,
        target: Target,
        alias: Option<String>,
        label: Option<String>,
    ) -> Result<Outcome> {
        let committed = matches!(target, Target::Id { .. });
        let mut object = self.writable(target)?;
        if object.translation.is_none()
            || object.child_count != 0 && !(self.copy_groups && committed)
        {
            return fail(
                "not_primitive",
                "Duplicate a top-level leaf with a supported placement.",
            );
        }
        let (mesh, container) = if object.child_count > 0 {
            let original = self.host.scale_group(&object.id)?;
            (
                None,
                Some(self.copy_members(original, 0, assembly::CopyMode::Duplicate)?),
            )
        } else {
            let mesh = self
                .host
                .copy_leaf_mesh(&object, self.staged_mesh(&object.id))?;
            if let Some(mesh) = &mesh {
                self.charge_mesh_copy(mesh)?;
            }
            (mesh, None)
        };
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
                container,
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
        if self.unique_container {
            return self.detach_container(target);
        }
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
        } else if let Some(id) = self.redraw_id.take() {
            id
        } else {
            Uuid::new_v4().simple().to_string()
        };
        if let Some(alias) = alias {
            self.bind(alias, &id)?;
        }
        Ok(id)
    }

    pub(super) fn model_resources(&mut self, additions: &super::ModelResources) -> Result<()> {
        let mut tiles = Vec::new();
        for layer in &additions.layers {
            self.control.check()?;
            match self.layer(&layer.name)? {
                Some(current) if current == *layer => continue,
                Some(_) => return fail("layer", "Keep the imported layer settings unchanged."),
                None => self.patch.layers.push(layer.clone()),
            }
        }
        for (material, image) in &additions.paints {
            self.control.check()?;
            // Continuations reuse the first insertion. After withdrawal,
            // array replacement supplies exactly the original resources.
            if self.material(&material.name)?.is_some() {
                continue;
            }
            self.patch.materials.push(material.clone());
            if let Some(tile) = image {
                tiles.push((material.name.as_str(), tile));
            }
        }
        if !tiles.is_empty() {
            let library = self.host.textures().ok_or_else(|| Failure::new("texture", "Missing library."))?;
            self.patch.texture_changes.extend(library.import_tiles(tiles.into_iter())?);
        }
        Ok(())
    }

    pub(super) fn placement_record(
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
            instance_scale: prototype.and_then(|item| item.instance_scale.clone()),
            scale_factors: prototype.and_then(|item| item.scale_factors.clone()),
            drawing_axes: prototype.and_then(|item| item.drawing_axes.clone()),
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

    pub(super) fn writable_layer(&self, key: &str) -> Result<Layer> {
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

    fn define_layer(&mut self, label: String) -> Result<Layer> {
        self.define_layer_in(label, None)
    }

    fn define_layer_in(&mut self, label: String, folder: Option<String>) -> Result<Layer> {
        let key = name(label)?;
        if key == DEFAULT_LAYER || self.layer(&key)?.is_some() {
            return fail(
                "layer_exists",
                "This document already has a layer with that name.",
            );
        }
        let mut layer = Layer::new(key);
        layer.folder = folder;
        self.patch.layers.push(layer.clone());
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
        let Some(layer) = self.layer(&name)? else {
            return fail("missing_layer", "Use an existing document layer.");
        };
        self.change_layer_state(layer, visible, locked)
    }

    fn change_layer_state(
        &mut self,
        mut layer: Layer,
        visible: Option<bool>,
        locked: Option<bool>,
    ) -> Result<Outcome> {
        let before = layer.clone();
        if let Some(on) = visible {
            layer.visible = on;
        }
        if let Some(on) = locked {
            layer.locked = on;
        }
        if !layer.writable() && self.active_layer() == layer.name {
            self.switch_layer(DEFAULT_LAYER.into());
        }
        self.record_layer(before, layer)
    }

    // Printing is a sheet property, independent of editability, screen
    // visibility and the active drawing layer. The step always runs alone.
    fn set_layer_print(&mut self, names: Vec<String>, printable: bool) -> Result<Outcome> {
        if names.len() > formo_api::MAX_OBJECT_EDITS {
            return fail("limit", "Set printing for at most 8192 layers at a time.");
        }
        let mut pending: std::collections::HashSet<_> = names.iter().map(String::as_str).collect();
        if pending.is_empty() || pending.len() != names.len() {
            return fail("layer_print", "Choose at least one layer and each layer only once.");
        }
        let host = self.host;
        let Some((_, layers)) = host.layer_tree() else {
            return fail("unsupported", "Set printing in a native document.");
        };
        let mut changed = 0;
        for layer in layers {
            if pending.remove(layer.name.as_str()) {
                self.control.check()?;
                if layer.printable != printable {
                    let mut next = layer.clone();
                    next.printable = printable;
                    self.record_layer(layer.clone(), next)?;
                    changed += 1;
                }
                if pending.is_empty() {
                    return Ok(Outcome::LayerPrint { changed });
                }
            }
        }
        fail("missing_layer", "Use existing document layers.")
    }

    fn set_layer_color(
        &mut self,
        name: String,
        color: Option<formo_api::LayerColor>,
    ) -> Result<Outcome> {
        if self.host.cuts().is_none() {
            return fail("unsupported", "Edit layer colours in a native document.");
        }
        let before = self.writable_layer(&name)?;
        let mut layer = before.clone();
        layer.color = color;
        self.record_layer(before, layer)
    }

    fn record_layer(&mut self, current: Layer, layer: Layer) -> Result<Outcome> {
        let name = layer.name.clone();
        let before = self
            .patch
            .layer_changes
            .get(&name)
            .map_or(current, |c| c.before.clone());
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
                if c.container.as_ref().is_some_and(|g| g.terrain.is_some()) {
                    super::terrain::check_pose(c, pose)?;
                }
                return super::hierarchy::measure(c, pose, 0, &self.tree_budget, |node, _| {
                    if let Some(mesh) = &node.mesh {
                        return Ok(Some(mesh.extent()));
                    }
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
        let mut scaled = None;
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
            GeometryEdit::Scale(factors, pivot, absolute) => {
                let (origin, applied) = mesh.scale_local(
                    (&self.host.context().namespace, &object),
                    factors,
                    pivot,
                    (&mut self.topology_left, &mut self.attribute_bytes),
                )?;
                translation = Some(origin);
                let mut updated = object.clone();
                scaling::record(&mut updated, applied, absolute)?;
                scaled = Some(updated);
            }
            GeometryEdit::Topology(expected, edit) => {
                topology = Some(super::topology::apply_tracked(
                    mesh,
                    (&self.host.context().namespace, &object, None),
                    None,
                    expected,
                    edit,
                    self.scale,
                    (&mut self.topology_left, &mut self.attribute_bytes),
                    H::CURVE_BINDINGS.then_some(&mut self.patch.curve_retained),
                )?);
            }
        }
        placed(mesh.extent(), translation.unwrap_or_default(), placement)?;
        self.analysis.invalidate(id);
        self.measurements.get_mut().remove(id);
        if scaled.is_some()
            || placement != Orientation::from(&object)
            || translation != object.translation
        {
            let mut after = scaled.unwrap_or_else(|| object.clone());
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
        if let Some(images) = mesh.pictures() {
            for image in images { self.writable_layer(&image.layer)?; }
            return Ok(());
        }
        let Some(table) = mesh.attributes() else {
            return self.require_default_layer();
        };
        if super::attributes::positioned(table) && self.host.textures().is_none() {
            return fail("protected", "Edit mapped faces in their original host.");
        }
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

    fn reference_index(&self, name: &str, unlocking: bool) -> Result<usize> {
        let rows = self.host.reference_images().unwrap_or_default();
        let mut matches = rows.iter().enumerate().filter(|(_, r)| r.material == name);
        let Some((index, _)) = matches.next() else {
            return fail("reference_image", "Pick a placed reference image.");
        };
        if matches.next().is_some() {
            return fail("reference_image", "Pick an unambiguous reference image.");
        }
        self.writable_layer(&rows[index].layer)?;
        if rows[index].locked != unlocking {
            return fail("reference_lock", "Check the image lock before editing.");
        }
        Ok(index)
    }

    fn detach_reference(&mut self, name: &str, unlock: bool) -> Result<super::textures::Reference> {
        let index = self.reference_index(name, unlock)?;
        let mut rows = self.host.reference_images().unwrap_or_default().to_vec();
        let image = rows.remove(index);
        self.patch.reference_images = Some(rows);
        Ok(image)
    }

    // Validate all original rows before staging any replacement. Selection
    // order must not change the stacking order of the resulting groups.
    fn take_references(&mut self, names: &[String]) -> Result<Vec<super::textures::Reference>> {
        let selected = self.reference_indices(names)?;
        let (mut images, mut loose) = (Vec::with_capacity(names.len()), Vec::new());
        for (i, row) in self.host.reference_images().unwrap_or_default().iter().enumerate() {
            if selected.contains(&i) {
                images.push(row.clone());
            } else {
                loose.push(row.clone());
            }
        }
        self.patch.reference_images = Some(loose);
        Ok(images)
    }

    fn group_references(&mut self, names: Vec<String>, component: Option<String>) -> Result<Outcome> {
        let mut images = self.take_references(&names)?;
        let id = self.new_root_id(None)?;
        let shared = component.is_some();
        let label = component.or_else(|| (images.len() == 1).then(|| images[0].material.clone()));
        let mut object = self.placement_record(id, label, [0.;3], "Group", None)?;
        if images.iter().all(|image| image.layer == images[0].layer) {
            object.layer = layer_label(&images[0].layer);
        } else {
            self.require_default_layer()?;
            object.layer = None;
        }
        let origin = super::geometry::precise_point(images[0].origin, "Check the picture origin.")?;
        object.translation = Some(origin);
        if shared {
            object.prototype_id = Some(object.id.clone());
        }
        let transform = formo_api::Placement { origin, frame: Orientation::from(&object).rows() };
        let single = images.len() == 1;
        for image in &mut images {
            let original = image.corners();
            // FM 37 requires the single picture to sit exactly at the local origin.
            image.origin = if single { [0.; 3] } else {
                std::array::from_fn(|i| image.origin[i] - origin[i])
            };
            if image.placed(&transform)?.corners() != original || !image.valid(image.size()) || !image.precise_corners() {
                return fail("precision", "Keep the original picture corners in the group.");
            }
        }
        let mesh = Mesh::from_pictures(images);
        placed(mesh.extent(), origin, (&object).into())?;
        Ok(self.add_root(Creation { object, mesh: Some(mesh), container: None }).outcome())
    }

    fn ungroup_reference(&mut self, id: String) -> Result<Outcome> {
        let object = self.writable(Target::Id { id: id.clone() })?;
        let owner = object.prototype_id.as_deref().unwrap_or(&id);
        let images = self.host.pictures(owner).ok_or_else(||
            Failure::new("reference_image", "Select a picture group."))?;
        if images.iter().any(|image| image.face_me) {
            return fail("reference_image", "Keep camera-facing pictures grouped.");
        }
        let pose = formo_api::Placement {
            origin: object.translation.ok_or_else(|| Failure::new("placement", "Choose a placed picture."))?,
            frame: Orientation::from(&object).linear(),
        };
        let mut rows = self.host.reference_images().unwrap_or_default().to_vec();
        if rows.len() + images.len() > super::textures::Reference::MAX_COUNT {
            return fail("limit", "Too many placed pictures.");
        }
        // Count all newly named tiles together, sharing the immutable pixels.
        let mut pending = None;
        for source in images {
            self.writable_layer(&source.layer)?;
            let mut image = source.placed(&pose)?;
            if rows.iter().any(|row| row.material == image.material) {
                let prefix: String = image.material.chars().take(112).collect();
                let key = (2..=257).map(|i| format!("{prefix} ({i})"))
                    .find(|key| matches!(self.material(key), Ok(None)))
                    .ok_or_else(|| Failure::new("limit", "Choose another picture name."))?;
                let library = self.host.textures().ok_or_else(|| Failure::new("texture", "Missing library."))?;
                let library = pending.get_or_insert_with(|| library.clone());
                let tile = library.get(&image.material)
                    .ok_or_else(|| Failure::new("texture", "Missing picture."))?.independent_tile();
                let mut material = self.material(&image.material)?
                    .ok_or_else(|| Failure::new("missing_material", "Keep the picture material."))?;
                material.name = key.clone();
                let change = library.add_sample(key.clone(), tile)?;
                library.swap(&mut change.clone());
                self.patch.texture_changes.push(change);
                self.patch.materials.push(material);
                image.material = key;
            }
            rows.push(image);
        }
        self.patch.reference_images = Some(rows);
        self.remove_objects(vec![id])
    }

    fn reviewed_references(&mut self, names: &[String], explode: bool) -> Result<Outcome> {
        if names.len() < 2 {
            return fail("reference_image", "Review at least two different pictures.");
        }
        let images = self.take_references(names)?;
        if !explode {
            let items = images.iter().map(|image| {
                self.material(&image.material)?.ok_or_else(||
                    Failure::new("missing_material", "Keep the reference material."))
            }).collect::<Result<Vec<_>>>()?;
            return Ok(Outcome::Materials { total: items.len(), items });
        }
        // Accumulate new faded tiles against one budget, sharing source pixels.
        let mut library = self.host.textures().cloned()
            .ok_or_else(|| Failure::new("texture", "Missing library."))?;
        let mut items = Vec::with_capacity(images.len());
        for image in images {
            let paint = if image.opacity < 100 {
                let start = self.patch.texture_changes.len();
                let name = self.faded_paint(&image.material, image.opacity, &library)?;
                for change in &self.patch.texture_changes[start..] {
                    library.swap(&mut change.clone());
                }
                name
            } else {
                image.material.clone()
            };
            items.push(self.picture_group(image, &paint)?.object.clone());
        }
        Ok(Outcome::Objects { total: items.len(), items })
    }

    fn picture_group(&mut self, image: super::textures::Reference, paint: &str) -> Result<&Creation> {
        use super::hierarchy::Container;
        let name = image.material.clone();
        let mesh = image.textured_face(paint)?;
        self.charge_mesh_copy(&mesh)?;
        let id = self.new_root_id(None)?;
        let mut root = self.placement_record(id, Some(name), [0.; 3], "", None)?;
        root.layer = layer_label(&image.layer);
        root.translation = Some(super::geometry::precise_point(
            image.origin, "The image origin loses precision.",
        )?);
        root.child_count = 1;
        placed(mesh.extent(), root.translation.unwrap(), (&root).into())?;
        let id = self.child_id()?;
        let mut child = self.placement_record(id, None, [0.; 3], "Mesh", None)?;
        child.layer = None;
        Ok(self.add_root(Creation {
            object: root,
            mesh: None,
            container: Some(Box::new(Container {
                source: None,
                terrain: None,
                text: None,
                children: vec![Creation {
                    object: child,
                    mesh: Some(mesh),
                    container: None,
                }],
            })),
        }))
    }

    fn reference_indices(&self, names: &[String]) -> Result<std::collections::HashSet<usize>> {
        if !(1..=super::textures::Reference::MAX_COUNT).contains(&names.len()) {
            return fail("limit", "Select between 1 and 256 reference images.");
        }
        let mut seen = std::collections::HashSet::new();
        for name in names {
            let index = self.reference_index(name, false)?;
            if !seen.insert(index) {
                return fail("reference_image", "Select each image just once.");
            }
        }
        Ok(seen)
    }

    fn move_references(&mut self, names: &[String], delta: [f64; 3]) -> Result<Outcome> {
        self.update_references(self.reference_indices(names)?, |row, tile| {
            row.translated(delta, tile)
                .ok_or_else(|| Failure::new("precision", "Check the distance and precision at the image corners."))
        })
    }

    pub(super) fn assign_reference_layer(&mut self, names: &[String], layer: &str) -> Result<()> {
        let selected = self.reference_indices(names)?;
        let changed = self.edit_reference_rows(selected, |row, tile| {
            if row.face_me || !row.valid_for_tile(tile) {
                return fail("reference_image", "Select independent placed reference images.");
            }
            Ok(super::textures::Reference { layer: layer.to_owned(), ..row.clone() })
        })?;
        self.patch.attribute_topics.layers |= changed.is_some();
        Ok(())
    }

    fn update_references(
        &mut self,
        indices: std::collections::HashSet<usize>,
        edit: impl Fn(&super::textures::Reference, &super::textures::Tile) -> Result<super::textures::Reference>,
    ) -> Result<Outcome> {
        let Some(mut items) = self.edit_reference_rows(indices, edit)? else {
            return fail("unchanged", "Pictures are unchanged at display precision.");
        };
        Ok(if items.len() == 1 {
            Outcome::Material { material: items.remove(0) }
        } else {
            Outcome::Materials { total: items.len(), items }
        })
    }

    // Keep stacking order. Check the material and tile even for a selected row
    // already on the destination layer, before publishing any replacement.
    fn edit_reference_rows(
        &mut self,
        indices: std::collections::HashSet<usize>,
        edit: impl Fn(&super::textures::Reference, &super::textures::Tile) -> Result<super::textures::Reference>,
    ) -> Result<Option<Vec<Material>>> {
        let mut rows = self.host.reference_images().unwrap_or_default().to_vec();
        let mut items = Vec::with_capacity(indices.len());
        let mut changed = false;
        for (index, row) in rows.iter_mut().enumerate() {
            if !indices.contains(&index) { continue; }
            let name = &row.material;
            let tile = self.host.textures().and_then(|library| library.get(name))
                .ok_or_else(|| Failure::new("reference_image", "Keep the reference texture."))?;
            items.push(self.material(name)?.ok_or_else(||
                Failure::new("missing_material", "Keep the reference material."))?);
            let next = edit(row, tile)?;
            changed |= next.layer != row.layer || next.locked != row.locked || next.corners() != row.corners();
            *row = next;
        }
        if !changed { return Ok(None); }
        self.patch.reference_images = Some(rows);
        Ok(Some(items))
    }

    fn edit_reference(
        &mut self,
        name: &str,
        unlocking: bool,
        edit: impl FnOnce(&mut super::textures::Reference, &super::textures::Tile) -> Result<()>,
    ) -> Result<Outcome> {
        let index = self.reference_index(name, unlocking)?;
        let rows = self.host.reference_images().unwrap_or_default();
        let tile = self.host.textures().and_then(|library| library.get(name))
            .ok_or_else(|| Failure::new("reference_image", "Keep the reference texture."))?;
        let material = self.material(name)?.ok_or_else(|| {
            Failure::new("missing_material", "Keep the reference material.")
        })?;
        let mut placed = rows.to_vec();
        edit(&mut placed[index], tile)?;
        self.patch.reference_images = Some(placed);
        Ok(Outcome::Material { material })
    }

    // Resolve once for all targets. A reference's only copy of the original
    // pixels must never change when the model receives faded paint.
    fn reference_paint(&mut self, source: &str, percent: u8) -> Result<String> {
        if let Some((old, opacity, name)) = &self.sampled_reference {
            if old != source || percent != *opacity {
                return fail("reference_image", "Use one reference sample per stroke.");
            }
            return Ok(name.clone());
        }
        let library = self.host.textures().ok_or_else(|| Failure::new("texture", "Missing library."))?;
        let name = self.faded_paint(source, percent, library)?;
        self.sampled_reference = Some((source.to_owned(), percent, name.clone()));
        Ok(name)
    }

    fn faded_paint(&mut self, source: &str, percent: u8, library: &super::textures::Library) -> Result<String> {
        let rows = self.host.reference_images().unwrap_or_default();
        if !(5..100).contains(&percent)
            || !rows.iter().any(|r| r.material == source && r.opacity == percent)
        {
            return fail("reference_image", "Sample the current reference again.");
        }
        let tile = library.get(source).ok_or_else(|| Failure::new("texture", "Missing pixels."))?;
        let faded = tile.faded(percent)?;
        let prefix: String = source.chars().take(104).collect();
        for i in 1..=256 {
            let mut key = format!("{prefix} · {percent}%");
            if i > 1 {
                key.push_str(&format!(" ({i})"));
            }
            if let Some(existing) = self.material(&key)? {
                if existing.rgb != Some([255; 3])
                    || rows.iter().any(|r| r.material == key)
                    || !library.get(&key).is_some_and(|t| {
                        t.pixels == faded.pixels && t.metres == faded.metres && t.rgba == faded.rgba
                    })
                {
                    continue;
                }
            } else {
                self.patch.texture_changes.push(library.add_sample(key.clone(), faded)?);
                self.patch.materials.push(Material { name: key.clone(), rgb: Some([255; 3]) });
            }
            return Ok(key);
        }
        fail("limit", "Use another reference image name.")
    }

    pub fn step(&mut self, mut step: Step, next: Option<&Step>) -> Result<Outcome> {
        if let Step::EditTopology {
            edit: formo_api::TopologyEdit::PaintSample { material, reference_opacity, .. },
            ..
        } = &mut step {
            if let Some(percent) = reference_opacity.take() {
                *material = self.reference_paint(material, percent)?;
            }
        }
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
        if matches!(
            &step,
            Step::EditTopology {
                edit: formo_api::TopologyEdit::EraseElements {
                    keep_shared: false,
                    ..
                },
                ..
            }
        ) {
            self.patch.erased_elements = true;
        }
        let hidden_parts = match &step {
            Step::EditTopology {
                edit:
                    formo_api::TopologyEdit::SetHidden {
                        elements,
                        hidden: true,
                    },
                ..
            } => Some(elements.clone()),
            _ => None,
        };
        let assigns = matches!(
            &step,
            Step::EditTopology {
                edit: formo_api::TopologyEdit::SetAttributes { .. }
                    | formo_api::TopologyEdit::PositionTexture { .. }
                    | formo_api::TopologyEdit::PaintSample { .. },
                ..
            }
        );
        let result = self.execute_step(step, next)?;
        if let Outcome::TopologyChanged {
            object,
            change,
            handle,
        } = &result
        {
            if let Some(elements) = hidden_parts {
                self.patch.hidden_parts.push((handle.clone(), elements));
            }
            let owner = self.patch.family.as_deref().map_or_else(
                || object.prototype_id.as_deref().unwrap_or(&object.id),
                |link| link.key(),
            );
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
                let map = self.patch.vertex_maps.entry(owner.to_owned()).or_default();
                super::topology::transfer_vertices(map, change)?;
            }
        }
        Ok(result)
    }

    fn transform_guide(
        &mut self,
        index: usize,
        copy: bool,
        transform: impl FnOnce(formo_api::ConstructionGuide) -> Result<formo_api::ConstructionGuide>,
    ) -> Result<Outcome> {
        let rows = self
            .host
            .guides()
            .ok_or_else(|| Failure::new("unsupported_host", "Guides require a native document."))?;
        let row = if index < rows.len() {
            self.patch.guide_moves.get(&index).unwrap_or(&rows[index])
        } else {
            self.patch
                .guides
                .get(index - rows.len())
                .ok_or_else(|| Failure::new("guide", "Pick a current guide."))?
        };
        self.writable_layer(row.layer.as_deref().unwrap_or(DEFAULT_LAYER))?;
        let guide = transform(row.clone())?;
        if copy {
            if rows.len() + self.patch.guides.len() >= super::guides::MAX_ROWS {
                return fail("limit", "The document cannot hold more guides.");
            }
            self.patch.guides.push(guide.clone());
            return Ok(Outcome::GuideAdded { guide });
        }
        if index >= rows.len() {
            self.patch.guides[index - rows.len()] = guide.clone();
        } else if rows[index] == guide {
            self.patch.guide_moves.remove(&index);
        } else {
            self.patch.guide_moves.insert(index, guide.clone());
        }
        Ok(Outcome::GuideMoved { index, guide })
    }

    fn guide_layer(&self) -> Result<Option<String>> {
        let existing = self
            .host
            .guides()
            .ok_or_else(|| Failure::new("unsupported_host", "Guides require a native document."))?;
        if existing.len() + self.patch.guides.len() >= super::guides::MAX_ROWS {
            return fail("limit", "The document cannot hold more guides.");
        }
        let layer = self.writable_layer(self.active_layer())?;
        Ok(layer_label(&layer.name))
    }

    fn dimension_layer(&self) -> Result<Layer> {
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
        self.writable_layer(self.active_layer())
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
            Step::DrawCurve {
                alias,
                name,
                points,
                center,
            } => {
                if !H::RIGID_PLACEMENTS {
                    return fail("unsupported_host", "Curves require a native document.");
                }
                let count = points.len() + usize::from(center.is_some());
                if count > self.segments_left as usize {
                    return fail("limit", GEOMETRY_LIMIT);
                }
                let origin = points.first().copied().unwrap_or_default();
                let (mesh, frame) = Mesh::stroke(points, center, scale)?;
                self.segments_left -= count as u32;
                let id = self.new_root_id(alias)?;
                let mut object = self.placement_record(id, name, origin, "Curve", None)?;
                frame.write(&mut object);
                self.insert_placement(object, Some(mesh))
                    .map(Creation::outcome)
            }
            Step::RadialProfile {
                alias,
                name,
                origin,
                radius,
                sides,
                smooth,
                plane,
            } => {
                if !H::RIGID_PLACEMENTS {
                    return fail(
                        "unsupported_host",
                        "Radial profiles require a native document.",
                    );
                }
                if sides > self.segments_left {
                    return fail("limit", GEOMETRY_LIMIT);
                }
                let mesh = Mesh::regular_profile(super::geometry::Radial {
                    radius: radius * scale,
                    sides,
                    smooth,
                    height: 0.,
                })?;
                self.segments_left -= sides;
                let id = self.new_root_id(alias)?;
                let label = if smooth { "Circle" } else { "Polygon" };
                let mut object = self.placement_record(id, name, origin, label, None)?;
                if let Some(plane) = plane {
                    Orientation::on_plane(plane)?.write(&mut object);
                }
                mesh.verify_radial(origin.map(|v| v * scale), Orientation::from(&object))?;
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
                target: Target::Member { root_id, path },
                height,
                reverse,
            } => self.extrude_member(root_id, path, height * scale, reverse),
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
            } => self.edit_geometry(
                target,
                GeometryEdit::Scale(factors, ScalePivot::Anchor(anchor), None),
            ),
            Step::ScaleExact {
                target,
                factors,
                anchor,
                pivot,
            } => self.scale_exact(target, factors, anchor, pivot.map(|p| p.map(|v| v * scale))),
            Step::ScaleAbout {
                target,
                factors,
                pivot,
            } => self.edit_geometry(
                target,
                GeometryEdit::Scale(factors, ScalePivot::World(pivot.map(|v| v * scale)), None),
            ),
            Step::SetHeight { target, height } => {
                self.edit_geometry(target, GeometryEdit::Height(height * scale))
            }
            Step::SetComponentHeight {
                target,
                expected,
                height,
            } => self.set_component_height(target, expected, height * scale),
            Step::MakeUnique { target } => self.make_unique(target),
            Step::MakeUniqueMember {
                path,
                id,
                expected,
                name,
            } => self.make_unique_member(path, id, expected, name),
            Step::CopyElements {
                target,
                expected,
                elements,
                alias,
            } => self.copy_elements(target, expected, elements, alias),
            Step::ComponentElements { name, selections } => {
                self.component_elements(name, selections)
            }
            Step::GroupElements {
                name,
                whole,
                selections,
            } => self.group_elements(name, whole, selections),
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
            Step::ChangeAxes {
                target,
                origin,
                red,
                green,
                instances,
            } => self.change_axes(target, origin, red, green, instances),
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
            Step::PlaceMember { path } => self.place_member(path),
            Step::GroupMembers {
                path,
                name,
                selections,
            } => self.group_members(path, name, selections),
            Step::ComponentMembers {
                path,
                name,
                selections,
            } => self.component_members(path, name, selections),
            Step::UngroupMember { path, id } => self.ungroup_member(path, id),
            Step::Terrain { edit } => self.terrain(edit),
            Step::SolidText {
                settings,
                glyphs,
                origin,
                normal,
                replace,
            } => self.solid_text(settings, glyphs, origin, normal, replace),
            Step::SolidTools { operation, ids } => self.solid_tools(operation, ids),
            Step::ReparentObjects { path, ids, destination } => {
                let plan = self.host.plan_relocation(path, ids, destination, |item, mesh| {
                    self.control.check()?;
                    if !self.allowed(&item.into()) {
                        return fail("locked", "Keep hidden or locked members in place.");
                    }
                    self.check_mesh_labels(mesh)
                })?;
                let result = Outcome::Reparented {
                    parent: plan.parent_change(),
                    ids: plan.members.clone(),
                };
                self.patch.attribute_topics.materials |= plan.material_change;
                self.patch.relocation = Some(Box::new(plan));
                Ok(result)
            }
            Step::GroupObjects { ids, name } => self.group_objects(ids, name),
            Step::Ungroup { id } => self.ungroup(id),
            Step::RemoveObjects { ids } | Step::RemoveSelectedRoots { ids } => {
                self.remove_objects(ids)
            }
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
            Step::LayerFolders => self.list_layer_folders(),
            Step::EditLayerFolder { edit } => self.edit_layer_folder(edit),
            Step::SetLayerPrint { layers, printable } => self.set_layer_print(layers, printable),
            Step::ImportLayerTemplate { text } => self.import_layer_template(&text),
            Step::SetProjectBrick { layer, size } => self.set_project_brick(&layer, size),
            Step::RemoveLayer { name, into } => {
                if name == DEFAULT_LAYER {
                    return fail("default_layer", "Keep the default layer.");
                }
                if name == into {
                    return fail("layer_merge", "Choose a different destination layer.");
                }
                self.writable_layer(&name)?;
                let layer = self.writable_layer(&into)?;
                let host = self.host;
                let (Some(book), Some(cuts)) = (host.scenes(), host.cuts()) else {
                    return fail("unsupported", "Merge layers in a native document.");
                };
                let merge = host.plan_layer_merge(&name, &into)?;
                self.control.check()?;
                self.patch.resource_rename = Some(Box::new(merge));
                self.patch.scenes = book.without_layer(&name, self.control)?;
                if cuts.iter().any(|s| s.layer.as_ref() == Some(&name)) {
                    let mut rows = cuts.to_vec();
                    for cut in rows.iter_mut().filter(|s| s.layer.as_ref() == Some(&name)) {
                        cut.layer = layer_label(&into);
                    }
                    super::cuts::validate(&rows)?;
                    self.patch.sections = Some(rows);
                }
                if self.active_layer() == name {
                    self.switch_layer(into.clone());
                }
                Ok(Outcome::Layer { layer, active: self.active_layer() == into })
            }
            Step::RenameLayer { name: old, new_name } => {
                let new = name(new_name)?;
                let mut layer = self.writable_layer(&old)?;
                if old == DEFAULT_LAYER {
                    return fail("default_layer", "The default layer has a fixed name.");
                }
                if self.layer(&new)?.is_some() {
                    return fail("layer_exists", "Choose a different, unused layer name.");
                }
                let rename = self.host.plan_resource_rename(super::document::ResourceKind::Layer, &old, &new)?;
                self.patch.resource_rename = Some(Box::new(rename));
                self.patch.scenes = self.host.scenes().and_then(|s| s.rename_layer(&old, &new));
                if let Some(cuts) = self.host.cuts() {
                    if cuts.iter().any(|s| s.layer.as_ref() == Some(&old)) {
                        let mut rows = cuts.to_vec();
                        for row in rows.iter_mut().filter(|s| s.layer.as_ref() == Some(&old)) {
                            row.layer = Some(new.clone());
                        }
                        self.patch.sections = Some(rows);
                    }
                }
                let active = self.active_layer() == old;
                if active {
                    self.switch_layer(new.clone());
                }
                layer.name = new;
                Ok(Outcome::Layer { layer, active })
            }
            Step::DefineLayer { name: label } => {
                Ok(Outcome::Layer {
                    layer: self.define_layer(label)?,
                    active: false,
                })
            }
            op @ (Step::SetLayerColor { .. }
            | Step::SetLayerRgb { .. }
            | Step::SetLayerOpacity { .. }) => {
                let channel = |v: u8| f64::from(v) / 255.;
                let (name, [r, g, b], a) = match op {
                    Step::SetLayerColor { name, rgba } => {
                        let [r, g, b, a] = rgba.map(channel);
                        (name, [r, g, b], a)
                    }
                    Step::SetLayerRgb { name, rgb } => {
                        let prior = self.writable_layer(&name)?.color;
                        (name, rgb.map(channel), prior.map_or(1., |c| c.rgba()[3]))
                    }
                    Step::SetLayerOpacity { name, alpha, fallback_rgb } => {
                        let rgb = self.writable_layer(&name)?.color.map_or_else(
                            || fallback_rgb.map(channel),
                            |color| {
                                let [r, g, b, _] = color.rgba();
                                [r, g, b]
                            },
                        );
                        (name, rgb, channel(alpha))
                    }
                    _ => unreachable!(),
                };
                let color = if a == 1. {
                    formo_api::LayerColor::Rgb([r, g, b])
                } else {
                    formo_api::LayerColor::Rgba([r, g, b, a])
                };
                self.set_layer_color(name, Some(color))
            }
            Step::SetLayerFaceOpacity { name, opacity } => {
                if self.host.cuts().is_none() {
                    return fail("unsupported", "Edit layer face opacity in a native document.");
                }
                if !Layer::valid_opacity(opacity) {
                    return fail("layer_opacity", "Use a face opacity between 0.1 and 1.");
                }
                let before = self.writable_layer(&name)?;
                let mut layer = before.clone();
                layer.opacity = opacity;
                self.record_layer(before, layer)
            }
            Step::ResetLayerColor { name } => self.set_layer_color(name, None),
            Step::SetLayerPen { name, pen, mm } => {
                if self.host.layer_tree().is_none() {
                    return fail("unsupported", "Edit layer pen widths in a native document.");
                }
                if mm.is_some_and(|v| !Layer::valid_pen_mm(v)) {
                    return fail("layer_pen", "Use 0.05 to 5 mm with at most three decimal places.");
                }
                let before = self.writable_layer(&name)?;
                let mut layer = before.clone();
                match pen {
                    formo_api::LayerPen::Normal => layer.lineweight = mm,
                    formo_api::LayerPen::Cut => layer.cut_weight = mm,
                }
                self.record_layer(before, layer)
            }
            Step::RemoveLin { name, layers } => {
                let Some((original, current)) = self.host.line_types() else {
                    return fail("unsupported", "Edit line types in a native document.");
                };
                let affected: Vec<_> = current
                    .iter()
                    .filter(|layer| layer.lin.as_deref() == Some(name.as_str()))
                    .collect();
                if !original.custom.contains_key(&name)
                    || !affected.iter().map(|l| &l.name).eq(&layers)
                {
                    return fail("conflict", "Confirm the current line type and its layers again.");
                }
                if affected.iter().any(|l| !l.writable()) {
                    return fail("layer", "Show and unlock all layers using this line type first.");
                }
                let mut next = original.clone();
                next.custom.remove(&name);
                self.patch.lines = Some(next);
                for before in affected {
                    let mut after = before.clone();
                    after.lin = None;
                    after.linetype = formo_api::LineType::Continuous;
                    self.record_layer(before.clone(), after)?;
                }
                Ok(Outcome::LinRemoved { name, layers })
            }
            op @ (Step::SetLineTypeColor { .. } | Step::ResetLineTypeColor { .. }) => {
                let (name, rgb) = match op {
                    Step::SetLineTypeColor { name, rgb } => (name, Some(rgb)),
                    Step::ResetLineTypeColor { name } => (name, None),
                    _ => unreachable!(),
                };
                let source = self.writable_layer(&name)?;
                let Some((original, layers)) = self.host.line_types() else {
                    return fail("unsupported", "Edit line types in a native document.");
                };
                for layer in layers.iter().chain(&self.patch.layers) {
                    let layer = self
                        .patch
                        .layer_changes
                        .get(&layer.name)
                        .map_or(layer, |c| &c.after);
                    if !layer.writable()
                        && layer.linetype == source.linetype
                        && layer.lin == source.lin
                    {
                        return fail("layer","Show and unlock all layers using this line type before changing its color.");
                    }
                }
                let mut next = self.patch.lines.take().unwrap_or_else(|| original.clone());
                next.set_color(&source, rgb)?;
                self.patch.lines = (next != *original).then_some(next);
                Ok(Outcome::LineTypeColor { name, rgb })
            }
            op @ (Step::ImportLin { .. } | Step::DefineLin { .. }) => {
                let Some((original, layers)) = self.host.line_types() else {
                    return fail("unsupported", "Edit line types in a native document.");
                };
                let previous = self.patch.lines.as_ref().unwrap_or(original);
                let previous = &previous.custom;
                let (mut incoming, skipped) = match op {
                    Step::ImportLin { text } => super::lin::parse(&text)?,
                    Step::DefineLin {
                        name,
                        pieces,
                        lettering,
                    } => (
                        super::lin::define(name, pieces, lettering, previous)?,
                        vec![],
                    ),
                    _ => unreachable!(),
                };
                // LIN has no color field. Updates change the dash definition only.
                for (key, item) in &mut incoming {
                    std::sync::Arc::make_mut(item).color = previous.get(key).and_then(|d| d.color);
                }
                for layer in layers.iter().chain(&self.patch.layers) {
                    let layer = self
                        .patch
                        .layer_changes
                        .get(&layer.name)
                        .map_or(layer, |c| &c.after);
                    if !layer.writable()
                        && layer.lin.as_ref().is_some_and(|key| {
                            incoming.contains_key(key) && incoming.get(key) != previous.get(key)
                        })
                    {
                        return fail(
                            "layer",
                            "Show and unlock all layers using this line type before replacing it.",
                        );
                    }
                }
                let names = incoming.keys().cloned().collect();
                let mut next = self.patch.lines.take().unwrap_or_else(|| original.clone());
                next.custom.extend(incoming);
                super::lin::validate(&next.custom)?;
                self.patch.lines = (next != *original).then_some(next);
                Ok(Outcome::LinImported { names, skipped })
            }
            Step::SetLayerLin { name, lin } => {
                let Some((original, _)) = self.host.line_types() else {
                    return fail("unsupported", "Edit line types in a native document.");
                };
                if !self
                    .patch
                    .lines
                    .as_ref()
                    .unwrap_or(original)
                    .custom
                    .contains_key(&lin)
                {
                    return fail("lin", "Select a line type from this project.");
                }
                let before = self.writable_layer(&name)?;
                let mut layer = before.clone();
                layer.linetype = formo_api::LineType::Continuous;
                layer.lin = Some(lin);
                self.record_layer(before, layer)
            }
            Step::SetLayerLinetype { name, linetype } => {
                if self.host.cuts().is_none() {
                    return fail("unsupported", "Edit line types in a native document.");
                }
                let before = self.writable_layer(&name)?;
                let mut layer = before.clone();
                layer.linetype = linetype;
                layer.lin = None;
                self.record_layer(before, layer)
            }
            Step::ImportPat { text } => {
                let Some((original, layers)) = self.host.patterns() else {
                    return fail("unsupported", "Import patterns in a native document.");
                };
                let incoming = super::pat::parse(&text)?;
                let previous = self.patch.patterns.as_ref().unwrap_or(original);
                for layer in layers.iter().chain(&self.patch.layers) {
                    let layer = self
                        .patch
                        .layer_changes
                        .get(&layer.name)
                        .map_or(layer, |c| &c.after);
                    if !layer.writable()
                        && layer.pat.as_ref().is_some_and(|key| {
                            incoming.contains_key(key) && incoming.get(key) != previous.get(key)
                        })
                    {
                        return fail(
                            "layer",
                            "Show and unlock all layers using a pattern before replacing it.",
                        );
                    }
                }
                let names = incoming.keys().cloned().collect();
                let mut next = self
                    .patch
                    .patterns
                    .take()
                    .unwrap_or_else(|| original.clone());
                next.extend(incoming);
                super::pat::validate(&next)?;
                self.patch.patterns = (next != *original).then_some(next);
                Ok(Outcome::PatImported { names })
            }
            Step::SetLayerPat { name, pat, hatch } => {
                let Some((original, _)) = self.host.patterns() else {
                    return fail("unsupported", "Edit patterns in a native document.");
                };
                if hatch.pattern != formo_api::HatchPattern::Pat
                    || !self
                        .patch
                        .patterns
                        .as_ref()
                        .unwrap_or(original)
                        .contains_key(&pat)
                {
                    return fail("pat", "Select an imported PAT pattern in this document.");
                }
                let before = self.writable_layer(&name)?;
                let mut layer = before.clone();
                layer.hatch = super::cuts::checked_hatch(hatch)?;
                layer.pat = Some(pat);
                self.record_layer(before, layer)
            }
            Step::SetLayerHatch { name, hatch } => {
                if hatch.pattern == formo_api::HatchPattern::Pat {
                    return fail("pat", "Use set_layer_pat with an imported pattern name.");
                }
                if self.host.cuts().is_none() {
                    return fail("unsupported", "Edit section hatches in a native document.");
                }
                let before = self.writable_layer(&name)?;
                let mut layer = before.clone();
                layer.pat = None;
                layer.hatch = super::cuts::checked_hatch(hatch)?;
                self.record_layer(before, layer)
            }
            Step::SetLayerState {
                name,
                visible,
                locked,
            } => self.set_layer_state(name, visible, locked),
            Step::AddGuide {
                point,
                origin,
                parallel_to,
                distance,
            } => {
                let guide = super::guides::make(
                    self.guide_layer()?,
                    point,
                    origin,
                    parallel_to,
                    distance,
                    scale,
                )?;
                self.patch.guides.push(guide.clone());
                Ok(Outcome::GuideAdded { guide })
            }
            Step::AddGuideCircle {
                center,
                normal,
                rim,
                radius,
            } => {
                let guide =
                    super::guides::circle(self.guide_layer()?, center, normal, rim, radius, scale)?;
                self.patch.guides.push(guide.clone());
                Ok(Outcome::GuideAdded { guide })
            }
            Step::TranslateGuide { index, delta, copy } => self.transform_guide(index, copy, |g| {
                super::guides::translated(g, delta.map(|v| v * scale))
            }),
            Step::RotateGuide {
                index,
                axis,
                degrees,
                pivot,
                copy,
            } => self.transform_guide(index, copy, |g| {
                super::guides::rotated(g, axis, degrees, pivot.map(|v| v * scale))
            }),
            Step::RemoveGuides { mut indices } => {
                if indices.is_empty() || indices.len() > formo_api::MAX_REMOVALS {
                    return fail("limit", "Confirm between 1 and 255 guides.");
                }
                let guides = self.host.guides().ok_or_else(|| {
                    Failure::new("unsupported_host", "Guides require a native document.")
                })?;
                indices.sort_unstable();
                if indices.windows(2).any(|w| w[0] == w[1]) {
                    return fail("duplicate_target", "Confirm each guide only once.");
                }
                for &i in &indices {
                    let row = guides
                        .get(i)
                        .ok_or_else(|| Failure::new("guide", "Pick a current guide."))?;
                    self.writable_layer(row.layer.as_deref().unwrap_or(DEFAULT_LAYER))?;
                }
                self.patch.guide_removal = Some(super::document::Slots(indices.clone()));
                Ok(Outcome::GuidesRemoved { indices })
            }
            Step::ListGuides { offset, limit } => {
                self.page(offset, limit)?;
                let rows = self.host.guides().ok_or_else(|| {
                    Failure::new("unsupported_host", "Guides require a native document.")
                })?;
                let total = rows.len() + self.patch.guides.len();
                let committed = &rows[offset.min(rows.len())..(offset + limit).min(rows.len())];
                let pending = &self.patch.guides;
                let start = offset.saturating_sub(rows.len()).min(pending.len());
                let end = (offset + limit)
                    .saturating_sub(rows.len())
                    .min(pending.len());
                Ok(Outcome::Guides {
                    total,
                    items: committed
                        .iter()
                        .enumerate()
                        .map(|(i, row)| self.patch.guide_moves.get(&(offset + i)).unwrap_or(row))
                        .chain(&pending[start..end])
                        .cloned()
                        .collect(),
                })
            }
            Step::EditDimension { edit } => {
                let rows = self.host.dimension_rows().ok_or_else(|| {
                    Failure::new("unsupported", "Use a native document for dimension edits.")
                })?;
                let (index, change) = super::dimensions::edit(
                    rows,
                    edit,
                    scale,
                    self.patch.moves_dimensions(),
                    |l| self.writable_layer(l).map(drop),
                )?;
                self.patch.dimension_edit = Some(change);
                Ok(Outcome::DimensionEdited { index })
            }
            Step::EditLeader { edit } => {
                let rows = self.host.leaders().ok_or_else(|| {
                    Failure::new("unsupported", "Use a native document for leader labels.")
                })?;
                let (index, change) =
                    super::leaders::edit(rows, edit, scale, self.active_layer(), |l| {
                        self.writable_layer(l).map(drop)
                    })?;
                self.patch.leader = Some(change);
                Ok(Outcome::LeaderEdited { index })
            }
            Step::SetMemberVisibility { path, ids, hidden } => {
                self.patch.scene_visibility =
                    self.host.set_member_visibility(&path, &ids, hidden)?;
                if hidden {
                    self.patch.hidden_in = Some(path);
                }
                Ok(Outcome::MembersVisibilityChanged { count: ids.len() })
            }
            Step::UnhideObjects { last } => {
                self.patch.scene_visibility = self.host.unhide_objects(last)?;
                Ok(Outcome::ObjectsUnhidden {
                    count: self.patch.scene_visibility.changed.len(),
                })
            }
            Step::EditScene { edit } => {
                let book = self.host.scenes().ok_or_else(|| {
                    Failure::new("unsupported", "Use a native document for scenes.")
                })?;
                let cuts = self
                    .host
                    .cuts()
                    .ok_or_else(|| Failure::new("unsupported", "Cannot read section cuts."))?;
                let (_, layers) = self.host.layers(0, usize::MAX)?;
                self.patch.removes_scene = matches!(
                    edit,
                    formo_api::SceneEdit::Remove { .. }
                        | formo_api::SceneEdit::RemoveFolder { .. }
                        | formo_api::SceneEdit::Watermarks {
                            edit: formo_api::WatermarkEdit::Remove { .. },
                            ..
                        }
                );
                let roots = self
                    .host
                    .scene_roots()
                    .ok_or_else(|| Failure::new("unsupported", "Cannot read scene objects."))?;
                let plan = book.plan(edit, cuts, &layers, roots)?;
                self.patch.scene_visibility = plan.objects;
                self.patch.scenes = plan.book;
                self.patch.pane_style = plan.pane_style;
                self.patch.sections = plan.cuts;
                for (name, visible) in plan.visibility {
                    self.set_layer_state(name, Some(visible), None)?;
                }
                Ok(Outcome::SceneEdited { id: plan.focus })
            }
            Step::EditSection { edit } => {
                use formo_api::SectionEdit;
                let Some(before) = self.host.cuts() else {
                    return fail("unsupported", "Use a native document for section cuts.");
                };
                let destination = match &edit {
                    SectionEdit::Place { .. } => Some((self.active_layer().to_owned(), false)),
                    SectionEdit::AssignLayer { layer, create, .. } => Some((layer.clone(), *create)),
                    _ => None,
                };
                let assigning = matches!(edit, SectionEdit::AssignLayer { .. });
                self.patch.removes_section = matches!(edit, SectionEdit::Remove { .. });
                self.patch.scenes = self
                    .host
                    .scenes()
                    .and_then(|book| book.reveal_section(&edit));
                let (id, rows) = super::cuts::edit_on_layer(before, edit, scale, self.active_layer())?;
                for row in super::cuts::edited_planes(before, &rows, id) {
                    self.writable_layer(row.layer_name())?;
                }
                if let Some((layer, create)) = destination {
                    if create {
                        self.define_layer(layer)?;
                    } else {
                        self.writable_layer(&layer)?;
                    }
                }
                if rows == before && self.patch.scenes.is_none() {
                    if assigning {
                        return Ok(Outcome::SectionEdited { id });
                    }
                    return fail("unchanged", "The section is unchanged.");
                }
                self.patch.section_layer_pick = assigning.then_some(id);
                self.patch.attribute_topics.layers |= assigning;
                if self.patch.removes_section {
                    self.patch.scenes = self.host.scenes().and_then(|book| book.without_cut(id));
                }
                self.patch.sections = Some(rows);
                Ok(Outcome::SectionEdited { id })
            }
            Step::SetNorth { degrees } => {
                let Some(before) = self.host.context().north_deg else {
                    return fail("unsupported", "This host cannot store a north direction.");
                };
                if !degrees.is_finite() {
                    return fail("invalid_request", "Enter a finite angle.");
                }
                // Match the workbench FM bearing precision and (-180, 180] range.
                let micro = ((degrees % 360.) * 1e6).round_ties_even() as i32;
                let micro = (micro + 179_999_999).rem_euclid(360_000_000) - 179_999_999;
                let after = f64::from(micro) / 1e6;
                self.patch.north_deg =
                    (before != after).then_some(formo_api::NorthChange { before, after });
                Ok(Outcome::North { degrees: after })
            }
            Step::GetNorth => {
                let Some(degrees) = self.host.context().north_deg else {
                    return fail("unsupported", "This host cannot read a north direction.");
                };
                Ok(Outcome::North {
                    degrees: self.patch.north_deg.as_ref().map_or(degrees, |c| c.after),
                })
            }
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
            Step::RenameMaterial { name: old, new_name } => {
                let new = name(new_name)?;
                let mut material = self.material(&old)?.ok_or_else(|| {
                    Failure::new("missing_material", "Use an existing document material.")
                })?;
                if self.material(&new)?.is_some() {
                    return fail("material_exists", "Choose a different, unused material name.");
                }
                let rename = self.host.plan_resource_rename(
                    super::document::ResourceKind::Material, &old, &new,
                )?;
                self.patch.resource_rename = Some(Box::new(rename));
                material.name = new;
                Ok(Outcome::Material { material })
            }
            Step::MoveReferenceImage { material, delta } =>
                self.move_references(&[material], delta.map(|x| x * scale)),
            Step::MoveReferenceImages { materials, delta } =>
                self.move_references(&materials, delta.map(|x| x * scale)),
            Step::RotateReferenceImages { materials, pivot, axis, degrees } => {
                let pivot = pivot.map(|x| x * scale);
                self.update_references(self.reference_indices(&materials)?, |row, tile| {
                    row.rotated(pivot, axis, degrees, tile)
                })
            }
            Step::ScaleReferenceImages { materials, anchor, factors } => {
                let indices = self.reference_indices(&materials)?;
                let rows = self.host.reference_images().unwrap_or_default();
                let cage = super::textures::ReferenceBox::from_images(indices.iter().map(|&i| &rows[i]))
                    .ok_or_else(|| Failure::new("scale", "Select at least two pictures."))?;
                self.update_references(indices, |row, _| cage.scaled(row, anchor, factors))
            }
            Step::ScaleReferenceImage { material, anchor, factors } => self.edit_reference(&material, false, |row, _| {
                *row = row.scaled(anchor, factors)?;
                Ok(())
            }),
            Step::RotateReferenceImage { material, pivot, axis, degrees } => self.edit_reference(&material, false, |row, tile| {
                *row = row.rotated(pivot.map(|x| x * scale), axis, degrees, tile)?;
                Ok(())
            }),
            Step::ResizeReferenceImage { material, width } => self.edit_reference(&material, false, |row, tile| {
                let resized = row.resized(width * scale, tile.pixels)
                    .ok_or_else(|| Failure::new("precision", "Check the image width, height and corner precision."))?;
                if resized.corners() == row.corners() {
                    return fail("unchanged", "Reference size is unchanged at display precision.");
                }
                *row = resized;
                Ok(())
            }),
            Step::GroupReferenceImage { material, component } => self.group_references(vec![material], component),
            Step::GroupReferenceImages { materials, component } => self.group_references(materials, component),
            Step::UngroupReferenceImage { id } => self.ungroup_reference(id),
            Step::ExplodeReferenceImages { materials } => self.reviewed_references(&materials, true),
            Step::RemoveReferenceImages { materials } => self.reviewed_references(&materials, false),
            Step::ExplodeReferenceImage { material } => {
                let image = self.detach_reference(&material, false)?;
                let paint = if image.opacity < 100 {
                    self.reference_paint(&material, image.opacity)?
                } else { material };
                Ok(self.picture_group(image, &paint)?.outcome())
            }
            Step::RemoveReferenceImage { material, unlock } => {
                self.detach_reference(&material, unlock)?;
                // Other faces may use this material even after its last placement.
                let material = self.material(&material)?.ok_or_else(|| {
                    Failure::new("missing_material", "Keep the reference material.")
                })?;
                Ok(Outcome::Material { material })
            }
            Step::LockReferenceImages { materials } => {
                if materials.len() < 2 { return fail("reference_image", "Select two or more pictures."); }
                self.update_references(self.reference_indices(&materials)?, |row, _| {
                    Ok(super::textures::Reference { locked: true, ..row.clone() })
                })
            }
            Step::SetReferenceLock { material, locked } => self.edit_reference(&material, !locked, |row, _| {
                row.locked = locked;
                Ok(())
            }),
            Step::SetReferenceOpacity { material, percent } => self.edit_reference(&material, false, |row, _| {
                if !(5..=100).contains(&percent) {
                    return fail("opacity", "Enter a percentage between 5 and 100.");
                }
                if row.opacity == percent {
                    return fail("unchanged", "Reference opacity is unchanged.");
                }
                row.opacity = percent;
                Ok(())
            }),
            Step::PlaceFaceMeImage { name: label, image, origin } => {
                let name = name(label)?;
                let layer = self.active_layer().to_owned();
                self.writable_layer(&layer)?;
                if self.material(&name)?.is_some() {
                    return fail("material_exists", "Choose an unused image name.");
                }
                let [w, h] = image.metres;
                let row = super::textures::Reference {
                    material: name.clone(), layer, opacity: 100, locked: false, face_me: true,
                    origin: [-w / 2., 0., 0.], u: [w, 0., 0.], v: [0., 0., h],
                };
                let library = self.host.textures().ok_or_else(|| Failure::new("texture", "Missing library."))?;
                if !row.valid_figure(image.metres, image.pixels) {
                    return fail("reference_image", "Keep the picture aspect ratio and check its size.");
                }
                let id = self.new_root_id(None)?;
                let object = self.placement_record(id, Some(name.clone()), origin, "Image", None)?;
                let mesh = Mesh::from_pictures(vec![row]);
                placed(mesh.extent(), object.translation.unwrap(), (&object).into())?;
                self.patch.texture_changes.extend(library.change(name.clone(), Some(image))?);
                self.patch.materials.push(Material { name, rgb: Some([255; 3]) });
                Ok(self.add_root(Creation { object, mesh: Some(mesh), container: None }).outcome())
            }
            Step::PlaceReferenceImage { name: label, image, origin, u, v } => {
                let name = name(label)?;
                let layer = self.active_layer().to_owned();
                self.writable_layer(&layer)?;
                let rows = self.host.reference_images().ok_or_else(|| {
                    Failure::new("unsupported", "Use a native document for reference images.")
                })?;
                if rows.len() >= super::textures::Reference::MAX_COUNT {
                    return fail("limit", "Too many reference images.");
                }
                if self.material(&name)?.is_some() {
                    return fail("material_exists", "Choose an unused image name.");
                }
                let metres = |p: [f64; 3]| p.map(|v| v * scale);
                let row = super::textures::Reference {
                    material: name.clone(), layer, opacity: 100, locked: false, face_me: false,
                    origin: metres(origin), u: metres(u), v: metres(v),
                };
                if !row.valid(image.metres) {
                    return fail("reference_image", "Check the image plane, dimensions and location.");
                }
                let library = self.host.textures().ok_or_else(|| {
                    Failure::new("unsupported", "Use a native document for reference images.")
                })?;
                self.patch.texture_changes.extend(library.change(name.clone(), Some(image))?);
                let material = Material { name, rgb: Some([255; 3]) };
                self.patch.materials.push(material.clone());
                let mut placed = rows.to_vec();
                placed.push(row);
                self.patch.reference_images = Some(placed);
                Ok(Outcome::Material { material })
            }
            Step::SetMaterialTexture { name, image } => {
                if self.host.reference_images().is_some_and(|rows| rows.iter().any(|r| r.material == name)) {
                    return fail("reference_image", "Keep the placed image intact. Choose another material.");
                }
                let material = self.material(&name)?.ok_or_else(|| {
                    Failure::new("missing_material", "Use an existing document material.")
                })?;
                let library = self.host.textures().ok_or_else(|| {
                    Failure::new("unsupported", "Use a native document for image textures.")
                })?;
                self.patch.texture_changes.extend(library.change(name, image)?);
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
            Step::AddFixedDimension {
                points,
                offset,
                axis,
            } => {
                let layer = self.dimension_layer()?;
                let line = super::dimensions::fixed(
                    points.map(|p| p.map(|v| v * scale)),
                    offset.map(|v| v * scale),
                    axis,
                    layer.name,
                )?;
                let dimension = Box::new(line.info());
                self.patch.dimensions.push(line);
                Ok(Outcome::FixedDimensionAdded { dimension })
            }
            Step::AddDimension {
                target,
                binding,
                offset,
            } => {
                let layer = self.dimension_layer()?;
                let offset = offset.map(|x| x * scale);
                let mut targets = vec![target];
                if let formo_api::DimensionBinding::BetweenVertices { expected, .. } = &binding {
                    targets.push(expected[1].target()?);
                }
                let (instances, graphs) =
                    self.read_graphs(formo_api::PreviewTargets::Items(targets), None)?;
                let instance = instances
                    .first()
                    .ok_or_else(|| Failure::new("missing", "Select a leaf placement."))?;
                let (line, vertices) = super::dimensions::bind(
                    instance,
                    instances.get(1),
                    &graphs,
                    binding,
                    offset,
                    layer.name,
                )?;
                let dimension = Box::new(line.info());
                self.patch.dimensions.push(line);
                Ok(Outcome::DimensionAdded {
                    handle: instance.handle.clone(),
                    second_handle: instances.get(1).map(|i| i.handle.clone()),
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
                scope: Some(formo_api::ComponentScope::Definition { expected: count }),
                expected: Some(expected),
                edit,
            } if self.edit_family => self.edit_embedded_family(target, count, expected, edit),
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
