// SPDX-License-Identifier: GPL-3.0-or-later
//! A headless document owns its resources, stable identities and history.
//! A batch only retains the records it changed, not a clone of the document.
mod assembly;
use super::{batch::layer_label, fail, Context, Creation, Host, Patch, Result};
use formo_api::{Action, Changes, Failure, Layer, Material, Measurement, Object, DEFAULT_LAYER};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use uuid::Uuid;

const HISTORY_LIMIT: usize = 200;

/// The active document owns all published creations. Only a redo entry
/// holds removed objects. The same immutable change list serves readers.
struct HistoryEntry {
    patch: Patch,
    receipt: super::Receipt,
}

pub struct Document {
    ctx: Context,
    journal: super::Journal,
    projections: super::analysis::Reuse<std::sync::Weak<super::geometry::WireMesh>>,
    workbench: Option<super::fm_input::Workbench>,
    objects: Vec<Creation>,
    shared: super::hierarchy::Shared,
    nested: super::hierarchy::NestedMeshes,
    index: HashMap<String, usize>,
    materials: super::Palette,
    layers: Vec<Layer>,
    plugin_data: super::data::Records,
    undo: VecDeque<HistoryEntry>,
    redo: Vec<HistoryEntry>,
}

impl Default for Document {
    fn default() -> Self {
        let id = Uuid::new_v4().simple().to_string();
        Self {
            workbench: None,
            journal: super::Journal::default(),
            projections: Default::default(),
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
        super::execute_json(self, access, request)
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
    fn publish_colors(&mut self, patch: &Patch, forward: bool) {
        for (name, change) in &patch.colors {
            self.materials[name] = Some(if forward { change.after } else { change.before });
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

    fn forward(&mut self, patch: &mut Patch) {
        super::data::swap(&mut self.plugin_data, &mut patch.plugin_data);
        self.materials
            .extend(patch.materials.iter().map(|m| (m.name.clone(), m.rgb)));
        self.layers.extend_from_slice(&patch.layers);
        self.publish_layers(patch, true);
        self.publish_colors(patch, true);
        if let Some(change) = &patch.active_layer {
            self.ctx.active_layer = layer_label(&change.after);
        }
        for edit in &patch.edited {
            self.objects[self.index[&edit.before.id]].object = edit.after.clone();
        }
        for (id, change) in &patch.geometry {
            self.objects[self.index[id]].mesh = Some(change.after.clone());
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
        self.swap_definitions(patch);
        self.ctx.generation += 1;
    }

    fn backward(&mut self, entry: &mut HistoryEntry) {
        // Inserts always append, and only the top transaction can be undone.
        let patch = &mut entry.patch;
        self.swap_definitions(patch);
        for mount in &patch.mounts {
            self.retract_mount(mount);
        }
        for handoff in patch.forks.handoffs.iter_mut().rev() {
            handoff.undo(&mut self.shared, &mut self.nested);
        }
        super::data::swap(&mut self.plugin_data, &mut patch.plugin_data);
        let count = entry.receipt.forward.created.len();
        if count != 0 {
            patch.created = self.objects.split_off(self.objects.len() - count);
            for c in &patch.created {
                self.index.remove(&c.object.id);
            }
        }
        for edit in &patch.edited {
            self.objects[self.index[&edit.before.id]].object = edit.before.clone();
        }
        for (id, change) in &patch.geometry {
            self.objects[self.index[id]].mesh = Some(change.before.clone());
        }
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
        self.publish_colors(patch, false);
        self.publish_layers(patch, false);
        self.layers.truncate(self.layers.len() - patch.layers.len());
        self.ctx.generation += 1;
    }

    /// Native snapshots must round-trip byte for byte. A supported workbench
    /// save can reorder keys and spell matrix numbers differently.
    pub fn from_fm(bytes: &[u8]) -> Result<Self> {
        let scene = super::fm_input::read(bytes)?;
        let mut doc = Self {
            workbench: scene.workbench,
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
        for name in doc.plugin_data.keys().filter_map(|key| {
            key.strip_prefix(super::data::PREFIX)?
                .strip_suffix(super::data::SCHEMA_SUFFIX)
        }) {
            super::batch::Batch::new(&doc, formo_api::Unit::M, true).check_record(name, true)?;
        }
        // This proof covers the entire input, including the ordered oriented
        // rings, flags, colors, curve IDs and any fields this version ignores.
        let mut encoded = Vec::with_capacity(bytes.len());
        doc.write_snapshot(&mut encoded, scene.repeated_history)
            .map_err(|_| super::fm_input::unsupported())?;
        if encoded != bytes
            && (doc.workbench.is_none() || !crate::jsondoc::proof::equivalent(bytes, &encoded))
        {
            return Err(super::fm_input::unsupported());
        }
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

    /// Native documents use FORMO's existing attachment-free IGZ format.
    pub fn export_fm(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(128);
        self.write_fm(&mut bytes).expect("finite native geometry");
        bytes
    }

    /// Write the same ordered snapshot to a caller-supplied buffered sink.
    /// A write failure leaves document state, revision and history untouched.
    pub fn write_fm(&self, writer: impl std::io::Write) -> std::io::Result<()> {
        self.write_snapshot(writer, false)
    }

    fn write_snapshot(
        &self,
        writer: impl std::io::Write,
        repeated_history: bool,
    ) -> std::io::Result<()> {
        let mut tree = super::hierarchy::FileTree::new(&self.objects, &self.index, &self.shared);
        tree.repeated_history = repeated_history;
        let snapshot = super::fm::snapshot(
            &self.ctx.namespace,
            &tree,
            &self.materials,
            &self.layers,
            self.ctx.active_layer.as_deref(),
            &self.plugin_data,
            self.workbench.as_ref(),
        );
        if self.workbench.as_ref().is_some_and(|m| m.plain) {
            serde_json::to_writer_pretty(writer, &snapshot)?;
        } else {
            serde_json::to_writer(writer, &snapshot)?;
        }
        Ok(())
    }
}

impl Host for Document {
    fn context(&self) -> &Context {
        &self.ctx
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
        mut include: impl FnMut(&&'a Creation, super::hierarchy::Pose) -> Result<()>,
    ) -> Result<Measurement> {
        super::hierarchy::measure(root, pose, depth, budget, |c, world| {
            let bounds = match c.source_id() {
                Some(owner) => self.nested.get(owner).map(|entry| entry.mesh.local()),
                None => c.mesh.as_ref().map(super::Mesh::local),
            };
            if bounds.is_some() {
                include(c, world)?;
            }
            Ok(bounds)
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
            rgb,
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
                    rgb,
                })
                .collect(),
        ))
    }

    fn can_promote(&self, id: &str) -> Result<bool> {
        Ok(!self.is_container(id))
    }

    fn profile(&self, id: &str, want_wire: bool) -> Result<Option<super::Mesh>> {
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
        Ok(supported.then(|| mesh.clone()))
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

    fn local_measurement(&self, id: &str) -> Result<Measurement> {
        if self.is_container(id) {
            return fail(
                "geometry",
                "Measure a nonempty leaf mesh with a supported axis-aligned placement.",
            );
        }
        Ok(self.local_mesh(id)?.local())
    }

    fn edges(&self, id: &str, offset: usize, limit: usize) -> Result<super::edges::Page> {
        super::edges::local(self.local_mesh(id)?, offset, limit)
    }

    fn mesh_attributes(&self, id: &str) -> Result<formo_api::MeshAttributes> {
        Ok(self
            .local_mesh(id)?
            .attributes()
            .cloned()
            .unwrap_or_default())
    }

    fn topology(&self, id: &str) -> Result<super::topology::Snapshot> {
        super::topology::Snapshot::new(self.local_mesh(id)?)
    }

    fn editable_mesh(
        &self,
        id: &str,
        scope: Option<formo_api::ComponentScope>,
        staged: Option<&super::Mesh>,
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
    ) -> Result<Arc<super::analysis::Surface>> {
        use super::analysis::Surface;
        let mesh = self.local_mesh(id)?;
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

    fn commit(&mut self, mut patch: Patch, changes: &Arc<Changes>) -> Result<()> {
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
        self.forward(&mut patch);
        self.undo.push_back(HistoryEntry {
            patch,
            receipt: super::Receipt::new(changes),
        });
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.pop_front();
        }
        self.redo.clear();
        Ok(())
    }

    fn history(&mut self, action: Action) -> Result<Arc<Changes>> {
        match action {
            Action::Undo => {
                let mut entry = self
                    .undo
                    .pop_back()
                    .ok_or_else(|| Failure::new("history", "No model batch to undo."))?;
                self.backward(&mut entry);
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
                let changes = entry.receipt.redo();
                self.undo.push_back(entry);
                Ok(changes)
            }
            _ => fail("invalid_request", "Use undo or redo."),
        }
    }
}
