// SPDX-License-Identifier: GPL-3.0-or-later
//! A headless document owns its resources, stable identities and history.
//! A batch only retains the records it changed, not a clone of the document.
pub(super) mod array;
pub use array::CopiedSelection;
mod assembly;
mod clipboard;
mod container_candidates;
mod legacy_insert;
pub(super) mod curve_ids;
mod family;
pub use clipboard::{GeometryClip, StarterModel};
pub(super) use family::{Family, FamilyLink};
pub mod display;
mod layer_rename;
pub(super) use layer_rename::{ResourceKind, ResourceRename};
mod layer_usage;
pub use layer_usage::LayerUsage;
mod loose;
mod member_join;
mod member_motion;
mod member_property;
pub(super) use member_join::MemberEdit;
pub(super) use member_property::{MemberProperty, MemberValue};
pub(super) mod members;
mod output;
pub(super) mod redraw;
pub use redraw::ProfileValue;
mod regroup;
mod replacement;
mod split_parts;
pub(super) use replacement::{Replacement, valid_template};
mod relocation;
pub(super) use relocation::Relocation;
mod removal;
pub use removal::GroupRemovalReview;
mod slots;
mod visibility;
use super::{batch::layer_label, fail, Context, Creation, Host, Patch, Result};
use formo_api::{Action, Changes, Failure, Layer, Material, Measurement, Object, DEFAULT_LAYER};
use output::Encoding;
pub(super) use regroup::Regroup;
pub(super) use removal::{ErasedSelection, Removal, SolidPlan};
pub(super) use slots::Slots;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use uuid::Uuid;
pub use visibility::HiddenSelection;

/// The document owns all present placements. Only the matching history entry
/// holds removed objects. The same immutable change list serves readers.
struct HistoryEntry {
    drawing: Option<Box<redraw::Drawing>>,
    copies: Option<Box<array::Copies>>,
    regroup_pick: Option<Box<regroup::RegroupPick>>,
    rotation_pick: Option<Box<redraw::RotationPick>>,
    patch: Patch,
    receipt: super::Receipt,
    alternate_state: u64,
    alternate_bound: usize,
}

pub struct Document {
    // Only the occurrence placed by the new-model template. Clones get fresh IDs.
    initial_figure: Option<String>,
    starters: HashMap<&'static str, String>,
    ctx: Context,
    journal: super::Journal,
    projections: super::analysis::Reuse<std::sync::Weak<super::geometry::WireMesh>>,
    skins: super::topology::SkinCache,
    workbench: Option<super::fm_input::Workbench>,
    curves: super::fm::CurveTable,
    view: display::FileView,
    window: Option<Box<display::Window>>,
    guides: Vec<formo_api::ConstructionGuide>,
    sections: Vec<super::cuts::Section>,
    patterns: super::pat::Library,
    bricks: formo_api::BrickLibrary,
    lines: super::lin::Styles,
    scenes: super::scenes::Book,
    textures: super::textures::Library,
    reference_images: Vec<super::textures::Reference>,
    site: super::survey::Book,
    labels: Vec<super::leaders::Leader>,
    dimensions: Vec<super::dimensions::Dimension>,
    objects: Vec<Creation>,
    kept: Vec<Creation>,
    shared: super::hierarchy::Shared,
    nested: super::hierarchy::NestedMeshes,
    index: HashMap<String, usize>,
    materials: super::Palette,
    layers: Vec<Layer>,
    layer_folders: Vec<formo_api::LayerFolder>,
    plugin_data: super::data::Records,
    // The cursor changes monotonically, but undo can return to a save point.
    history_state: u64,
    // Conservative on-disk size, exchanged with the matching history state.
    fm_bound: usize,
    undo_limit: u16,
    undo: VecDeque<HistoryEntry>,
    redo: Vec<HistoryEntry>,
}

impl Default for Document {
    fn default() -> Self {
        let id = Uuid::new_v4().simple().to_string();
        Self {
            initial_figure: None,
            starters: HashMap::new(),
            workbench: None,
            curves: Default::default(),
            view: display::FileView::default(),
            window: None,
            history_state: 0,
            fm_bound: 1024,
            guides: Vec::new(),
            sections: Vec::new(),
            patterns: Default::default(),
            bricks: Default::default(),
            lines: Default::default(),
            scenes: Default::default(),
            textures: Default::default(),
            reference_images: Vec::new(),
            site: Default::default(),
            labels: Vec::new(),
            dimensions: Vec::new(),
            journal: super::Journal::default(),
            projections: Default::default(),
            skins: Default::default(),
            ctx: Context {
                namespace: id.clone(),
                document_id: id,
                generation: 0,
                active_layer: None,
                north_deg: Some(0.),
                blocked_layers: Default::default(),
                editing_group: false,
                has_dimensions: false,
            },
            objects: Vec::new(),
            kept: Vec::new(),
            shared: Default::default(),
            nested: Default::default(),
            index: HashMap::new(),
            materials: super::Palette::new(),
            layers: vec![Layer::new(DEFAULT_LAYER.into())],
            layer_folders: Vec::new(),
            plugin_data: Default::default(),
            undo_limit: Self::DEFAULT_UNDO_LIMIT,
            undo: VecDeque::new(),
            redo: Vec::new(),
        }
    }
}

impl Document {
    /// New project defaults are initial state, never a synthetic first edit.
    pub fn with_units(settings: formo_api::DocumentUnits) -> Result<Self> {
        if !settings.supported() {
            return fail("document_units", "Invalid document unit or precision.");
        }
        let mut doc = Self::default();
        doc.scenes.document_units = Some(settings);
        let size = doc
            .write_fm_limited(std::io::sink(), super::MAX_NATIVE_FILE_BYTES)
            .map_err(|_| output::too_large())?;
        doc.fm_bound = doc.reserve_stamps(size);
        Ok(doc)
    }

    /// Build an unpublished template with the ordinary placement and FM checks.
    /// As with units, there is no pre-template history or synthetic revision.
    pub fn with_scale_figure(
        units: Option<formo_api::DocumentUnits>,
        name: String,
        image: formo_api::TextureImage,
        origin: [f64; 3],
    ) -> Result<Self> {
        let mut doc = units.map(Self::with_units).transpose()?.unwrap_or_default();
        let control = super::RequestControl::default();
        let mut batch = super::batch::Batch::new(&doc, formo_api::Unit::M, false, &control);
        batch.step(formo_api::Step::PlaceFaceMeImage { name, image, origin }, None)?;
        let (patch, _) = batch.finish();
        doc.initial_figure = Some(patch.created.first().ok_or_else(super::hierarchy::missing)?.object.id.clone());
        doc.stage(patch, true)?;
        Ok(doc)
    }

    /// Only a standalone root may be left out of an inserted model. A
    /// nested figure travels with its group. History can restore the root.
    pub fn initial_figure(&self) -> Option<&str> {
        // Replacing a component can reuse its occurrence ID for a different
        // definition. Only skip an actual template picture, just as FM does.
        self.initial_figure.as_deref().filter(|id| {
            matches!(self.pictures(id), Some([picture]) if picture.face_me)
        })
    }

    pub const DEFAULT_UNDO_LIMIT: u16 = 200;

    /// Session preference, never serialized. Zero retains all steps. Keep
    /// redo available and reapply the limit as each whole batch returns.
    pub fn set_undo_limit(&mut self, steps: u16) {
        self.undo_limit = steps;
        self.trim_undo();
    }

    fn trim_undo(&mut self) {
        let limit = usize::from(self.undo_limit);
        if limit > 0 && self.undo.len() > limit {
            self.undo.drain(..self.undo.len() - limit);
        }
    }

    /// Endpoint bindings at the same row index as the current drawing.
    pub fn dimension_bindings(&self, index: usize) -> Option<[bool; 2]> {
        self.dimensions
            .get(index)
            .map(super::dimensions::Dimension::bound)
    }

    /// Root occurrence and first-use vertex ordinal of each attached end.
    /// Like the drawing, these are valid only at the observed revision.
    pub fn dimension_targets(&self,index:usize)->Option<[Option<(&str,usize)>;2]> {
        self.dimensions.get(index).map(super::dimensions::Dimension::targets)
    }

    pub fn labels(&self) -> &[super::leaders::Leader] {
        &self.labels
    }

    pub fn textures(&self) -> &super::textures::Library {
        &self.textures
    }
    pub fn reference_images(&self) -> &[super::textures::Reference] {
        &self.reference_images
    }
    pub fn survey_book(&self) -> &super::survey::Book {
        &self.site
    }
    fn check_site_links(&self) -> Result<()> {
        for route in &self.site.routes {
            if let Some(id)=&route.terrain_id{
                if self.index.get(id).and_then(|&i|self.objects[i].container.as_ref()).and_then(|c|c.terrain).is_none(){
                    return fail("object_in_use","Keep the profiled terrain at the root or remove its profiles first.");
                }
            }
        }
        Ok(())
    }
    /// Only explicit object hides in the current undo stack count. Ignore
    /// retired IDs and already visible members, including partial restores.
    fn last_hidden_objects(&self) -> std::collections::HashSet<&String> {
        let hidden: std::collections::HashSet<_> = super::hierarchy::walk(&self.objects)
            .filter(|row| row.object.hidden)
            .map(|row| &row.object.id)
            .collect();
        if hidden.is_empty() {
            return hidden;
        }
        for entry in self.undo.iter().rev() {
            let batch: std::collections::HashSet<_> = entry
                .patch
                .edited
                .iter()
                .filter(|edit| {
                    !edit.before.hidden && edit.after.hidden && hidden.contains(&edit.after.id)
                })
                .map(|edit| &edit.after.id)
                .collect();
            if !batch.is_empty() {
                return batch;
            }
        }
        Default::default()
    }

    pub fn can_unhide_last(&self) -> bool {
        !self.last_hidden_objects().is_empty()
    }

    // Only an event from this live receipt can resolve session-local
    // subelement indices. A matching revision by itself is insufficient.
    fn live_history_entry(&self, event: &formo_api::Event) -> Option<&HistoryEntry> {
        if event.revision != self.ctx.revision() {
            return None;
        }
        let entry = match event.action {
            Action::Undo => self.redo.last()?,
            Action::Apply | Action::Redo => self.undo.back()?,
            _ => return None,
        };
        let receipt = &entry.receipt;
        let matches = match event.action {
            Action::Apply => receipt.applied == event.revision && event.replay_of.is_none(),
            _ => event.replay_of.as_ref() == Some(&receipt.applied),
        };
        let original = if event.action == Action::Undo {
            receipt.reverse.upgrade()?
        } else {
            Arc::clone(&receipt.forward)
        };
        (matches && Arc::ptr_eq(&original, &event.changes)).then_some(entry)
    }

    /// Resolve the pane side of a just-committed workbench event while the
    /// session still owns the document. Preview, no-op and stale replies have
    /// no transition. A pane remains live in the host, including while hidden.
    pub fn committed_pane_style(
        &self,
        event: &formo_api::Event,
    ) -> Option<(usize, formo_api::SceneStyle)> {
        let action = event.action;
        if !event.changes.scenes_changed
            || event.revision != self.ctx.revision_at(self.ctx.generation)
        {
            return None;
        }
        let entry = match action {
            Action::Undo => self.redo.last()?,
            Action::Apply | Action::Redo => self.undo.back()?,
            _ => return None,
        };
        let change = entry.patch.pane_style.as_ref()?;
        Some((
            change.pane,
            if action == Action::Undo {
                change.before
            } else {
                change.after
            },
        ))
    }

    pub fn scenes(&self) -> &super::scenes::Book {
        &self.scenes
    }

    pub fn sections(&self) -> &[super::cuts::Section] {
        &self.sections
    }

    pub fn layer_folders(&self) -> &[formo_api::LayerFolder] {
        &self.layer_folders
    }

    /// Source and destination of the next redo, if it removes a layer.
    /// Bind a new confirmation to the current revision before replay.
    pub fn pending_layer_removal(&self) -> Option<(&str, &str)> {
        self.redo.last()?.patch.resource_rename.as_ref()?.layer_merge()
    }

    /// Project masonry sizes, separate from explicit layer overrides.
    pub fn brick_library(&self) -> &formo_api::BrickLibrary {
        &self.bricks
    }

    /// Export the current layer standard without changing document history.
    pub fn export_layer_template(&self) -> Result<String> {
        super::layer_template::export(&self.layers, &self.layer_folders, &self.lines, &self.bricks)
    }

    /// Export project line types in paper millimetres without changing history.
    pub fn export_lin(&self) -> Result<String> {
        super::lin::export(&self.lines.custom)
    }

    /// Export line-based defaults and project patterns without editing the document.
    pub fn export_pat(&self) -> Result<String> {
        super::pat::export(&self.patterns)
    }

    pub fn status(&self) -> formo_api::Reply {
        self.ctx.reply()
    }

    pub fn execute(
        &mut self,
        access: super::Access,
        request: formo_api::Request,
    ) -> formo_api::Reply {
        super::execute(self, access, request)
    }

    pub fn execute_json(&mut self, access: super::Access, request: &[u8]) -> formo_api::Reply {
        super::execute_json(self, access, request, formo_api::EventEntry::Native)
    }

    /// Plan on this document's normal overlay. Cancellation and publication
    /// race exactly once, before any change to the model, history or journal.
    pub fn execute_controlled(
        &mut self,
        access: super::Access,
        request: formo_api::Request,
        control: &super::RequestControl,
    ) -> formo_api::Reply {
        self.execute_from(access, request, control, &formo_api::EventSource::default())
    }

    /// Only a trusted embedding host may label a call. Never deserialize
    /// this argument from the recipe or from a guest-provided object.
    pub fn execute_from(
        &mut self,
        access: super::Access,
        request: formo_api::Request,
        control: &super::RequestControl,
        source: &formo_api::EventSource,
    ) -> formo_api::Reply {
        super::execute_controlled(self, access, request, control, source)
    }

    fn publish_resources(&mut self, patch: &mut Patch, forward: bool) {
        if let Some(folders) = &mut patch.layer_folders {
            std::mem::swap(&mut self.layer_folders, folders);
        }
        if let Some(rename) = &patch.resource_rename {
            rename.apply(self, forward);
        }
        if patch.layer_changes.is_empty() {
            return;
        }
        for layer in &mut self.layers {
            if let Some(change) = patch.layer_changes.get(&layer.name) {
                let state = if forward {
                    &change.after
                } else {
                    &change.before
                };
                layer.visible = state.visible;
                layer.locked = state.locked;
                layer.printable = state.printable;
                layer.folder.clone_from(&state.folder);
                layer.hatch = state.hatch;
                layer.linetype = state.linetype;
                layer.lin.clone_from(&state.lin);
                layer.pat.clone_from(&state.pat);
                layer.color = state.color;
                layer.opacity = state.opacity;
                layer.lineweight = state.lineweight;
                layer.cut_weight = state.cut_weight;
                if layer.writable() {
                    self.ctx.blocked_layers.remove(&layer.name);
                } else {
                    self.ctx.blocked_layers.insert(layer.name.clone());
                }
            }
        }
    }

    // Native objects reference palette entries by name. Only the file
    // boundary expands these references to the IGZ container stamps.
    fn swap_colors(&mut self, patch: &mut Patch) {
        for (name, change) in &mut patch.colors {
            let next = change
                .exchange
                .take()
                .unwrap_or_else(|| crate::paint::normalized(change.after));
            change.exchange = Some(std::mem::replace(&mut self.materials[name], next));
        }
    }

    fn swap_definitions(&mut self, patch: &mut Patch) {
        if patch.family.is_some() {
            self.swap_family(patch);
            return;
        }
        for (owner, mesh) in &mut patch.definitions {
            let current = self.objects[self.index[owner]]
                .mesh
                .as_mut()
                .expect("resolved definition");
            std::mem::swap(current, mesh);
        }
    }

    // Geometry edits cannot be mixed with regrouping. The route was
    // checked at planning time and remains valid while this is the top undo.
    fn publish_geometry(&mut self, patch: &Patch, forward: bool) {
        for (id, change) in &patch.geometry {
            let entry = if let Some(path) = patch.member_paths.get(id) {
                let mut node = &mut self.objects[self.index[&path[0]]];
                for uid in &path[1..] {
                    node = node
                        .container
                        .as_mut()
                        .expect("validated parent")
                        .children
                        .iter_mut()
                        .find(|c| &c.object.id == uid)
                        .expect("validated child");
                }
                node
            } else {
                &mut self.objects[self.index[id]]
            };
            if let Some(frames) = &patch.member_frame {
                frames[usize::from(forward)].write(&mut entry.object);
            }
            if let Some(fork) = patch.member_forks.get(id) {
                entry.object.prototype_id = Some(if forward {
                    id.clone()
                } else {
                    fork.embedded.clone()
                });
                if !forward && fork.embedded != *id {
                    entry.mesh = None;
                    continue;
                }
            }
            entry.mesh = Some(if forward {
                change.after.clone()
            } else {
                change.before.clone()
            });
        }
    }

    // Exact group scaling is an isolated edit. All descendants keep their
    // IDs and their original definition order through undo and redo.
    fn swap_replaced_group(&mut self,patch:&mut Patch) {
        if let Some(next) = &mut patch.piece_swap {
            let index = self.index[&next.object.id];
            std::mem::swap(&mut self.objects[index], next);
        }
        if patch.replaced_group.is_some(){
            let index=self.index[&patch.edited[0].before.id];
            std::mem::swap(&mut self.objects[index].container,&mut patch.replaced_group);
        }
    }

    fn forward(&mut self, patch: &mut Patch) {
        if let Some(map) = &mut patch.previous_starters {
            std::mem::swap(&mut self.starters, map);
        }
        if let Some(delta) = &mut patch.curve_delta {
            delta.swap(&mut self.curves);
        }
        self.swap_replaced_group(patch);
        if let Some((at, _)) = patch.placed_template.as_deref() {
            self.kept.remove(*at);
        }
        if let Some(plan) = &mut patch.replacement {
            plan.apply(self, true);
        }
        if let Some(plan) = &mut patch.relocation {
            plan.apply(self, true);
        }
        if patch.regroup.as_ref().is_some_and(|p| p.path.is_empty()) {
            Regroup::apply_all(self, patch, true);
        }
        if let Some(removal) = &mut patch.removal {
            removal.take(self);
        }
        super::data::swap(&mut self.plugin_data, &mut patch.plugin_data);
        self.materials.extend(patch.materials.iter().map(|m| {
            let rgb = m.rgb.expect("DefineMaterial always supplies RGB channels");
            (m.name.clone(), crate::paint::normalized(rgb))
        }));
        self.layers.extend_from_slice(&patch.layers);
        self.publish_resources(patch, true);
        self.swap_colors(patch);
        if let Some(edit) = &mut patch.dimension_edit {
            edit.toggle(&mut self.dimensions);
            if matches!(edit, super::dimensions::Change::Remove { .. }) {
                self.ctx.has_dimensions = self
                    .dimensions
                    .iter()
                    .any(|row| row.path_ids().next().is_some());
            }
        }
        if let Some(change) = &mut patch.leader {
            change.toggle(&mut self.labels);
        }
        for c in &mut patch.texture_changes {
            self.textures.swap(c);
        }
        if let Some(rows) = &mut patch.reference_images {
            std::mem::swap(&mut self.reference_images, rows);
        }
        if let Some(rows) = &mut patch.site {
            std::mem::swap(&mut self.site, rows);
        }
        if let Some(property) = &mut patch.member_property {
            property.swap(self);
        }
        patch.scene_visibility.toggle(&mut self.objects);
        if let Some(book) = &mut patch.scenes {
            std::mem::swap(&mut self.scenes, book);
        }
        if let Some(lines) = &mut patch.lines {
            std::mem::swap(&mut self.lines, lines);
        }
        if let Some(patterns) = &mut patch.patterns {
            std::mem::swap(&mut self.patterns, patterns);
        }
        if let Some(bricks) = &mut patch.bricks {
            std::mem::swap(&mut self.bricks, bricks);
        }
        if let Some(rows) = &mut patch.sections {
            std::mem::swap(&mut self.sections, rows);
        }
        if let Some(change) = &patch.north_deg {
            self.ctx.north_deg = Some(change.after);
        }
        if let Some(change) = &patch.active_layer {
            self.ctx.active_layer = layer_label(&change.after);
        }
        for edit in &patch.edited {
            self.objects[self.index[&edit.before.id]].object = edit.after.clone();
        }
        self.publish_geometry(patch, true);
        if let Some(plan) = &mut patch.member_edit {
            plan.apply(self, true);
        }
        if let Some(plan) = patch.regroup.as_mut().filter(|p| !p.path.is_empty()) {
            plan.apply(self, true);
        }
        if let Some(joined) = &mut patch.joined {
            joined.take(self);
        }
        for (id, (old, new)) in &patch.forks.links {
            // The original first placement remains an owner. Mesh clones
            // share immutable tessellation until a real geometry edit.
            let mesh = (id == new).then(|| {
                self.objects[self.index[old]]
                    .mesh
                    .clone()
                    .expect("definition")
            });
            let record = &mut self.objects[self.index[id]];
            record.object.prototype_id = Some(new.clone());
            record.mesh = mesh;
        }
        let created = std::mem::take(&mut patch.created);
        self.index.reserve(created.len());
        for (index, c) in created.iter().enumerate() {
            self.index
                .insert(c.object.id.clone(), self.objects.len() + index);
        }
        self.objects.extend(created);
        for handoff in &mut patch.forks.handoffs {
            handoff.apply(&mut self.shared, &mut self.nested);
        }
        for mount in &patch.mounts {
            self.publish_mount(mount);
        }
        self.relink_earlier_instances(&patch.earlier_instances, true);
        self.publish_members(patch, true);
        self.swap_definitions(patch);
        super::dimensions::swap(&mut self.dimensions, patch);
        for (&index, row) in &mut patch.guide_moves {
            std::mem::swap(&mut self.guides[index], row);
        }
        if let Some(slots) = &patch.guide_removal {
            patch.guides = slots.take_rows(&mut self.guides);
        } else if !patch.guides.is_empty() {
            patch.guide_start = Some(self.guides.len());
            self.guides.append(&mut patch.guides);
        }
        if !patch.dimensions.is_empty() {
            patch.dimension_start = Some(self.dimensions.len());
            self.dimensions.append(&mut patch.dimensions);
            self.ctx.has_dimensions = true;
        }
    }

    fn backward(&mut self, patch: &mut Patch, count: usize) {
        if let Some(map) = &mut patch.previous_starters {
            std::mem::swap(&mut self.starters, map);
        }
        if let Some(delta) = &mut patch.curve_delta {
            delta.swap(&mut self.curves);
        }
        self.swap_replaced_group(patch);
        if let Some(removal) = &mut patch.removal {
            removal.restore(self);
        }
        if let Some(joined) = &mut patch.joined {
            joined.restore(self);
        }
        // Inserts always append, and only the top transaction can be undone.
        if let Some(slots) = &patch.guide_removal {
            slots.restore_rows(&mut self.guides, &mut patch.guides);
        } else if let Some(start) = patch.guide_start.take() {
            patch.guides = self.guides.split_off(start);
        }
        if let Some(start) = patch.dimension_start.take() {
            patch.dimensions = self.dimensions.split_off(start);
            self.ctx.has_dimensions = patch.has_anchors;
        }
        super::dimensions::swap(&mut self.dimensions, patch);
        for (&index, row) in &mut patch.guide_moves {
            std::mem::swap(&mut self.guides[index], row);
        }
        self.swap_definitions(patch);
        self.publish_members(patch, false);
        self.relink_earlier_instances(&patch.earlier_instances, false);
        for mount in &patch.mounts {
            self.retract_mount(mount);
        }
        for handoff in patch.forks.handoffs.iter_mut().rev() {
            handoff.undo(&mut self.shared, &mut self.nested);
        }
        super::data::swap(&mut self.plugin_data, &mut patch.plugin_data);
        if count != 0 && patch.regroup.is_none() {
            patch.created = self.objects.split_off(self.objects.len() - count);
            for c in &patch.created {
                self.index.remove(&c.object.id);
            }
        }
        for edit in &patch.edited {
            self.objects[self.index[&edit.before.id]].object = edit.before.clone();
        }
        if let Some(plan) = &mut patch.member_edit {
            plan.apply(self, false);
        }
        self.publish_geometry(patch, false);
        for (id, (old, _)) in &patch.forks.links {
            let record = &mut self.objects[self.index[id]];
            record.object.prototype_id = Some(old.clone());
            record.mesh = None;
        }
        self.materials
            .truncate(self.materials.len() - patch.materials.len());
        if let Some(edit) = &mut patch.dimension_edit {
            edit.toggle(&mut self.dimensions);
            self.ctx.has_dimensions = patch.has_anchors;
        }
        if let Some(change) = &mut patch.leader {
            change.toggle(&mut self.labels);
        }
        for c in &mut patch.texture_changes {
            self.textures.swap(c);
        }
        if let Some(rows) = &mut patch.reference_images {
            std::mem::swap(&mut self.reference_images, rows);
        }
        if let Some(rows) = &mut patch.site {
            std::mem::swap(&mut self.site, rows);
        }
        if let Some(property) = &mut patch.member_property {
            property.swap(self);
        }
        patch.scene_visibility.toggle(&mut self.objects);
        if let Some(book) = &mut patch.scenes {
            std::mem::swap(&mut self.scenes, book);
        }
        if let Some(lines) = &mut patch.lines {
            std::mem::swap(&mut self.lines, lines);
        }
        if let Some(patterns) = &mut patch.patterns {
            std::mem::swap(&mut self.patterns, patterns);
        }
        if let Some(bricks) = &mut patch.bricks {
            std::mem::swap(&mut self.bricks, bricks);
        }
        if let Some(rows) = &mut patch.sections {
            std::mem::swap(&mut self.sections, rows);
        }
        if let Some(change) = &patch.north_deg {
            self.ctx.north_deg = Some(change.before);
        }
        if let Some(change) = &patch.active_layer {
            self.ctx.active_layer = layer_label(&change.before);
        }
        self.swap_colors(patch);
        self.publish_resources(patch, false);
        self.layers.truncate(self.layers.len() - patch.layers.len());
        if let Some((at, row)) = patch.placed_template.as_deref() {
            self.kept.insert(*at, row.clone());
        }
        if let Some(plan) = &mut patch.replacement {
            plan.apply(self, false);
        }
        if let Some(plan) = &mut patch.relocation {
            plan.apply(self, false);
        }
        // Recreate every lifted member before putting it back into the group.
        if patch.regroup.is_some() {
            Regroup::apply_all(self, patch, false);
        }
    }

    /// Native snapshots must round-trip byte for byte. A supported workbench
    /// save can reorder keys and spell matrix numbers differently.
    pub fn from_fm(bytes: &[u8]) -> Result<Self> {
        let scene = super::fm_input::read(bytes)?;
        let mut doc = Self {
            initial_figure: scene.initial_figure,
            workbench: scene.workbench,
            curves: scene.curves,
            view: scene.view,
            guides: scene.guides,
            sections: scene.sections,
            patterns: scene.hatch_patterns,
            bricks: scene.bricks,
            lines: scene.line_types,
            scenes: scene.named_scenes,
            textures: scene.textures,
            reference_images: scene.reference_images,
            site: scene.site,
            labels: scene.text_labels,
            dimensions: scene.dimensions,
            materials: scene.materials,
            layers: scene.layers,
            layer_folders: scene.layer_folders,
            plugin_data: scene.plugin_data,
            objects: scene.objects,
            kept: scene.kept,
            shared: scene.shared,
            nested: scene.nested,
            ..Self::default()
        };
        doc.ctx.namespace = scene.namespace;
        doc.ctx.north_deg = Some(scene.north_deg);
        doc.ctx.active_layer = scene.active_layer;
        doc.ctx.blocked_layers.extend(
            doc.layers
                .iter()
                .filter(|l| !l.writable())
                .map(|l| l.name.clone()),
        );
        if doc
            .ctx
            .active_layer
            .as_ref()
            .is_some_and(|name| doc.ctx.blocked_layers.contains(name))
        {
            return Err(super::fm_input::unsupported());
        }
        for (i, item) in doc.objects.iter().enumerate() {
            if doc.index.insert(item.object.id.clone(), i).is_some() {
                return fail("duplicate_id", "The document has duplicate object IDs.");
            }
        }
        doc.check_site_links()?;
        if !doc.kept.is_empty() || doc.objects.iter().any(|c| c.container.is_some()) {
            let mut ids = std::collections::HashSet::new();
            if super::hierarchy::walk(&doc.objects).chain(&doc.kept)
                .any(|entry| !ids.insert(entry.object.id.as_str()))
            {
                return fail("duplicate_id", "The document has duplicate object IDs.");
            }
        }
        doc.validate_curve_table()?;
        if !doc.dimensions.is_empty() {
            let tree = super::hierarchy::FileTree::new(&doc.objects, &doc.index, &doc.shared);
            doc.ctx.has_dimensions =
                super::dimensions::project(&mut doc.dimensions, &tree, &doc.ctx.namespace, true)?;
        }
        for name in doc.plugin_data.keys().filter_map(|key| {
            key.strip_prefix(super::data::PREFIX)?
                .strip_suffix(super::data::SCHEMA_SUFFIX)
        }) {
            super::batch::Batch::new(
                &doc,
                formo_api::Unit::M,
                true,
                &super::RequestControl::default(),
            )
            .check_record(name, true)?;
        }
        // This proof covers the entire input, including the ordered oriented
        // rings, flags, colors, curve IDs and any fields this version ignores.
        let mut encoded = Vec::with_capacity(bytes.len());
        doc.write_bounded_snapshot(
            &mut encoded,
            Encoding::Open {
                repeated_history: scene.repeated_history,
            },
            &doc.view,
            super::MAX_NATIVE_FILE_BYTES,
        )
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::FileTooLarge => output::too_large(),
            _ => super::fm_input::unsupported(),
        })?;
        if encoded != bytes
            && (doc.workbench.is_none() || !crate::jsondoc::proof::equivalent(bytes, &encoded))
        {
            return Err(super::fm_input::unsupported());
        }
        // Prove every field against the Qt encoding before switching to the
        // native scene table. Its IDs and derived render fields can grow the file.
        let upgrade_pens = doc
            .workbench
            .as_mut()
            .is_some_and(|w| std::mem::take(&mut w.legacy_pens));
        let upgrade_opacity = doc
            .workbench
            .as_mut()
            .is_some_and(|w| w.legacy_opacity.take().is_some());
        let upgrade_print = doc
            .workbench
            .as_mut()
            .is_some_and(|w| std::mem::take(&mut w.legacy_print));
        let upgrade_bricks = doc
            .workbench
            .as_mut()
            .is_some_and(|w| std::mem::take(&mut w.legacy_bricks));
        let upgrade_hatches = doc.workbench.as_mut().is_some_and(|w| std::mem::take(&mut w.legacy_hatch_options));
        let legacy_folders = doc.workbench.as_mut().and_then(|w| w.legacy_layer_folders.take());
        let upgrade_folders = legacy_folders.is_some();
        if let Some(raw) = legacy_folders {
            doc.layer_folders = raw.convert(&doc.layers)?;
        }
        let legacy = doc.workbench.as_mut().and_then(|w| w.legacy_scenes.take());
        let upgrade_scenes = legacy.is_some();
        if let Some(mut legacy) = legacy {
            // Convert only after proving the original fields. One ID space
            // spans planes and boxes. Resolve scene links against the result.
            if legacy.section_planes.is_some() || legacy.section_boxes.is_some() {
                doc.sections = super::cuts::qt::convert(
                    legacy.section_planes.take().unwrap_or_default(),
                    legacy.section_boxes.take().unwrap_or_default(),
                    &doc.layers,
                )
                .map_err(|_| super::fm_input::unsupported())?;
            }
            let mut book = legacy.convert(&doc.ctx.namespace, !doc.sections.is_empty())?;
            book.dimension_style = doc.scenes.dimension_style.take();
            book.validate(&doc.sections, &doc.layers)
                .map_err(|_| super::fm_input::unsupported())?;
            if book.without_retired(&doc.objects).is_some() {
                return Err(super::fm_input::unsupported());
            }
            doc.scenes = book;
        }
        let size = if upgrade_pens
            || upgrade_opacity
            || upgrade_print
            || upgrade_bricks
            || upgrade_hatches
            || upgrade_scenes
            || upgrade_folders
        {
            drop(encoded);
            doc.write_fm_limited(std::io::sink(), super::MAX_NATIVE_FILE_BYTES)
                .map_err(|_| output::too_large())?
        } else {
            encoded.len()
        };
        doc.fm_bound = doc.reserve_stamps(size);
        Ok(doc)
    }

    fn is_container(&self, id: &str) -> bool {
        self.index
            .get(id)
            .is_some_and(|&index| self.objects[index].container.is_some())
    }

    fn local_mesh(&self, owner: &str) -> Result<&super::Mesh> {
        let entry = self.index.get(owner).map(|&i| &self.objects[i]);
        if entry.is_some_and(|c| c.container.is_some()) {
            return fail("placement", "Choose a leaf placement without children.");
        }
        entry
            .and_then(|c| c.mesh.as_ref())
            .ok_or_else(|| Failure::new("document", "Missing local mesh definition."))
    }

    // A committed member is available only after resolving its full path.
    // Never make nested identifiers directly addressable as root objects.
    fn query_mesh<'a>(
        &'a self,
        id: &str,
        member: Option<&'a super::Mesh>,
    ) -> Result<&'a super::Mesh> {
        match member {
            Some(mesh) => Ok(mesh),
            None => self.local_mesh(id),
        }
    }

    /// In-memory representation for inspection and comparisons. File hosts
    /// publish through the bounded writers below, including the active view.
    pub fn export_fm(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(128);
        self.write_snapshot(&mut bytes, Encoding::Current, &self.view)
            .expect("finite native geometry");
        bytes
    }

    /// Write the same ordered snapshot to a caller-supplied buffered sink.
    /// A write failure leaves document state, revision and history untouched.
    pub fn write_fm(&self, writer: impl std::io::Write) -> std::io::Result<()> {
        self.write_fm_limited(writer, super::MAX_NATIVE_FILE_BYTES)
            .map(drop)
    }

    fn write_snapshot(
        &self,
        writer: impl std::io::Write,
        mode: Encoding,
        view: &display::FileView,
    ) -> std::io::Result<()> {
        let mut tree = super::hierarchy::FileTree::new(&self.objects, &self.index, &self.shared);
        tree.repeated_history = matches!(
            mode,
            Encoding::Open {
                repeated_history: true
            }
        );
        let mut dimensions = std::borrow::Cow::Borrowed(self.dimensions.as_slice());
        if self.ctx.has_dimensions
            && (self.ctx.generation != 0 || matches!(mode, Encoding::Pending))
        {
            super::dimensions::project(dimensions.to_mut(), &tree, &self.ctx.namespace, false)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.message))?;
        }
        let snapshot = super::fm::snapshot(
            &self.ctx,
            &tree,
            &self.materials,
            &self.layers,
            &self.layer_folders,
            &dimensions,
            &self.plugin_data,
            super::fm::Presentation {
                initial_figure: self.initial_figure.as_deref(),
                kept: &self.kept,
                guides: &self.guides,
                sections: &self.sections,
                hatch_patterns: &self.patterns,
                bricks: &self.bricks,
                line_types: &self.lines,
                named_scenes: &self.scenes,
                textures: &self.textures,
                reference_images: &self.reference_images,
                site: &self.site,
                text_labels: &self.labels,
                workbench: self.workbench.as_ref(),
                curves: &self.curves,
                view,
            },
        );
        if self.workbench.as_ref().is_some_and(|m| m.plain) {
            serde_json::to_writer_pretty(writer, &snapshot)?;
        } else {
            serde_json::to_writer(writer, &snapshot)?;
        }
        Ok(())
    }
}

impl Document {
    /// Evaluate the private post-batch geometry once. Validation reuses
    /// the same inverse patch as an admission failure, without a revision.
    fn stage(&mut self, mut patch: Patch, apply: bool) -> Result<Patch> {
        if patch
            .created
            .iter()
            .any(|c| self.index.contains_key(&c.object.id))
        {
            return fail("duplicate_id", "A group with this ID already exists.");
        }
        if !patch.forks.sources.is_empty() {
            // Resolve every new definition before publishing any change.
            let origins: HashMap<_, _> = patch
                .created
                .iter()
                .filter_map(|c| {
                    c.mesh
                        .as_ref()
                        .map(|mesh| (c.object.id.clone(), mesh.clone()))
                })
                .chain(
                    patch
                        .geometry
                        .iter()
                        .map(|(id, change)| (id.clone(), change.after.clone())),
                )
                .collect();
            for c in &mut patch.created {
                if let Some(source) = patch.forks.sources.get(&c.object.id) {
                    c.mesh = Some(match origins.get(source) {
                        Some(mesh) => mesh.clone(),
                        None => self.local_mesh(source)?.clone(),
                    });
                }
            }
        }
        if let Some(plan) = &mut patch.member_edit {
            plan.check_component(self)?;
            plan.prepare_removal(self)?;
        }
        if let Some(property) = &patch.member_property {
            property.check_unique(self)?;
        }
        self.prepare_assemblies(&mut patch)?;
        self.prepare_members(&mut patch);
        super::dimensions::prepare(&self.dimensions, &mut patch)?;
        let check_dimensions = patch.moves_dimensions();
        let check_drawing = self.window.is_some() && patch.affects_drawing();
        // Legacy metadata can be preserved verbatim before a style edit.
        // FM 22 reads document units strictly. Reject a lossy promotion
        // before preview or commit until the user replaces those units.
        if patch
            .scenes
            .as_ref()
            .is_some_and(|book| book.edited_dimension_style && book.document_units.is_none())
            && self
                .workbench
                .as_ref()
                .and_then(|m| m.units.as_ref())
                .is_some_and(|units| !units.supported())
        {
            return fail(
                "document_units",
                "Choose supported document units before editing dimension style.",
            );
        }
        let bound = self.next_fm_bound(&patch);
        let count = patch.created.len();
        let budget = self.fm_budget();
        let growth = if !apply && count != 0 && bound > budget {
            patch.preview_id_growth(!self.curves.is_empty() || self.curve_changes(&patch))
        } else {
            0
        };
        // Appending the first curve to an older straight wire can shift
        // IDs of later authored definitions even without moving any rows.
        let acquired_curve = |edit: &super::GeometryChange| {
            !edit.before.has_rims() && edit.after.wire_roles().is_some()
        };
        let lost_curve = |edit: &super::GeometryChange| {
            edit.before.wire_roles().is_some() && !edit.after.has_rims()
        };
        // Extracted children are inserted beside wrapped members rather
        // than necessarily at the end. Count their slots before checking
        // the ordinal of each survivor, but don't compare them to old IDs.
        let extracted = patch
            .regroup
            .as_ref()
            .map_or(&[][..], |p| p.extracted.as_slice());
        let frozen = self.freeze_curves(&patch);
        let rim_order = (frozen.is_none()
            && self.curves.is_empty()
            && (patch
                .geometry
                .values()
                .any(|edit| acquired_curve(edit) || lost_curve(edit))
                || extracted
                    .iter()
                    .any(|row| row.mesh.as_ref().is_some_and(super::Mesh::has_rims))
                || patch.removal.as_ref().is_some_and(|r| r.transfers_links())
                || patch.group_change.is_some()
                || patch.member_edit.is_some()
                || patch
                    .regroup
                    .as_ref()
                    .is_some_and(|p| p.nested || !p.path.is_empty())))
        .then(|| {
            let added = super::hierarchy::walk(&patch.created)
                .chain(extracted)
                .filter(|row| row.mesh.as_ref().is_some_and(super::Mesh::has_rims))
                .map(|row| row.object.id.clone())
                .collect::<std::collections::HashSet<_>>();
            (regroup::rim_order(self), added)
        });
        self.forward(&mut patch);
        if patch.removal.is_some()
            || patch.joined.is_some()
            || patch.regroup.is_some()
            || patch.member_edit.is_some()
            || patch.replaced_group.is_some()
        {
            if let Some(next) = self.scenes.without_retired(&self.objects) {
                let old = std::mem::replace(&mut self.scenes, next);
                patch.scenes.get_or_insert(old);
            }
        }
        let admission = (|| {
            if let Some(frozen) = frozen {
                self.bind_curves(&mut patch, frozen)?;
            }
            self.check_site_links()?;
            if patch.dimension_edit.is_some() && !check_drawing {
                super::dimensions::check_labels(&self.dimensions)?;
            }
            if !patch.texture_changes.is_empty() {
                let names: std::collections::HashSet<_> = patch.texture_changes.iter().map(|c| &c.name).collect();
                // A new picture may bring its own material and pixels. Existing
                // groups must never lose or replace a tile in the same edit.
                let (old, added) = self.objects.split_at(self.objects.len() - count);
                if super::hierarchy::walk(old).chain(&self.kept)
                    .filter_map(|o| o.mesh.as_ref()?.pictures()).flatten()
                    .any(|p| names.contains(&p.material))
                    || super::hierarchy::walk(added).filter_map(|o| o.mesh.as_ref()?.pictures()).flatten()
                        .any(|p| names.contains(&p.material) && !(
                            patch.materials.iter().any(|m| m.name == p.material)
                            && self.textures.get(&p.material).is_some_and(|tile| {
                                if p.face_me {
                                    p.valid_figure(tile.metres, tile.pixels)
                                } else {
                                    p.valid_for_tile(tile)
                                }
                            })
                        ))
                {
                    return fail("reference_image", "Keep the grouped picture texture intact.");
                }
            }
            for change in patch.texture_changes.iter().filter(|c| c.removing) {
                if super::hierarchy::walk(&self.objects).chain(&self.kept)
                    .filter_map(|o| o.mesh.as_ref()?.attributes())
                    .any(|a| {
                        a.faces.iter().any(|f| {
                            f.texture.is_some() && f.material.as_ref() == Some(&change.name)
                                || f.back_texture.is_some()
                                    && f.back_material.as_ref() == Some(&change.name)
                        })
                    })
                {
                    return fail(
                        "texture",
                        "Restore default positions before removing a placed texture.",
                    );
                }
            }
            if rim_order.is_some_and(|(before, mut added)| {
                if let Some(edit) = &patch.member_edit {
                    added.extend(edit.weld.previously_straight().cloned());
                }
                let new = patch
                    .member_edit
                    .as_ref()
                    .map_or(&[][..], |d| d.ids.as_slice());
                // Count the new curve when computing following ordinals,
                // then compare only definitions present before this stroke.
                let removed = patch
                    .member_edit
                    .as_ref()
                    .map(|p| p.removed.as_slice())
                    .unwrap_or_default();
                before
                    .into_iter()
                    .filter(|(id, _)| {
                        !removed.contains(id)
                            && !patch.regroups().any(|group| {
                                group.weld.pairs.iter().any(|[old, _]| old == id)
                            })
                            && !patch.geometry.get(id).is_some_and(lost_curve)
                    })
                    .ne(regroup::rim_order(self).into_iter().filter(|(id, _)| {
                        !new.contains(id)
                            && !added.contains(id)
                            && !patch.geometry.get(id).is_some_and(acquired_curve)
                    }))
            }) {
                return fail(
                    "protected_curve",
                    "The edit would renumber a surviving curve.",
                );
            }
            if check_dimensions {
                let tree =
                    super::hierarchy::FileTree::new(&self.objects, &self.index, &self.shared);
                super::dimensions::move_endpoints(&mut self.dimensions, &tree, &mut patch)?;
            }
            if check_drawing {
                self.window_drawing()?;
            }
            self.admit_fm(bound, budget, growth)
        })();
        if !apply || admission.is_err() {
            self.backward(&mut patch, count);
        }
        let checked = admission?;
        if apply {
            self.fm_bound = checked;
        }
        Ok(patch)
    }
}

impl Host for Document {
    const RIGID_PLACEMENTS: bool = true;
    const CURVE_BINDINGS: bool = true;
    fn lettering(&self, id: &str) -> Result<&Creation> {
        let c = self.root_group(id)?;
        if !c.pristine_text() {
            return fail(
                "text",
                "Choose original lettering without individual edits.",
            );
        }
        let ids = super::hierarchy::walk(std::slice::from_ref(c))
            .map(|row| row.object.id.as_str())
            .collect::<std::collections::HashSet<_>>();
        if self.dimensions.iter().flat_map(|d| d.path_ids()).any(|key| ids.contains(key.as_str())) {
            return fail("object_in_use", "A dimension is attached to the lettering.");
        }
        super::data::check_relocation(self, &self.plugin_data, &ids)?;
        Ok(c)
    }
    fn check_terrain_copy(&self, root: &Creation) -> Result<()> {
        if !std::ptr::eq(self.root_group(&root.object.id)?, root)
            || self.has_nested_instances(&root.object.id)
        {
            return fail("terrain", "Copy independent top-level terrain.");
        }
        // Site profiles stay on the original ID. Never transfer a dimension
        // or plugin reference to a newly generated surface ID.
        let ids = super::hierarchy::walk(std::slice::from_ref(root))
            .map(|row| row.object.id.as_str())
            .collect::<std::collections::HashSet<_>>();
        if self
            .dimensions
            .iter()
            .flat_map(|d| d.path_ids())
            .any(|key| ids.contains(key.as_str()))
        {
            return fail("object_in_use", "A dimension is attached to the terrain.");
        }
        super::data::check_relocation(self, &self.plugin_data, &ids)
    }
    fn scale_group(&self, id: &str) -> Result<&Creation> {
        self.root_group(id)
    }
    fn family(&self, target: &formo_api::Target, expected: usize) -> Result<Family> {
        self.resolve_family(target, expected)
    }
    fn copy_link(
        &self,
        id: &str,
        left: &std::cell::Cell<usize>,
    ) -> Result<Option<super::hierarchy::CopyLink>> {
        self.embedded_copy_link(id, left)
    }
    fn visible_definition<'a>(&'a self, embedded: &'a str) -> Result<&'a str> {
        let stored = self
            .nested
            .get(embedded)
            .ok_or_else(super::hierarchy::missing)?;
        Ok(stored.visible.as_deref().unwrap_or(embedded))
    }
    fn has_nested_instances(&self, owner: &str) -> bool {
        self.shared.contains_key(owner)
    }
    fn can_draw_in(&self, group: &&Creation) -> bool {
        group.mesh.is_none() && group.source_id().is_none() && !group.children().is_empty()
    }
    fn context(&self) -> &Context {
        &self.ctx
    }

    fn plan_relocation(
        &self,
        path: Vec<String>,
        ids: Vec<String>,
        destination: Vec<String>,
        check: impl FnMut(&Object, &super::Mesh) -> Result<()>,
    ) -> Result<Relocation> {
        Relocation::plan(self, path, ids, destination, check)
    }

    fn container_family(&self, id: &str) -> Result<Vec<&Creation>> {
        self.check_container_family(id)
    }

    fn plan_regroup(
        &self,
        path: Vec<String>,
        root: Object,
        ids: Option<Vec<String>>,
        parts: Vec<Creation>,
        allow_groups: bool,
        multi_budget: Option<&std::cell::Cell<usize>>,
        check: impl FnMut(&Object, &super::Mesh) -> Result<()>,
    ) -> Result<Regroup> {
        Regroup::plan(self, path, root, ids, parts, allow_groups, multi_budget, check)
    }

    fn solid_plan(
        &self,
        ids: Vec<String>,
        op: formo_api::SolidOperation,
        check: impl FnMut(&Object, &super::Mesh) -> Result<()>,
        left: &mut usize,
    ) -> Result<SolidPlan> {
        SolidPlan::new(self, ids, op, check, left)
    }

    fn plan_removal(
        &self,
        ids: Vec<String>,
        groups: Option<&[String]>,
        dimensions: Option<&super::dimensions::Change>,
        check: impl FnMut(&super::Mesh) -> Result<()>,
    ) -> Result<Removal> {
        Removal::plan(self, ids, groups, dimensions, check)
    }

    fn history_writes_resources(&self, action: Action) -> bool {
        let entry = match action {
            Action::Undo => self.undo.back(),
            Action::Redo => self.redo.last(),
            _ => None,
        };
        entry.is_some_and(|entry| entry.receipt.writes_resources)
    }

    fn redo_removes_layer(&self) -> bool {
        self.pending_layer_removal().is_some()
    }

    fn redo_removes(&self) -> bool {
        self.redo.last().is_some_and(|e| {
            self.redo_removes_layer()
                || e.patch.removal.is_some()
                || e.patch.guide_removal.is_some()
                || e.patch
                    .group_change
                    .as_ref()
                    .is_some_and(|c| !c.removed.is_empty())
                || matches!(
                    e.patch.dimension_edit,
                    Some(super::dimensions::Change::Remove { .. })
                )
                || e.patch.reference_images.as_ref().is_some_and(|rows| rows.len() < self.reference_images.len())
                || e.patch.removes_section
                || e.patch.removes_scene
                || e.patch.layer_folders.as_ref().is_some_and(|next| {
                    next.len() < self.layer_folders.len()
                })
                || e.patch.texture_changes.iter().any(|c| c.removing)
                || e.patch.lines.as_ref().is_some_and(|next| {
                    next.custom.len() < self.lines.custom.len()
                })
                || e.patch.removes_route
                || e.patch
                    .leader
                    .as_ref()
                    .is_some_and(super::leaders::Change::removing)
                || e.patch.erased_elements
                || e.receipt.array_output.is_some()
        })
    }

    fn dimension_rows(&self) -> Option<&[super::dimensions::Dimension]> {
        Some(&self.dimensions)
    }

    fn leaders(&self) -> Option<&[super::leaders::Leader]> {
        Some(&self.labels)
    }

    fn textures(&self) -> Option<&super::textures::Library> {
        Some(&self.textures)
    }
    fn reference_images(&self) -> Option<&[super::textures::Reference]> {
        Some(&self.reference_images)
    }
    fn site(&self) -> Option<&super::survey::Book> {
        Some(&self.site)
    }
    fn set_member_visibility(
        &self,
        path: &[String],
        ids: &[String],
        hidden: bool,
    ) -> Result<super::scenes::Visibility> {
        self.member_visibility(path, ids, hidden)
    }
    fn unhide_objects(&self, last: bool) -> Result<super::scenes::Visibility> {
        use super::scenes::Visibility;
        let batch = last.then(|| self.last_hidden_objects());
        if batch.as_ref().is_some_and(|ids| ids.is_empty()) {
            return Ok(Visibility::default());
        }
        Visibility::plan(
            &self.objects,
            |o| o.hidden && batch.as_ref().is_some_and(|ids| !ids.contains(&o.id)),
            &[],
            &[],
        )
    }
    fn plan_resource_rename(&self, kind: ResourceKind, old: &str, new: &str) -> Result<ResourceRename> {
        ResourceRename::plan(self, kind, old, new)
    }
    fn plan_layer_merge(&self, old: &str, new: &str) -> Result<ResourceRename> {
        ResourceRename::plan_layer_merge(self, old, new)
    }
    fn scene_roots(&self) -> Option<&[Creation]> {
        Some(&self.objects)
    }
    fn scenes(&self) -> Option<&super::scenes::Book> {
        Some(&self.scenes)
    }
    fn line_types(&self) -> Option<(&super::lin::Styles, &[Layer])> {
        Some((&self.lines, &self.layers))
    }
    fn patterns(&self) -> Option<(&super::pat::Library, &[Layer])> {
        Some((&self.patterns, &self.layers))
    }
    fn project_bricks(&self) -> Option<&formo_api::BrickLibrary> {
        Some(&self.bricks)
    }
    fn cuts(&self) -> Option<&[super::cuts::Section]> {
        Some(&self.sections)
    }

    fn guides(&self) -> Option<&[formo_api::ConstructionGuide]> {
        Some(&self.guides)
    }

    fn dimension_count(&self) -> Option<usize> {
        Some(self.dimensions.len())
    }

    fn list_dimensions(
        &self,
        offset: usize,
        limit: usize,
        bytes: &mut usize,
    ) -> Result<formo_api::Outcome> {
        let total = self.dimensions.len();
        let page = &self.dimensions[offset.min(total)..offset.saturating_add(limit).min(total)];
        super::dimensions::charge_page(page, bytes)?;
        Ok(formo_api::Outcome::Dimensions {
            total,
            items: page.iter().map(|row| row.info()).collect(),
        })
    }

    fn journal(&self) -> &super::Journal {
        &self.journal
    }

    fn journal_mut(&mut self) -> &mut super::Journal {
        &mut self.journal
    }

    fn object(&self, id: &str) -> Result<Option<Object>> {
        Ok(self.index.get(id).map(|&i| self.objects[i].object.clone()))
    }

    fn copy_leaf_mesh(
        &self,
        source: &Object,
        staged: Option<&super::Mesh>,
    ) -> Result<Option<super::Mesh>> {
        if source.prototype_id.is_some() {
            return Ok(None);
        }
        // Staged objects need not exist in the committed index yet.
        let mesh = match staged {
            Some(mesh) => mesh,
            None => self.local_mesh(&source.id)?,
        };
        Ok(Some(mesh.clone()))
    }

    fn objects(&self, offset: usize, limit: usize) -> Result<(usize, Vec<Object>)> {
        Ok((
            self.objects.len(),
            self.objects
                .iter()
                .skip(offset)
                .take(limit)
                .map(|c| c.object.clone())
                .collect(),
        ))
    }

    type Group<'a> = &'a Creation;

    fn root_group(&self, id: &str) -> Result<&Creation> {
        let index = self.index.get(id).ok_or_else(super::hierarchy::missing)?;
        Ok(&self.objects[*index])
    }

    fn mesh_dependencies(
        &self,
        group: &&Creation,
        keys: &mut super::batch::dependencies::Keys,
    ) -> Result<()> {
        if let Some(mesh) = group.mesh.as_ref() {
            keys.attributes(mesh)?;
        } else if let Some(owner) = group.source_id() {
            let mesh = self
                .index
                .get(owner)
                .and_then(|&i| self.objects[i].mesh.as_ref())
                .or_else(|| self.nested.get(owner).map(|definition| &definition.mesh));
            // A component with children can have an empty local prototype.
            // Descendants still contribute their own mesh dependencies.
            match mesh {
                Some(mesh) => keys.attributes(mesh)?,
                None if group.container.is_some() => {}
                None => return Err(super::hierarchy::missing()),
            }
        }
        Ok(())
    }

    fn member_source(&self, group: &&Creation) -> Result<super::hierarchy::MemberSource> {
        let (embedded, mesh, visible) = if let Some(id) = group.source_id() {
            let nested = self.nested.get(id).ok_or_else(super::hierarchy::missing)?;
            (id, &nested.mesh, nested.visible.clone())
        } else {
            (
                group.object.id.as_str(),
                group.mesh.as_ref().ok_or_else(super::hierarchy::missing)?,
                None,
            )
        };
        Ok(super::hierarchy::MemberSource {
            embedded: embedded.into(),
            mesh: Some(mesh.clone()),
            visible,
        })
    }

    fn assembly_measurement<'a>(
        &'a self,
        root: &'a Creation,
        pose: super::hierarchy::Pose,
        depth: usize,
        budget: &std::cell::Cell<usize>,
        mut include: impl FnMut(
            &&'a Creation,
            super::hierarchy::Pose,
        ) -> Result<Option<super::geometry::Extent>>,
    ) -> Result<Measurement> {
        super::hierarchy::measure(root, pose, depth, budget, |c, world| {
            let bounds = match c.source_id() {
                Some(owner) => self.nested.get(owner).map(|entry| entry.mesh.extent()),
                None => c.mesh.as_ref().map(super::Mesh::extent),
            };
            if bounds.is_some() {
                return Ok(include(c, world)?.or(bounds));
            }
            Ok(None)
        })
    }

    fn scan(
        &self,
        budget: usize,
        _: &formo_api::ObjectFilter,
        _: usize,
        mut visit: impl FnMut(super::batch::Candidate<'_>) -> Result<()>,
    ) -> Result<usize> {
        let count = super::batch::check_count(self.objects.len(), budget)?;
        for c in &self.objects {
            visit((&c.object).into())?;
        }
        Ok(count)
    }

    fn document_data(&self, key: &str) -> Result<Option<serde_json::Value>> {
        Ok(self.plugin_data.get(key).cloned())
    }

    fn document_data_count(&self) -> Result<usize> {
        Ok(super::data::count(&self.plugin_data))
    }

    fn layer(&self, name: &str) -> Result<Option<Layer>> {
        Ok(self.layers.iter().find(|layer| layer.name == name).cloned())
    }

    fn layer_tree(&self) -> Option<(&[formo_api::LayerFolder], &[Layer])> {
        Some((&self.layer_folders, &self.layers))
    }

    fn layers(&self, offset: usize, limit: usize) -> Result<(usize, Vec<Layer>)> {
        Ok((
            self.layers.len(),
            self.layers
                .iter()
                .skip(offset)
                .take(limit)
                .cloned()
                .collect(),
        ))
    }

    fn material(&self, name: &str) -> Result<Option<Material>> {
        Ok(self.materials.get(name).map(|&rgb| Material {
            name: name.to_owned(),
            rgb: Some(crate::paint::rgb8(rgb)),
        }))
    }

    fn materials(&self, offset: usize, limit: usize) -> Result<(usize, Vec<Material>)> {
        Ok((
            self.materials.len(),
            self.materials
                .iter()
                .skip(offset)
                .take(limit)
                .map(|(name, &rgb)| Material {
                    name: name.clone(),
                    rgb: Some(crate::paint::rgb8(rgb)),
                })
                .collect(),
        ))
    }

    fn can_promote(&self, id: &str) -> Result<bool> {
        Ok(!self.is_container(id))
    }

    fn profile(&self, id: &str, want_wire: bool) -> Result<Option<super::profile::Input>> {
        if self.is_container(id) {
            return Ok(None);
        }
        let mesh = self.local_mesh(id)?;
        let supported = if want_wire {
            !mesh.is_explicit()
                && (1..=super::profile::MAX_CORNERS).contains(&mesh.loose_edges())
                && mesh.local().vertices <= super::profile::MAX_CORNERS
        } else {
            mesh.is_profile()
        };
        Ok(supported.then(|| super::profile::Input {
            mesh: mesh.clone(),
            // Native anchors already use first-use ordinals.
            vertices: (self.ctx.has_dimensions && self.dimensions.iter().any(|d| d.references(id)))
                .then(|| (0..mesh.local().vertices as u16).collect()),
        }))
    }

    fn prism(&self, id: &str, shared: bool) -> Result<Option<super::Mesh>> {
        if shared && self.shared.contains_key(id) {
            return fail(
                "definition_conflict",
                "The mesh is also used outside this editable definition.",
            );
        }
        if self.is_container(id) {
            return Ok(None);
        }
        let mesh = self.local_mesh(id)?;
        Ok(mesh.is_solid().then(|| mesh.clone()))
    }

    fn pictures(&self, owner: &str) -> Option<&[super::textures::Reference]> {
        self.local_mesh(owner).ok()?.pictures()
    }

    fn local_measurement(&self, id: &str) -> Result<super::geometry::Extent> {
        if self.is_container(id) {
            return fail(
                "geometry",
                "Measure a nonempty leaf mesh with a supported placement.",
            );
        }
        Ok(self.local_mesh(id)?.extent())
    }

    fn edges(&self, id: &str, offset: usize, limit: usize) -> Result<super::edges::Page> {
        super::edges::local(self.local_mesh(id)?, offset, limit)
    }

    fn mesh_attributes(
        &self,
        id: &str,
        scope: Option<&super::attributes::Selection>,
    ) -> Result<formo_api::MeshAttributes> {
        Ok(super::attributes::project(
            self.local_mesh(id)?.attributes(),
            scope,
        ))
    }

    fn topology(
        &self,
        id: &str,
        _partitions: Option<&mut Vec<usize>>,
    ) -> Result<super::topology::Snapshot> {
        super::topology::Snapshot::new(self.local_mesh(id)?)
    }

    fn inspect_skin(
        &self,
        id: &str,
        member: Option<&super::Mesh>,
        remaining: &mut usize,
    ) -> Result<(String, formo_api::SkinDiagnosis)> {
        self.skins.read(id, self.query_mesh(id, member)?, remaining)
    }

    fn editable_mesh(
        &self,
        id: &str,
        scope: Option<formo_api::ComponentScope>,
        staged: Option<&super::Mesh>,
        _edit: &formo_api::TopologyEdit,
    ) -> Result<Option<super::Mesh>> {
        if self.is_container(id) {
            return Ok(None);
        }
        if self.shared.contains_key(id) && scope != Some(formo_api::ComponentScope::Instance) {
            return fail("definition_conflict", "The definition has nested uses.");
        }
        let mesh = staged.unwrap_or(self.local_mesh(id)?);
        if mesh.pictures().is_some() {
            return fail("reference_image", "Pictures have no editable topology.");
        }
        Ok(Some(mesh.clone()))
    }

    fn surface(
        &self,
        id: &str,
        orientation: super::geometry::Orientation,
        member: Option<&super::Mesh>,
    ) -> Result<Arc<super::analysis::Surface>> {
        use super::analysis::Surface;
        let mesh = self.query_mesh(id, member)?;
        let proof = mesh.projection_source();
        if let Some(source) = &proof {
            if let Some(cached) = self
                .projections
                .find(id, orientation, |key| key.ptr_eq(source))
            {
                return Ok(cached);
            }
        }
        let data = Surface::primitive(mesh).oriented(orientation);
        if let Some(source) = proof {
            self.projections.insert(id, &data, || source);
        }
        Ok(data)
    }

    fn check_preview(&mut self, patch: Patch) -> Result<()> {
        if !patch.affects_drawing()
            && patch.plugin_data.is_empty()
            && patch.north_deg.is_none()
            && patch.scenes.is_none()
            && patch.layer_folders.is_none()
        {
            return Ok(());
        }
        if self.site.routes.is_empty()
            && patch.texture_changes.is_empty()
            && patch.dimension_edit.is_none()
            && !(patch.moves_dimensions() || self.window.is_some() && patch.affects_drawing())
            && self.next_fm_bound(&patch) <= self.fm_budget()
        {
            return Ok(());
        }
        self.stage(patch, false).map(drop)
    }

    fn commit(&mut self, patch: Patch, mut receipt: super::Receipt) -> Result<Arc<Changes>> {
        let alternate_bound = self.fm_bound;
        let mut patch = self.stage(patch, true)?;
        self.follow_starters(&mut patch);
        // Only the staged tree can distinguish retired IDs from reparented
        // descendants. Publish the final delta to both observers and history.
        if patch.scenes.is_some() {
            for event in
                std::iter::once(&mut receipt.forward).chain(receipt.array_output.iter_mut())
            {
                if !event.scenes_changed {
                    let changes = Arc::make_mut(event);
                    changes.scenes_changed = true;
                    if !changes
                        .topics
                        .contains(&formo_api::EventTopic::DocumentData)
                    {
                        changes.topics.push(formo_api::EventTopic::DocumentData);
                    }
                }
            }
        }
        let changes = Arc::clone(&receipt.forward);
        let entry = HistoryEntry {
            drawing: None,
            copies: None,
            regroup_pick: None,
            rotation_pick: None,
            patch,
            receipt,
            alternate_state: self.history_state,
            alternate_bound,
        };
        self.ctx.generation += 1;
        self.history_state = self.ctx.generation;
        self.undo.push_back(entry);
        self.trim_undo();
        self.redo.clear();
        Ok(changes)
    }

    fn history(&mut self, action: Action) -> Result<(Arc<Changes>, String)> {
        match action {
            Action::Undo => {
                let mut entry = self
                    .undo
                    .pop_back()
                    .ok_or_else(|| Failure::new("history", "No model batch to undo."))?;
                let count = entry.output().created.len();
                self.backward(&mut entry.patch, count);
                if let Some(batch) = &mut entry.copies {
                    batch.restore_previous(self);
                }
                std::mem::swap(&mut self.fm_bound, &mut entry.alternate_bound);
                self.ctx.generation += 1;
                std::mem::swap(&mut self.history_state, &mut entry.alternate_state);
                let changes = entry.receipt.undo();
                self.redo.push(entry);
                Ok(changes)
            }
            Action::Redo => {
                let mut entry = self
                    .redo
                    .pop()
                    .ok_or_else(|| Failure::new("history", "No model batch to redo."))?;
                if let Some(batch) = &mut entry.copies {
                    batch.withdraw_previous(self);
                }
                self.forward(&mut entry.patch);
                std::mem::swap(&mut self.fm_bound, &mut entry.alternate_bound);
                self.ctx.generation += 1;
                std::mem::swap(&mut self.history_state, &mut entry.alternate_state);
                let changes = entry.receipt.redo();
                self.undo.push_back(entry);
                self.trim_undo();
                Ok(changes)
            }
            _ => fail("invalid_request", "Use undo or redo."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Document;
    use crate::model::{geometry::Orientation, Access};
    use serde_json::{json, Value};
    use std::sync::Arc;

    #[test]
    fn committed_only_nested_member_reuses_both_indexes_after_authorization() {
        let mut doc = Document::default();
        let send = |doc: &mut Document, access, action: &str, steps: Value| {
            let req =
                json!({"version":1,"action":action,"base":doc.status().revision,"steps":steps});
            doc.execute_json(access, &serde_json::to_vec(&req).unwrap())
        };
        let created = send(
            &mut doc,
            Access::OWNER,
            "apply",
            json!([
                {"op":"cylinder","radius":500,"height":2000,"segments":2048,"as":"post"},
                {"op":"make_component","target":{"ref":"post"}},
                {"op":"place_assembly","name":"Frame","children":[{"op":"instance","target":{"ref":"post"}}]}
            ]),
        );
        assert!(created.ok, "{:?}", created.error);
        let first = &created.events[0].changes.created[0];
        let split = send(
            &mut doc,
            Access::OWNER,
            "apply",
            json!([
                {"op":"make_unique","target":{"id":first}}
            ]),
        );
        assert!(split.ok, "{:?}", split.error);
        let root = &doc.objects[1];
        let child = &root.container.as_ref().unwrap().children[0];
        let target = json!({"root_id":root.object.id,"path":[child.object.id]});
        let owner = child.source_id().unwrap().to_owned();
        assert!(doc.nested[&owner].visible.is_none());
        let skin = json!({"op":"inspect_skin","targets":[target]});
        let queries = json!([skin, {"op":"cast_rays","targets":[target],
            "rays":[{"origin":[0,0,3000],"direction":[0,0,-1]}]}]);
        let lookup = |doc: &Document| {
            doc.projections
                .find(&owner, Orientation::default(), |_| true)
        };
        assert!(lookup(&doc).is_none() && !doc.skins.contains(&owner));
        for warm in [false, true] {
            let denied = send(&mut doc, Access::default(), "query", queries.clone());
            assert_eq!(denied.error.unwrap().code, "permission");
            assert_eq!(doc.skins.contains(&owner), warm);
            assert_eq!(lookup(&doc).is_some(), warm);
            let old = lookup(&doc);
            let result = send(&mut doc, Access::OWNER, "query", queries.clone());
            assert!(result.ok, "{:?}", result.error);
            assert!(doc.skins.contains(&owner));
            let current = lookup(&doc).unwrap();
            if let Some(old) = old {
                assert!(Arc::ptr_eq(&old, &current));
            }
        }
        let excess = send(
            &mut doc,
            Access::OWNER,
            "query",
            Value::Array(vec![skin; 5]),
        );
        assert_eq!(excess.error.unwrap().code, "limit");
        assert!(excess.results.is_empty());
    }
}
