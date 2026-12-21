// SPDX-License-Identifier: GPL-3.0-or-later
//! A headless document owns its resources, stable identities and history.
//! A batch only retains the records it changed, not a clone of the document.
mod assembly;
pub mod display;
pub(super) mod members;
mod output;
mod regroup;
mod removal;
mod slots;
use super::{batch::layer_label, fail, Context, Creation, Host, Patch, Result};
use formo_api::{Action, Changes, Failure, Layer, Material, Measurement, Object, DEFAULT_LAYER};
use output::Encoding;
pub(super) use regroup::Regroup;
pub(super) use removal::Removal;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use uuid::Uuid;

const HISTORY_LIMIT: usize = 200;

/// The document owns all present placements. Only the matching history entry
/// holds removed objects. The same immutable change list serves readers.
struct HistoryEntry {
    patch: Patch,
    receipt: super::Receipt,
    alternate_state: u64,
    alternate_bound: usize,
}

pub struct Document {
    ctx: Context,
    journal: super::Journal,
    projections: super::analysis::Reuse<std::sync::Weak<super::geometry::WireMesh>>,
    skins: super::topology::SkinCache,
    workbench: Option<super::fm_input::Workbench>,
    view: display::FileView,
    window: Option<Box<display::Window>>,
    dimensions: Vec<super::dimensions::Dimension>,
    objects: Vec<Creation>,
    shared: super::hierarchy::Shared,
    nested: super::hierarchy::NestedMeshes,
    index: HashMap<String, usize>,
    materials: super::Palette,
    layers: Vec<Layer>,
    plugin_data: super::data::Records,
    // The cursor changes monotonically, but undo can return to a save point.
    history_state: u64,
    // Conservative on-disk size, exchanged with the matching history state.
    fm_bound: usize,
    undo: VecDeque<HistoryEntry>,
    redo: Vec<HistoryEntry>,
}

impl Default for Document {
    fn default() -> Self {
        let id = Uuid::new_v4().simple().to_string();
        Self {
            workbench: None,
            view: display::FileView::default(),
            window: None,
            history_state: 0,
            fm_bound: 1024,
            dimensions: Vec::new(),
            journal: super::Journal::default(),
            projections: Default::default(),
            skins: Default::default(),
            ctx: Context {
                namespace: id.clone(),
                document_id: id,
                generation: 0,
                active_layer: None,
                blocked_layers: Default::default(),
                editing_group: false,
                has_dimensions: false,
            },
            objects: Vec::new(),
            shared: Default::default(),
            nested: Default::default(),
            index: HashMap::new(),
            materials: super::Palette::new(),
            layers: vec![Layer::new(DEFAULT_LAYER.into())],
            plugin_data: Default::default(),
            undo: VecDeque::new(),
            redo: Vec::new(),
        }
    }
}

impl Document {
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

    fn publish_layers(&mut self, patch: &Patch, forward: bool) {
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

    fn forward(&mut self, patch: &mut Patch) {
        if let Some(plan) = &mut patch.regroup {
            plan.apply(self, true);
            super::dimensions::swap(&mut self.dimensions, patch);
            return;
        }
        if let Some(removal) = &mut patch.removal {
            removal.take(self);
            return;
        }
        super::data::swap(&mut self.plugin_data, &mut patch.plugin_data);
        self.materials.extend(patch.materials.iter().map(|m| {
            let rgb = m.rgb.expect("DefineMaterial always supplies RGB channels");
            (m.name.clone(), crate::paint::normalized(rgb))
        }));
        self.layers.extend_from_slice(&patch.layers);
        self.publish_layers(patch, true);
        self.swap_colors(patch);
        if let Some(change) = &patch.active_layer {
            self.ctx.active_layer = layer_label(&change.after);
        }
        for edit in &patch.edited {
            self.objects[self.index[&edit.before.id]].object = edit.after.clone();
        }
        self.publish_geometry(patch, true);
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
        self.publish_members(patch, true);
        self.swap_definitions(patch);
        super::dimensions::swap(&mut self.dimensions, patch);
        if !patch.dimensions.is_empty() {
            patch.dimension_start = Some(self.dimensions.len());
            self.dimensions.append(&mut patch.dimensions);
            self.ctx.has_dimensions = true;
        }
    }

    fn backward(&mut self, patch: &mut Patch, count: usize) {
        if let Some(plan) = &mut patch.regroup {
            plan.apply(self, false);
            super::dimensions::swap(&mut self.dimensions, patch);
            return;
        }
        if let Some(removal) = &mut patch.removal {
            removal.restore(self);
            return;
        }
        // Inserts always append, and only the top transaction can be undone.
        if let Some(start) = patch.dimension_start.take() {
            patch.dimensions = self.dimensions.split_off(start);
            self.ctx.has_dimensions = patch.has_anchors;
        }
        super::dimensions::swap(&mut self.dimensions, patch);
        self.swap_definitions(patch);
        self.publish_members(patch, false);
        for mount in &patch.mounts {
            self.retract_mount(mount);
        }
        for handoff in patch.forks.handoffs.iter_mut().rev() {
            handoff.undo(&mut self.shared, &mut self.nested);
        }
        super::data::swap(&mut self.plugin_data, &mut patch.plugin_data);
        if count != 0 {
            patch.created = self.objects.split_off(self.objects.len() - count);
            for c in &patch.created {
                self.index.remove(&c.object.id);
            }
        }
        for edit in &patch.edited {
            self.objects[self.index[&edit.before.id]].object = edit.before.clone();
        }
        self.publish_geometry(patch, false);
        for (id, (old, _)) in &patch.forks.links {
            let record = &mut self.objects[self.index[id]];
            record.object.prototype_id = Some(old.clone());
            record.mesh = None;
        }
        self.materials
            .truncate(self.materials.len() - patch.materials.len());
        if let Some(change) = &patch.active_layer {
            self.ctx.active_layer = layer_label(&change.before);
        }
        self.swap_colors(patch);
        self.publish_layers(patch, false);
        self.layers.truncate(self.layers.len() - patch.layers.len());
    }

    /// Native snapshots must round-trip byte for byte. A supported workbench
    /// save can reorder keys and spell matrix numbers differently.
    pub fn from_fm(bytes: &[u8]) -> Result<Self> {
        let scene = super::fm_input::read(bytes)?;
        let mut doc = Self {
            workbench: scene.workbench,
            view: scene.view,
            dimensions: scene.dimensions,
            materials: scene.materials,
            layers: scene.layers,
            plugin_data: scene.plugin_data,
            objects: scene.objects,
            shared: scene.shared,
            nested: scene.nested,
            ..Self::default()
        };
        doc.ctx.namespace = scene.namespace;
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
        if doc.objects.iter().any(|c| c.container.is_some()) {
            let mut ids = std::collections::HashSet::new();
            if super::hierarchy::walk(&doc.objects)
                .any(|entry| !ids.insert(entry.object.id.as_str()))
            {
                return fail("duplicate_id", "The document has duplicate object IDs.");
            }
        }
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
        doc.fm_bound = doc.reserve_stamps(encoded.len());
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
            &dimensions,
            &self.plugin_data,
            super::fm::Presentation {
                workbench: self.workbench.as_ref(),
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
        self.prepare_assemblies(&mut patch)?;
        self.prepare_members(&mut patch);
        super::dimensions::prepare(&self.dimensions, &mut patch)?;
        let check_dimensions = patch.moves_dimensions();
        let check_drawing = self.window.is_some() && patch.affects_drawing();
        let bound = self.next_fm_bound(&patch);
        let count = patch.created.len();
        let budget = self.fm_budget();
        let growth = if !apply && count != 0 && bound > budget {
            patch.preview_id_growth()
        } else {
            0
        };
        self.forward(&mut patch);
        let admission = (|| {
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
    fn context(&self) -> &Context {
        &self.ctx
    }

    fn plan_regroup(
        &self,
        root: Object,
        ids: Option<Vec<String>>,
        check: impl FnMut(&Object, &super::Mesh) -> Result<()>,
    ) -> Result<Regroup> {
        Regroup::plan(self, root, ids, check)
    }

    fn plan_removal(
        &self,
        ids: Vec<String>,
        check: impl FnMut(&super::Mesh) -> Result<()>,
    ) -> Result<Removal> {
        Removal::plan(self, ids, check)
    }

    fn redo_removes(&self) -> bool {
        self.redo.last().is_some_and(|e| e.patch.removal.is_some())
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
        Ok(Some(staged.unwrap_or(self.local_mesh(id)?).clone()))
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
        if !patch.affects_drawing() && patch.plugin_data.is_empty() {
            return Ok(());
        }
        if !(patch.moves_dimensions() || self.window.is_some() && patch.affects_drawing())
            && self.next_fm_bound(&patch) <= self.fm_budget()
        {
            return Ok(());
        }
        self.stage(patch, false).map(drop)
    }

    fn commit(&mut self, patch: Patch, receipt: super::Receipt) -> Result<()> {
        let alternate_bound = self.fm_bound;
        let patch = self.stage(patch, true)?;
        let entry = HistoryEntry {
            patch,
            receipt,
            alternate_state: self.history_state,
            alternate_bound,
        };
        self.ctx.generation += 1;
        self.history_state = self.ctx.generation;
        self.undo.push_back(entry);
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.pop_front();
        }
        self.redo.clear();
        Ok(())
    }

    fn history(&mut self, action: Action) -> Result<(Arc<Changes>, String)> {
        match action {
            Action::Undo => {
                let mut entry = self
                    .undo
                    .pop_back()
                    .ok_or_else(|| Failure::new("history", "No model batch to undo."))?;
                self.backward(&mut entry.patch, entry.receipt.forward.created.len());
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
                self.forward(&mut entry.patch);
                std::mem::swap(&mut self.fm_bound, &mut entry.alternate_bound);
                self.ctx.generation += 1;
                std::mem::swap(&mut self.history_state, &mut entry.alternate_state);
                let changes = entry.receipt.redo();
                self.undo.push_back(entry);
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
